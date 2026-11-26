//! What each OS backend provides. The core (tools, refs, policy, MCP) is written against this
//! trait only, so every backend gets the same tools, output and coordinates.

use crate::frame::Frame;
use crate::geometry::{Point, Rect};
use crate::keys::Combo;
use crate::ui::UiNode;
use crate::util::{Result, fail, sleep_ms};

#[cfg(test)]
pub mod fake;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(target_os = "macos"))]
mod unsupported;

#[cfg(target_os = "macos")]
pub type Current = macos::MacOS;
#[cfg(not(target_os = "macos"))]
pub type Current = unsupported::Unsupported;

pub fn current() -> Current {
    Current::new()
}

#[derive(Clone, Debug, PartialEq)]
pub struct AppRef {
    pub pid: i32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowInfo {
    pub id: u64,
    pub pid: i32,
    pub app: String,
    /// Empty when the OS hides it, e.g. macOS without Screen Recording.
    pub title: String,
    pub bounds: Rect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollDirection {
    Up,
    Down,
    Left,
    Right,
}

/// Text read from pixels. `frame` is in global screen points.
#[derive(Clone, Debug, PartialEq)]
pub struct OcrText {
    /// The whole line the text was found in.
    pub line: String,
    pub frame: Rect,
}

/// One line of `observee doctor`.
#[derive(Clone, Debug)]
pub struct Check {
    pub ok: bool,
    pub name: String,
    /// What to do when it isn't ok.
    pub fix: String,
}

pub trait Platform {
    /// A handle to one interface element, kept between calls for refs.
    type Element: Clone;

    fn name(&self) -> &'static str;
    /// The app the OS gives permissions to, e.g. the terminal running Claude Code.
    fn host_app(&self) -> String;
    /// Whether `mod` in key names means ⌘ (macOS) rather than Ctrl.
    fn primary_is_command(&self) -> bool {
        false
    }
    /// Runs one tool call, e.g. inside an autorelease pool.
    fn scope<R>(work: impl FnOnce() -> R) -> R {
        work()
    }

    // Permissions
    fn checks(&self, prompt: bool) -> Vec<Check>;
    fn require_screen(&self) -> Result<()>;
    fn require_control(&self) -> Result<()>;
    fn can_screen(&self) -> bool;
    fn can_control(&self) -> bool;

    // Screen and apps
    /// Display bounds in global points, main display first.
    fn display_bounds(&self) -> Vec<Rect>;
    /// App windows on screen, front to back.
    fn windows(&self) -> Vec<WindowInfo>;
    fn frontmost_app(&self) -> Option<AppRef>;
    fn running_apps(&self) -> Vec<AppRef>;
    /// The app's display name and bundle or package ID, for blocked-app rules.
    fn app_identity(&self, pid: i32) -> (Option<String>, Option<String>);
    /// Whether this app is the one running observee, which must never get untargeted keystrokes.
    fn is_host_app(&self, app: &AppRef) -> bool;
    fn activate(&self, app: &AppRef) -> Result<()>;
    fn open(&self, app: Option<&str>, url: Option<&str>) -> Result<()>;

    // Pixels
    fn capture_screen(&self, rect: Rect) -> Result<Frame>;
    fn capture_window(&self, window: &WindowInfo) -> Result<Frame>;
    /// Every line of text, or, with a query, every place the query appears, framed tightly.
    fn recognize_text(&self, frame: &Frame, query: Option<&str>) -> Result<Vec<OcrText>>;

    // Interface tree
    /// Called before reading an app, e.g. to ask Electron apps to build their tree.
    fn prepare_ui(&self, _app: &AppRef) {}
    fn ui_windows(&self, app: &AppRef) -> Vec<Self::Element>;
    fn ui_focused_window(&self, app: &AppRef) -> Option<Self::Element>;
    fn ui_focused_element(&self, app: &AppRef) -> Option<Self::Element>;
    /// Everything about an element, or None if it no longer exists.
    fn ui_node(&self, element: &Self::Element) -> Option<UiNode<Self::Element>>;
    fn ui_children(&self, element: &Self::Element) -> Vec<Self::Element>;
    fn ui_same(&self, a: &Self::Element, b: &Self::Element) -> bool;
    /// Presses through the accessibility API; false if that isn't possible.
    fn ui_press(&self, element: &Self::Element) -> bool;
    fn ui_focus(&self, element: &Self::Element) -> bool;
    /// The element under a point, and the process it belongs to.
    fn ui_element_at(&self, point: Point) -> Option<(Self::Element, Option<i32>)>;

    // Input
    fn mouse_location(&self) -> Point;
    fn move_mouse(&self, to: Point);
    fn click(&self, at: Point, button: MouseButton, count: u32);
    fn drag(&self, from: Point, to: Point);
    fn scroll(&self, at: Point, direction: ScrollDirection, steps: u32);
    fn type_text(&self, text: &str);
    fn press_key(&self, combo: &Combo) -> Result<()>;
}

/// Exact name first, then a prefix, then anywhere in the name, ignoring case.
pub fn best_match<'a, T>(query: &str, items: &'a [T], name: impl Fn(&T) -> &str) -> Option<&'a T> {
    let query = query.to_lowercase();
    items
        .iter()
        .find(|item| name(item).to_lowercase() == query)
        .or_else(|| items.iter().find(|item| name(item).to_lowercase().starts_with(&query)))
        .or_else(|| items.iter().find(|item| name(item).to_lowercase().contains(&query)))
}

/// A running app by name, preferring apps with a visible window.
pub fn find_app<P: Platform>(platform: &P, query: &str) -> Result<AppRef> {
    let mut apps: Vec<AppRef> =
        platform.windows().into_iter().map(|window| AppRef { pid: window.pid, name: window.app }).collect();
    apps.extend(platform.running_apps());
    match best_match(query, &apps, |app| &app.name) {
        Some(app) => Ok(app.clone()),
        None => fail(format!(
            "No running app matches \"{query}\". Use open to launch it, or list_windows to see what's running."
        )),
    }
}

pub fn wait_until_frontmost<P: Platform>(platform: &P, pid: i32, milliseconds: u64) -> bool {
    for _ in 0..milliseconds / 50 {
        if platform.frontmost_app().is_some_and(|app| app.pid == pid) {
            return true;
        }
        sleep_ms(50);
    }
    platform.frontmost_app().is_some_and(|app| app.pid == pid)
}

#[cfg(test)]
mod tests {
    use super::best_match;

    #[test]
    fn prefers_exact_then_prefix_then_contains() {
        let names = ["Google Chrome", "Chrome Remote", "Safari", "Safari Technology Preview"];
        let find = |query| best_match(query, &names, |name| name).copied();
        assert_eq!(find("safari"), Some("Safari"));
        assert_eq!(find("chrome"), Some("Chrome Remote"));
        assert_eq!(find("technology"), Some("Safari Technology Preview"));
        assert_eq!(find("xcode"), None);
    }
}
