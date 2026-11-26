//! An in-memory platform for tests: a small window tree, a few windows, and recorded input.

use std::cell::RefCell;

use super::{AppRef, Check, MouseButton, OcrText, Platform, ScrollDirection, WindowInfo};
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
    Click(Point, MouseButton, u32),
    Type(String),
    Key(Combo),
    Scroll(Point, ScrollDirection, u32),
    Activate(i32),
}

pub struct Fake {
    pub nodes: RefCell<Vec<Node>>,
    pub events: RefCell<Vec<Event>>,
    pub frontmost: RefCell<AppRef>,
    pub windows: Vec<WindowInfo>,
    pub ocr: Vec<OcrText>,
    pub screen_allowed: bool,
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
        Vec::new()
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
        Ok(())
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
}
