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

/// The process that draws the activity sign: `observee overlay`, started by observee itself.
pub fn run_overlay() -> i32 {
    #[cfg(target_os = "macos")]
    return macos::run_overlay();
    #[cfg(not(target_os = "macos"))]
    0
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

/// Accessibility actions besides pressing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiAction {
    /// Open the element's context menu, like a right click.
    ShowMenu,
    /// Scroll its containers until the element is in view.
    ScrollToVisible,
    /// Act like Return in a text field: its default action, e.g. search or submit.
    Confirm,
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
    /// The app's own element at a point, even where another app's window covers it.
    fn ui_element_in_app_at(&self, _pid: i32, _point: Point) -> Option<Self::Element> {
        None
    }
    fn ui_parent(&self, _element: &Self::Element) -> Option<Self::Element> {
        None
    }
    /// The window an element is in.
    fn ui_window(&self, _element: &Self::Element) -> Option<Self::Element> {
        None
    }
    /// The whole current value, for checking that typing arrived. None for secure fields.
    fn ui_value(&self, _element: &Self::Element) -> Option<String> {
        None
    }
    /// Inserts text at the element's caret, replacing its selection, without keystrokes.
    fn ui_insert_text(&self, _element: &Self::Element, _text: &str) -> bool {
        false
    }
    fn ui_set_value(&self, _element: &Self::Element, _value: &str) -> bool {
        false
    }
    fn ui_perform(&self, _element: &Self::Element, _action: UiAction) -> bool {
        false
    }
    /// The selection in a text element as (start, length), counted in UTF-16 units.
    fn ui_selection(&self, _element: &Self::Element) -> Option<(usize, usize)> {
        None
    }
    fn ui_select(&self, _element: &Self::Element, _start: usize, _length: usize) -> bool {
        false
    }
    fn ui_selected_text(&self, _element: &Self::Element) -> Option<String> {
        None
    }
    fn clipboard_text(&self) -> Option<String> {
        None
    }
    fn set_clipboard_text(&self, _text: &str) -> bool {
        false
    }

    // Input
    fn mouse_location(&self) -> Point;
    fn move_mouse(&self, to: Point);
    fn click(&self, at: Point, button: MouseButton, count: u32);
    fn drag(&self, from: Point, to: Point);
    fn scroll(&self, at: Point, direction: ScrollDirection, steps: u32);
    fn type_text(&self, text: &str);
    fn press_key(&self, combo: &Combo) -> Result<()>;

    // Background input: events that reach one app without bringing it forward or moving the
    // pointer, so the user keeps their mouse and keyboard. The `_in` methods are only called when
    // `background_input` is true.
    fn background_input(&self) -> bool {
        false
    }
    /// Mouse events sent only to this window's app. Web views ignore them; native views don't.
    fn click_in(&self, _window: &WindowInfo, _at: Point, _button: MouseButton, _count: u32) {}
    fn scroll_in(&self, _window: &WindowInfo, _at: Point, _direction: ScrollDirection, _steps: u32) {}
    fn drag_in(&self, _window: &WindowInfo, _from: Point, _to: Point) {}
    fn move_mouse_in(&self, _window: &WindowInfo, _to: Point) {}
    /// Keys sent only to this app. Its focused window's focused element gets them.
    fn type_text_in(&self, _pid: i32, _text: &str) {}
    fn press_key_in(&self, _pid: i32, _combo: &Combo) -> Result<()> {
        fail("Background keys aren't supported here.")
    }
    /// Presses the app's menu item for this shortcut, the way the shortcut would. Returns the
    /// item's menu path, e.g. "Edit → Select All". Menus only take shortcuts in the front app, so
    /// this is how shortcuts reach a background app.
    fn press_menu_shortcut(&self, _app: &AppRef, _combo: &Combo) -> Option<String> {
        None
    }
    /// Brings the app forward for one action, then puts back the app that was in front. For apps
    /// that take input only in front: the pointer never moves, and keys the user types meanwhile
    /// are held and then given to their own app. Returns the action's result and the app put back.
    fn with_app_in_front<R>(&self, app: &AppRef, action: impl FnOnce() -> R) -> Result<(R, Option<AppRef>)> {
        self.activate(app)?;
        Ok((action(), None))
    }
    /// Opens an app or URL without bringing it forward.
    fn open_in_background(&self, app: Option<&str>, url: Option<&str>) -> Result<()> {
        self.open(app, url)
    }
    /// Whether the app has windows that can't be seen or read now: minimized, hidden, or on
    /// another Space (for example behind a full-screen app).
    fn has_hidden_windows(&self, _pid: i32) -> bool {
        false
    }

    /// Shows the user where observee is working: an outline around `area` with a short label.
    /// It fades out by itself, and isn't in screenshots.
    fn show_activity(&self, _area: Rect, _label: &str) {}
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
