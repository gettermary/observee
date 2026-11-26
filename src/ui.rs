//! Interface trees in one shape on every OS, and turning them into text the agent reads.

use crate::geometry::{Point, Rect, Screen};
use crate::platform::{AppRef, Platform};
use crate::refs::RefRecord;
use crate::text;
use crate::util::{Result, fail, quoted};

/// One interface element. Backends map their native roles to common kinds (Button, Link,
/// TextField, Text, CheckBox, …) so output reads the same everywhere.
#[derive(Clone, Debug, Default)]
pub struct UiNode<E> {
    pub kind: String,
    pub title: Option<String>,
    pub detail: Option<String>,
    pub value: Option<String>,
    pub placeholder: Option<String>,
    /// Whether a checkbox, radio button or switch is on.
    pub is_on: Option<bool>,
    /// In global screen points.
    pub frame: Option<Rect>,
    pub children: Vec<E>,
    pub focused: bool,
    pub enabled: bool,
    pub selected: bool,
    /// Password fields: their value is never read.
    pub secure: bool,
    /// Whether pressing it through the accessibility API is a real click.
    pub pressable: bool,
}

impl<E> UiNode<E> {
    /// The name a person would read: a text's content, otherwise its title or description.
    pub fn label(&self) -> Option<&str> {
        if self.kind == "Text" {
            self.value.as_deref().or(self.title.as_deref()).or(self.detail.as_deref())
        } else {
            self.title.as_deref().or(self.detail.as_deref())
        }
    }

    /// The center of the part that's inside `bounds` (usually its window), so a long scrolling
    /// list isn't clicked below the window's edge. None when nothing of it is inside.
    pub fn visible_center(&self, bounds: Option<Rect>) -> Option<Point> {
        let frame = self.frame.filter(|frame| !frame.is_empty())?;
        match bounds {
            Some(bounds) => frame.intersection(&bounds).map(|visible| visible.center()),
            None => Some(frame.center()),
        }
    }

    pub fn summary(&self) -> String {
        match self.label() {
            Some(label) => format!("{} {}", self.kind, quoted(label, 80)),
            None => self.kind.clone(),
        }
    }
}

/// Never listed and never entered.
const SKIPPED_KINDS: &[&str] = &["ScrollBar", "Splitter", "GrowArea", "MenuBar", "Ruler"];
/// Listed only when they have a name; otherwise their children move up a level.
const CONTAINER_KINDS: &[&str] = &[
    "Group",
    "ScrollArea",
    "SplitGroup",
    "LayoutArea",
    "LayoutItem",
    "Unknown",
    "Row",
    "Cell",
    "Column",
    "List",
    "Outline",
    "Table",
    "Browser",
    "Grid",
    "TabGroup",
    "Toolbar",
    "Image",
    "Matte",
    "Pane",
    "Panel",
    "Section",
    "Filler",
    "Other",
];
const MAX_DEPTH: usize = 64;
const MAX_INDENT: usize = 12;

pub struct RefEntry<E> {
    pub record: RefRecord,
    pub element: E,
}

pub struct Snapshot<E> {
    pub text: String,
    pub refs: Vec<RefEntry<E>>,
}

/// An app's front window as text: one line per element worth reading, each with a ref.
pub fn snapshot<P: Platform>(
    platform: &P,
    app: &AppRef,
    screen: &Screen,
    include_offscreen: bool,
    limit: usize,
) -> Result<Snapshot<P::Element>> {
    platform.prepare_ui(app);
    let windows = platform.ui_windows(app);
    let window = platform.ui_focused_window(app).or_else(|| windows.first().cloned());
    let Some((window, root)) = window.and_then(|window| platform.ui_node(&window).map(|root| (window, root))) else {
        return fail(format!("{} has no window that can be read. Take a screenshot instead.", app.name));
    };
    let window_index = windows.iter().position(|other| platform.ui_same(other, &window)).unwrap_or(0);

    let mut walker = Walker {
        platform,
        screen,
        pid: app.pid,
        bounds: root.frame,
        include_offscreen,
        limit,
        lines: Vec::new(),
        refs: Vec::new(),
        truncated: false,
    };
    for (index, child) in root.children.iter().enumerate() {
        walker.visit(child, vec![window_index, index], 0, 1, None);
    }

    let mut header = format!("App: {} (pid {}), window", app.name, app.pid);
    if let Some(title) = &root.title {
        header += &format!(" {}", quoted(title, 120));
    }
    if let Some(frame) = root.frame {
        header += &format!(" at {}", screen.label_rect(frame));
    }
    let mut lines = vec![header];
    if let Some(focused) = platform.ui_focused_element(app) {
        if let Some(entry) = walker.refs.iter().find(|entry| platform.ui_same(&entry.element, &focused)) {
            lines.push(format!("Focused: [{}] {}", entry.record.id, entry.record.summary));
        } else if let Some(node) = platform.ui_node(&focused) {
            lines.push(format!("Focused: {}", node.summary()));
        }
    }
    let empty = walker.lines.is_empty();
    lines.append(&mut walker.lines);
    if empty {
        lines.push("No readable elements. This app may not support accessibility; take a screenshot instead.".into());
    }
    if walker.truncated {
        lines.push(format!("… stopped at {limit} elements. Pass a larger max_elements, or take a screenshot."));
    }
    Ok(Snapshot { text: lines.join("\n"), refs: walker.refs })
}

struct Walker<'a, P: Platform> {
    platform: &'a P,
    screen: &'a Screen,
    pid: i32,
    bounds: Option<Rect>,
    include_offscreen: bool,
    limit: usize,
    lines: Vec<String>,
    refs: Vec<RefEntry<P::Element>>,
    truncated: bool,
}

impl<P: Platform> Walker<'_, P> {
    fn visit(
        &mut self,
        element: &P::Element,
        path: Vec<usize>,
        indent: usize,
        depth: usize,
        parent_label: Option<&str>,
    ) {
        if self.truncated || depth > MAX_DEPTH {
            return;
        }
        let Some(node) = self.platform.ui_node(element) else { return };
        if SKIPPED_KINDS.contains(&node.kind.as_str()) || (!self.include_offscreen && is_offscreen(&node, self.bounds))
        {
            return;
        }

        let mut child_indent = indent;
        let mut label = parent_label.map(String::from);
        if is_worth_listing(&node, parent_label) {
            if self.refs.len() >= self.limit {
                self.truncated = true;
                return;
            }
            let id = format!("e{}", self.refs.len() + 1);
            self.lines.push(format!(
                "{}[{id}] {}",
                "  ".repeat(indent.min(MAX_INDENT)),
                describe(&node, self.screen, self.bounds)
            ));
            let record = RefRecord {
                id,
                pid: self.pid,
                path: path.clone(),
                kind: node.kind.clone(),
                summary: node.summary(),
                label: node.label().map(String::from),
            };
            self.refs.push(RefEntry { record, element: element.clone() });
            child_indent += 1;
            label = node.label().map(String::from);
        }
        for (index, child) in node.children.iter().enumerate() {
            let mut child_path = path.clone();
            child_path.push(index);
            self.visit(child, child_path, child_indent, depth + 1, label.as_deref());
        }
    }
}

fn is_offscreen<E>(node: &UiNode<E>, bounds: Option<Rect>) -> bool {
    match (node.frame, bounds) {
        (Some(frame), Some(bounds)) => !frame.is_empty() && !frame.intersects(&bounds),
        _ => false,
    }
}

fn is_worth_listing<E>(node: &UiNode<E>, parent_label: Option<&str>) -> bool {
    if node.kind == "Text" {
        return node.label().is_some() && node.label() != parent_label;
    }
    if CONTAINER_KINDS.contains(&node.kind.as_str()) {
        return node.label().is_some();
    }
    true
}

pub fn describe<E>(node: &UiNode<E>, screen: &Screen, bounds: Option<Rect>) -> String {
    let mut parts = vec![node.kind.clone()];
    if let Some(label) = node.label() {
        parts.push(quoted(label, 300));
    }
    if let (Some(title), Some(detail)) = (&node.title, &node.detail) {
        if detail != title {
            parts.push(format!("({detail})"));
        }
    }
    if node.kind != "Text" && !node.secure {
        if let Some(value) = node.value.as_deref().filter(|value| Some(*value) != node.label()) {
            parts.push(format!("= {}", quoted(value, 300)));
        }
    }
    if node.value.is_none() {
        if let Some(placeholder) = &node.placeholder {
            parts.push(format!("placeholder {}", quoted(placeholder, 100)));
        }
    }
    if let Some(center) = node.visible_center(bounds) {
        parts.push(format!("@{}", screen.label(center)));
    }
    if node.is_on == Some(true) {
        parts.push("[on]".into());
    }
    if node.focused {
        parts.push("[focused]".into());
    }
    if node.selected {
        parts.push("[selected]".into());
    }
    if !node.enabled {
        parts.push("[disabled]".into());
    }
    parts.join(" ")
}

pub struct Found<E> {
    pub element: E,
    pub node: UiNode<E>,
    /// The center of its visible part.
    pub center: Point,
    /// The whole label, value or title equals the query, not just contains it.
    pub exact: bool,
}

/// Elements in an app's front window whose text contains `query`, in document order. Only what's
/// in view counts, and secure fields are never compared.
pub fn search<P: Platform>(platform: &P, query: &str, app: &AppRef, limit: usize) -> Vec<Found<P::Element>> {
    platform.prepare_ui(app);
    let window = platform.ui_focused_window(app).or_else(|| platform.ui_windows(app).into_iter().next());
    let Some(root) = window.and_then(|window| platform.ui_node(&window)) else { return Vec::new() };
    let mut found = Vec::new();
    let mut visited = 0;
    let mut stack: Vec<(P::Element, usize)> = root.children.iter().rev().map(|child| (child.clone(), 1)).collect();
    while let Some((element, depth)) = stack.pop() {
        if visited >= limit || depth > MAX_DEPTH {
            break;
        }
        visited += 1;
        let Some(node) = platform.ui_node(&element) else { continue };
        if is_offscreen(&node, root.frame) {
            continue;
        }
        if let (false, Some(center)) = (node.secure, node.visible_center(root.frame)) {
            let texts: Vec<&str> = [
                node.label(),
                node.value.as_deref(),
                node.title.as_deref(),
                node.detail.as_deref(),
                node.placeholder.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect();
            if texts.iter().any(|text| text::contains(query, text)) {
                let exact = texts.iter().any(|text| text::is_exact(query, text));
                stack.extend(node.children.iter().rev().map(|child| (child.clone(), depth + 1)));
                found.push(Found { element, node, center, exact });
                continue;
            }
        }
        stack.extend(node.children.iter().rev().map(|child| (child.clone(), depth + 1)));
    }
    found
}

/// What's under a screen point, for confirming what a click hit.
pub fn summary_at<P: Platform>(platform: &P, point: Point) -> Option<String> {
    if !platform.can_control() {
        return None;
    }
    let (element, pid) = platform.ui_element_at(point)?;
    let node = platform.ui_node(&element)?;
    match pid.and_then(|pid| platform.app_identity(pid).0) {
        Some(app) => Some(format!("{} in {app}", node.summary())),
        None => Some(node.summary()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::fake::fixture;

    #[test]
    fn reads_a_window_as_text_with_refs() {
        let fake = fixture();
        let screen = fake.screen();
        let snapshot = snapshot(&fake, &fake.app(), &screen, false, 400).unwrap();
        let expected = [
            "App: Fixture (pid 42), window \"observee fixture\" at (100, 100, 500, 400)",
            "Focused: [e3] TextField",
            "[e1] Text \"Welcome\" @(250, 130)",
            "[e2] Button \"Press me\" @(150, 170)",
            "[e3] TextField placeholder \"Type here\" @(250, 210) [focused]",
            "[e4] Link \"Docs\" @(150, 250)",
            "[e5] CheckBox \"Remember me\" @(150, 290) [on]",
            "[e6] Button \"Save\" @(150, 330) [disabled]",
            "[e7] SecureTextField @(150, 370)",
        ];
        assert_eq!(snapshot.text.lines().collect::<Vec<_>>(), expected);
        assert_eq!(snapshot.refs.len(), 7);
        assert_eq!(snapshot.refs[1].record.path, vec![0, 0, 1]);
    }

    #[test]
    fn positions_use_the_visible_part_of_tall_elements() {
        let node: UiNode<()> = UiNode { frame: Some(Rect::new(0.0, 0.0, 100.0, 1000.0)), ..Default::default() };
        let window = Some(Rect::new(0.0, 0.0, 100.0, 100.0));
        assert_eq!(node.visible_center(window), Some(Point::new(50.0, 50.0)));
        assert_eq!(node.visible_center(Some(Rect::new(500.0, 0.0, 10.0, 10.0))), None);
    }

    #[test]
    fn skips_offscreen_elements_unless_asked() {
        let fake = fixture();
        let screen = fake.screen();
        let visible = snapshot(&fake, &fake.app(), &screen, false, 400).unwrap();
        let all = snapshot(&fake, &fake.app(), &screen, true, 400).unwrap();
        assert!(!visible.text.contains("Far away"));
        assert!(all.text.contains("Far away"));
    }

    #[test]
    fn stops_at_the_limit() {
        let fake = fixture();
        let snapshot = snapshot(&fake, &fake.app(), &fake.screen(), false, 2).unwrap();
        assert!(snapshot.text.ends_with("… stopped at 2 elements. Pass a larger max_elements, or take a screenshot."));
        assert_eq!(snapshot.refs.len(), 2);
    }

    #[test]
    fn search_finds_text_but_never_secure_fields() {
        let fake = fixture();
        let found = search(&fake, "press", &fake.app(), 1000);
        assert_eq!(found.len(), 1);
        assert!(!found[0].exact);
        assert!(search(&fake, "hunter2", &fake.app(), 1000).is_empty());
    }
}
