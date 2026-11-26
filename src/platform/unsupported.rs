//! Stands in on systems without a backend yet, so the crate builds everywhere and every tool says
//! clearly what's missing instead of failing oddly.

use super::{AppRef, Check, MouseButton, OcrText, Platform, ScrollDirection, WindowInfo};
use crate::frame::Frame;
use crate::geometry::{Point, Rect};
use crate::keys::Combo;
use crate::ui::UiNode;
use crate::util::{Result, fail};

pub struct Unsupported;

const MESSAGE: &str = "observee doesn't support this operating system yet. macOS works today; Linux and Windows \
                       are in progress (see DESIGN.md).";

impl Unsupported {
    pub fn new() -> Self {
        Unsupported
    }
}

impl Platform for Unsupported {
    type Element = ();

    fn name(&self) -> &'static str {
        if cfg!(windows) { "Windows (not supported yet)" } else { "Linux (not supported yet)" }
    }

    fn host_app(&self) -> String {
        std::env::var("TERM_PROGRAM").unwrap_or_else(|_| "your terminal".into())
    }

    fn checks(&self, _prompt: bool) -> Vec<Check> {
        vec![Check { ok: false, name: "A backend for this system".into(), fix: MESSAGE.into() }]
    }

    fn require_screen(&self) -> Result<()> {
        fail(MESSAGE)
    }

    fn require_control(&self) -> Result<()> {
        fail(MESSAGE)
    }

    fn can_screen(&self) -> bool {
        false
    }

    fn can_control(&self) -> bool {
        false
    }

    fn display_bounds(&self) -> Vec<Rect> {
        Vec::new()
    }

    fn windows(&self) -> Vec<WindowInfo> {
        Vec::new()
    }

    fn frontmost_app(&self) -> Option<AppRef> {
        None
    }

    fn running_apps(&self) -> Vec<AppRef> {
        Vec::new()
    }

    fn app_identity(&self, _pid: i32) -> (Option<String>, Option<String>) {
        (None, None)
    }

    fn is_host_app(&self, _app: &AppRef) -> bool {
        false
    }

    fn activate(&self, _app: &AppRef) -> Result<()> {
        fail(MESSAGE)
    }

    fn open(&self, _app: Option<&str>, _url: Option<&str>) -> Result<()> {
        fail(MESSAGE)
    }

    fn capture_screen(&self, _rect: Rect) -> Result<Frame> {
        fail(MESSAGE)
    }

    fn capture_window(&self, _window: &WindowInfo) -> Result<Frame> {
        fail(MESSAGE)
    }

    fn recognize_text(&self, _frame: &Frame, _query: Option<&str>) -> Result<Vec<OcrText>> {
        fail(MESSAGE)
    }

    fn ui_windows(&self, _app: &AppRef) -> Vec<()> {
        Vec::new()
    }

    fn ui_focused_window(&self, _app: &AppRef) -> Option<()> {
        None
    }

    fn ui_focused_element(&self, _app: &AppRef) -> Option<()> {
        None
    }

    fn ui_node(&self, _element: &()) -> Option<UiNode<()>> {
        None
    }

    fn ui_children(&self, _element: &()) -> Vec<()> {
        Vec::new()
    }

    fn ui_same(&self, _a: &(), _b: &()) -> bool {
        false
    }

    fn ui_press(&self, _element: &()) -> bool {
        false
    }

    fn ui_focus(&self, _element: &()) -> bool {
        false
    }

    fn ui_element_at(&self, _point: Point) -> Option<((), Option<i32>)> {
        None
    }

    fn mouse_location(&self) -> Point {
        Point::default()
    }

    fn move_mouse(&self, _to: Point) {}

    fn click(&self, _at: Point, _button: MouseButton, _count: u32) {}

    fn drag(&self, _from: Point, _to: Point) {}

    fn scroll(&self, _at: Point, _direction: ScrollDirection, _steps: u32) {}

    fn type_text(&self, _text: &str) {}

    fn press_key(&self, _combo: &Combo) -> Result<()> {
        fail(MESSAGE)
    }
}
