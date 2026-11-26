//! An in-memory platform for tests: a small window tree, a few windows, and recorded input.

use std::cell::RefCell;

use super::{AppRef, Check, MouseButton, OcrText, Platform, ScrollDirection, UiAction, WindowInfo};
use crate::frame::Frame;
use crate::geometry::{DEFAULT_MAX_EDGE, Point, Rect, Screen};
use crate::keys::Combo;
use crate::text;
use crate::ui::UiNode;
use crate::util::{Result, fail};

pub type Id = usize;

#[derive(Clone, Default)]
pub struct Node {
    pub kind: &'static str,
    pub title: Option<String>,
    pub value: Option<String>,
    pub placeholder: Option<String>,
    pub frame: Rect,
    pub children: Vec<Id>,
    pub focused: bool,
    pub disabled: bool,
    pub is_on: Option<bool>,
    pub secure: bool,
    pub pressable: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Press(Id),
    Focus(Id),
    Click(Point, MouseButton, u32),
    Type(String),
    Key(Combo),
    Scroll(Point, ScrollDirection, u32),
    Activate(i32),
    /// Background input: to a window (by id) or an app (by pid), never the real pointer.
    ClickIn(u64, Point, MouseButton, u32),
    ScrollIn(u64, Point, ScrollDirection, u32),
    DragIn(u64, Point, Point),
    TypeIn(i32, String),
    KeyIn(i32, Combo),
    Menu(String),
    Insert(Id, String),
    SetValue(Id, String),
    Perform(Id, UiAction),
    Open {
        background: bool,
    },
    /// The app was brought forward for a moment, then the front app put back.
    Front(i32),
}

pub struct Fake {
    pub nodes: RefCell<Vec<Node>>,
    pub events: RefCell<Vec<Event>>,
    pub frontmost: RefCell<AppRef>,
    pub windows: Vec<WindowInfo>,
    pub ocr: Vec<OcrText>,
    pub screen_allowed: bool,
    /// Whether this "OS" can act in the background.
    pub background: bool,
    /// Whether inserting text through the accessibility API works (web pages ignore it).
    pub inserts: bool,
    pub hidden_windows: bool,
    /// Labels of the activity sign, in order.
    pub signs: RefCell<Vec<String>>,
    /// The selected characters of one element: (element, start, length).
    pub selection: RefCell<Option<(Id, usize, usize)>>,
    pub clipboard: RefCell<Option<String>>,
}

pub const APP_PID: i32 = 42;
pub const HOST_PID: i32 = 1;
pub const BLOCKED_PID: i32 = 7;

fn node(kind: &'static str, title: Option<&str>, frame: Rect) -> Node {
    Node { kind, title: title.map(String::from), frame, ..Default::default() }
}

/// A window like the fixture app's: text, a button, a field, a link, a checkbox, a disabled
/// button, a password field, and some text scrolled far out of view.
pub fn fixture() -> Fake {
    let mut window = node("Window", Some("observee fixture"), Rect::new(100.0, 100.0, 500.0, 400.0));
    window.children = vec![1, 6, 7, 8, 9];
    let mut group = node("Group", None, Rect::new(100.0, 100.0, 500.0, 200.0));
    group.children = vec![2, 3, 4, 5];
    let mut welcome = node("Text", None, Rect::new(150.0, 120.0, 200.0, 20.0));
    welcome.value = Some("Welcome".into());
    let mut press = node("Button", Some("Press me"), Rect::new(100.0, 160.0, 100.0, 20.0));
    press.pressable = true;
    let mut field = node("TextField", None, Rect::new(150.0, 200.0, 200.0, 20.0));
    field.placeholder = Some("Type here".into());
    field.focused = true;
    let mut docs = node("Link", Some("Docs"), Rect::new(100.0, 240.0, 100.0, 20.0));
    docs.pressable = true;
    let mut remember = node("CheckBox", Some("Remember me"), Rect::new(100.0, 280.0, 100.0, 20.0));
    remember.is_on = Some(true);
    remember.pressable = true;
    let mut save = node("Button", Some("Save"), Rect::new(100.0, 320.0, 100.0, 20.0));
    save.disabled = true;
    save.pressable = true;
    let mut password = node("SecureTextField", None, Rect::new(100.0, 360.0, 100.0, 20.0));
    password.value = Some("hunter2".into());
    password.secure = true;
    let mut far = node("Text", None, Rect::new(2000.0, 2000.0, 50.0, 20.0));
    far.value = Some("Far away".into());

    let app_window = WindowInfo {
        id: 1,
        pid: APP_PID,
        app: "Fixture".into(),
        title: "observee fixture".into(),
        bounds: Rect::new(100.0, 100.0, 500.0, 400.0),
    };
    let blocked_window = WindowInfo {
        id: 2,
        pid: BLOCKED_PID,
        app: "1Password".into(),
        title: "Bank login".into(),
        bounds: Rect::new(700.0, 100.0, 300.0, 300.0),
    };
    let host_window = WindowInfo {
        id: 3,
        pid: HOST_PID,
        app: "Terminal".into(),
        title: "claude".into(),
        bounds: Rect::new(0.0, 600.0, 800.0, 300.0),
    };
    Fake {
        nodes: RefCell::new(vec![window, group, welcome, press, field, docs, remember, save, password, far]),
        events: RefCell::new(Vec::new()),
        frontmost: RefCell::new(AppRef { pid: APP_PID, name: "Fixture".into() }),
        windows: vec![app_window, blocked_window, host_window],
        ocr: vec![
            OcrText { line: "Welcome to the fixture".into(), frame: Rect::new(150.0, 120.0, 220.0, 20.0) },
            OcrText { line: "Sign in".into(), frame: Rect::new(400.0, 400.0, 60.0, 20.0) },
            OcrText { line: "Sign in with Apple".into(), frame: Rect::new(400.0, 440.0, 160.0, 20.0) },
        ],
        screen_allowed: true,
        background: true,
        inserts: true,
        hidden_windows: false,
        signs: RefCell::new(Vec::new()),
        selection: RefCell::new(None),
        clipboard: RefCell::new(None),
    }
}

impl Fake {
    pub fn app(&self) -> AppRef {
        AppRef { pid: APP_PID, name: "Fixture".into() }
    }

    pub fn screen(&self) -> Screen {
        Screen::new(self.display_bounds(), DEFAULT_MAX_EDGE)
    }

    pub fn rename(&self, id: Id, title: &str) {
        self.nodes.borrow_mut()[id].title = Some(title.into());
    }

    pub fn set_frontmost(&self, pid: i32, name: &str) {
        *self.frontmost.borrow_mut() = AppRef { pid, name: name.into() };
    }

    pub fn events(&self) -> Vec<Event> {
        self.events.borrow().clone()
    }

    pub fn set_kind(&self, id: Id, kind: &'static str) {
        self.nodes.borrow_mut()[id].kind = kind;
    }

    pub fn value(&self, id: Id) -> Option<String> {
        self.nodes.borrow()[id].value.clone()
    }

    fn record(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }
}

impl Platform for Fake {
    type Element = Id;

    fn name(&self) -> &'static str {
        "Fake"
    }

    fn host_app(&self) -> String {
        "Terminal".into()
    }

    fn primary_is_command(&self) -> bool {
        true
    }

    fn checks(&self, _prompt: bool) -> Vec<Check> {
        vec![Check { ok: true, name: "Everything".into(), fix: String::new() }]
    }

    fn require_screen(&self) -> Result<()> {
        if self.screen_allowed { Ok(()) } else { fail("Screen Recording is off for Terminal.") }
    }

    fn require_control(&self) -> Result<()> {
        Ok(())
    }

    fn can_screen(&self) -> bool {
        self.screen_allowed
    }

    fn can_control(&self) -> bool {
        true
    }

    fn display_bounds(&self) -> Vec<Rect> {
        vec![Rect::new(0.0, 0.0, 1512.0, 982.0)]
    }

    fn windows(&self) -> Vec<WindowInfo> {
        self.windows.clone()
    }

    fn frontmost_app(&self) -> Option<AppRef> {
        Some(self.frontmost.borrow().clone())
    }

    fn running_apps(&self) -> Vec<AppRef> {
        vec![self.app()]
    }

    fn app_identity(&self, pid: i32) -> (Option<String>, Option<String>) {
        match pid {
            APP_PID => (Some("Fixture".into()), Some("dev.observee.fixture".into())),
            BLOCKED_PID => (Some("1Password".into()), Some("com.1password.1password".into())),
            HOST_PID => (Some("Terminal".into()), Some("com.apple.Terminal".into())),
            _ => (None, None),
        }
    }

    fn is_host_app(&self, app: &AppRef) -> bool {
        app.pid == HOST_PID
    }

    fn activate(&self, app: &AppRef) -> Result<()> {
        self.events.borrow_mut().push(Event::Activate(app.pid));
        *self.frontmost.borrow_mut() = app.clone();
        Ok(())
    }

    fn open(&self, _app: Option<&str>, _url: Option<&str>) -> Result<()> {
        self.record(Event::Open { background: false });
        Ok(())
    }

    fn with_app_in_front<R>(&self, app: &AppRef, action: impl FnOnce() -> R) -> Result<(R, Option<AppRef>)> {
        let previous = Some(self.frontmost.borrow().clone()).filter(|front| front.pid != app.pid);
        self.record(Event::Front(app.pid));
        Ok((action(), previous))
    }

    fn open_in_background(&self, _app: Option<&str>, _url: Option<&str>) -> Result<()> {
        self.record(Event::Open { background: true });
        Ok(())
    }

    fn has_hidden_windows(&self, _pid: i32) -> bool {
        self.hidden_windows
    }

    fn capture_screen(&self, rect: Rect) -> Result<Frame> {
        self.require_screen()?;
        let image = image::RgbaImage::from_pixel(
            (rect.width * 2.0) as u32,
            (rect.height * 2.0) as u32,
            image::Rgba([255, 255, 255, 255]),
        );
        Ok(Frame::new(image, rect))
    }

    fn capture_window(&self, window: &WindowInfo) -> Result<Frame> {
        self.capture_screen(window.bounds)
    }

    fn recognize_text(&self, frame: &Frame, query: Option<&str>) -> Result<Vec<OcrText>> {
        let visible = self.ocr.iter().filter(|line| frame.area.intersects(&line.frame));
        Ok(match query {
            None => visible.cloned().collect(),
            Some(query) => visible
                .flat_map(|line| {
                    let count = line.line.chars().count() as f64;
                    text::ranges(query, &line.line).into_iter().map(move |range| {
                        let width = line.frame.width / count;
                        OcrText {
                            line: line.line.clone(),
                            frame: Rect::new(
                                line.frame.x + width * range.start as f64,
                                line.frame.y,
                                width * range.len() as f64,
                                line.frame.height,
                            ),
                        }
                    })
                })
                .collect(),
        })
    }

    fn ui_windows(&self, app: &AppRef) -> Vec<Id> {
        if app.pid == APP_PID { vec![0] } else { Vec::new() }
    }

    fn ui_focused_window(&self, app: &AppRef) -> Option<Id> {
        (app.pid == APP_PID).then_some(0)
    }

    fn ui_focused_element(&self, app: &AppRef) -> Option<Id> {
        if app.pid != APP_PID {
            return None;
        }
        self.nodes.borrow().iter().position(|node| node.focused)
    }

    fn ui_node(&self, element: &Id) -> Option<UiNode<Id>> {
        let nodes = self.nodes.borrow();
        let node = nodes.get(*element)?;
        Some(UiNode {
            kind: node.kind.into(),
            title: node.title.clone(),
            detail: None,
            value: node.value.clone(),
            placeholder: node.placeholder.clone(),
            is_on: node.is_on,
            frame: Some(node.frame),
            children: node.children.clone(),
            focused: node.focused,
            enabled: !node.disabled,
            selected: false,
            secure: node.secure,
            pressable: node.pressable,
        })
    }

    fn ui_children(&self, element: &Id) -> Vec<Id> {
        self.nodes.borrow().get(*element).map(|node| node.children.clone()).unwrap_or_default()
    }

    fn ui_same(&self, a: &Id, b: &Id) -> bool {
        a == b
    }

    fn ui_press(&self, element: &Id) -> bool {
        self.events.borrow_mut().push(Event::Press(*element));
        true
    }

    fn ui_focus(&self, element: &Id) -> bool {
        for (index, node) in self.nodes.borrow_mut().iter_mut().enumerate() {
            node.focused = index == *element;
        }
        self.record(Event::Focus(*element));
        true
    }

    fn ui_element_in_app_at(&self, pid: i32, point: Point) -> Option<Id> {
        (pid == APP_PID).then(|| self.ui_element_at(point).map(|(id, _)| id)).flatten()
    }

    fn ui_parent(&self, element: &Id) -> Option<Id> {
        self.nodes.borrow().iter().position(|node| node.children.contains(element))
    }

    fn ui_window(&self, _element: &Id) -> Option<Id> {
        Some(0)
    }

    fn ui_value(&self, element: &Id) -> Option<String> {
        let nodes = self.nodes.borrow();
        let node = nodes.get(*element)?;
        if node.secure { None } else { Some(node.value.clone().unwrap_or_default()) }
    }

    /// Replaces the selection if there is one, otherwise adds to the end.
    fn ui_insert_text(&self, element: &Id, text: &str) -> bool {
        self.record(Event::Insert(*element, text.into()));
        if self.inserts {
            let mut nodes = self.nodes.borrow_mut();
            let node = &mut nodes[*element];
            let old: Vec<char> = node.value.clone().unwrap_or_default().chars().collect();
            let (start, length) = match self.selection.take() {
                Some((id, start, length)) if id == *element => (start, length),
                _ => (old.len(), 0),
            };
            let new: String = old[..start]
                .iter()
                .chain(text.chars().collect::<Vec<_>>().iter())
                .chain(&old[start + length..])
                .collect();
            node.value = Some(new);
        }
        true
    }

    fn ui_selection(&self, element: &Id) -> Option<(usize, usize)> {
        match *self.selection.borrow() {
            Some((id, start, length)) if id == *element => Some((start, length)),
            _ => Some((0, 0)),
        }
    }

    fn ui_select(&self, element: &Id, start: usize, length: usize) -> bool {
        *self.selection.borrow_mut() = Some((*element, start, length));
        true
    }

    fn ui_selected_text(&self, element: &Id) -> Option<String> {
        let (start, length) = self.ui_selection(element)?;
        Some(self.ui_value(element)?.chars().skip(start).take(length).collect())
    }

    fn clipboard_text(&self) -> Option<String> {
        self.clipboard.borrow().clone()
    }

    fn set_clipboard_text(&self, text: &str) -> bool {
        *self.clipboard.borrow_mut() = Some(text.into());
        true
    }

    fn ui_set_value(&self, element: &Id, value: &str) -> bool {
        self.record(Event::SetValue(*element, value.into()));
        self.nodes.borrow_mut()[*element].value = Some(value.into());
        true
    }

    fn ui_perform(&self, element: &Id, action: UiAction) -> bool {
        self.record(Event::Perform(*element, action));
        true
    }

    fn ui_element_at(&self, point: Point) -> Option<(Id, Option<i32>)> {
        let nodes = self.nodes.borrow();
        // The deepest element whose frame contains the point.
        (0..nodes.len()).rev().find(|id| nodes[*id].frame.contains(point)).map(|id| (id, Some(APP_PID)))
    }

    fn mouse_location(&self) -> Point {
        Point::new(10.0, 10.0)
    }

    fn move_mouse(&self, _to: Point) {}

    fn click(&self, at: Point, button: MouseButton, count: u32) {
        self.events.borrow_mut().push(Event::Click(at, button, count));
    }

    fn drag(&self, _from: Point, _to: Point) {}

    fn scroll(&self, at: Point, direction: ScrollDirection, steps: u32) {
        self.events.borrow_mut().push(Event::Scroll(at, direction, steps));
    }

    fn type_text(&self, text: &str) {
        self.events.borrow_mut().push(Event::Type(text.into()));
    }

    fn press_key(&self, combo: &Combo) -> Result<()> {
        self.events.borrow_mut().push(Event::Key(combo.clone()));
        Ok(())
    }

    fn background_input(&self) -> bool {
        self.background
    }

    fn click_in(&self, window: &WindowInfo, at: Point, button: MouseButton, count: u32) {
        self.record(Event::ClickIn(window.id, at, button, count));
    }

    fn scroll_in(&self, window: &WindowInfo, at: Point, direction: ScrollDirection, steps: u32) {
        self.record(Event::ScrollIn(window.id, at, direction, steps));
    }

    fn drag_in(&self, window: &WindowInfo, from: Point, to: Point) {
        self.record(Event::DragIn(window.id, from, to));
    }

    /// Keys reach the focused element, like a real app's.
    fn type_text_in(&self, pid: i32, text: &str) {
        self.record(Event::TypeIn(pid, text.into()));
        if pid == APP_PID {
            if let Some(node) = self.nodes.borrow_mut().iter_mut().find(|node| node.focused) {
                node.value = Some(node.value.clone().unwrap_or_default() + text);
            }
        }
    }

    fn press_key_in(&self, pid: i32, combo: &Combo) -> Result<()> {
        self.record(Event::KeyIn(pid, combo.clone()));
        Ok(())
    }

    /// The fixture's menus have ⌘A (Edit → Select All) and ⌘S (File → Save).
    fn press_menu_shortcut(&self, _app: &AppRef, combo: &Combo) -> Option<String> {
        if !combo.modifiers.command || combo.modifiers.shift {
            return None;
        }
        let path = match combo.key {
            "a" => "Edit → Select All",
            "s" => "File → Save",
            _ => return None,
        };
        self.record(Event::Menu(path.into()));
        Some(path.into())
    }

    fn show_activity(&self, _area: Rect, label: &str) {
        self.signs.borrow_mut().push(label.into());
    }
}
