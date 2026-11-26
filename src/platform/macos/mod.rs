//! macOS: Accessibility for the interface, CGEvent for input, `screencapture` for pixels and
//! Vision for text recognition.

mod apps;
mod ax;
mod ocr;
mod sys;

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::dictionary::CFDictionaryRef;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;

use self::ax::AXUIElement;
use self::sys::*;
use super::{AppRef, Check, MouseButton, OcrText, Platform, ScrollDirection, WindowInfo, wait_until_frontmost};
use crate::frame::Frame;
use crate::geometry::{Point, Rect};
use crate::keys::Combo;
use crate::ui::UiNode;
use crate::util::{Result, fail, run, sleep_ms, temp_dir};

pub struct MacOS;

static ASKED_FOR_SCREEN: AtomicBool = AtomicBool::new(false);
static ASKED_FOR_ACCESSIBILITY: AtomicBool = AtomicBool::new(false);

impl MacOS {
    pub fn new() -> Self {
        MacOS
    }

    fn screen_fix(&self) -> String {
        format!(
            "System Settings → Privacy & Security → Screen & System Audio Recording → turn on {}, then quit and reopen it.",
            self.host_app()
        )
    }

    fn accessibility_fix(&self) -> String {
        format!(
            "System Settings → Privacy & Security → Accessibility → turn on {}, then quit and reopen it.",
            self.host_app()
        )
    }
}

impl Platform for MacOS {
    type Element = AXUIElement;

    fn name(&self) -> &'static str {
        "macOS"
    }

    /// macOS gives permissions to the app that launched us: the terminal running Claude Code.
    fn host_app(&self) -> String {
        if let Some(name) = std::env::var("__CFBundleIdentifier").ok().and_then(|id| apps::name_for_bundle(&id)) {
            return name;
        }
        std::env::var("TERM_PROGRAM").unwrap_or_else(|_| "the app running Claude Code".into())
    }

    fn primary_is_command(&self) -> bool {
        true
    }

    fn scope<R>(work: impl FnOnce() -> R) -> R {
        objc2::rc::autoreleasepool(|_| work())
    }

    fn checks(&self, prompt: bool) -> Vec<Check> {
        let screen = unsafe { CGPreflightScreenCaptureAccess() };
        if !screen && prompt {
            unsafe { CGRequestScreenCaptureAccess() };
        }
        let accessibility = ax::is_trusted(prompt);
        vec![
            Check {
                ok: screen,
                name: "Screen Recording (screenshot, find_text, window titles)".into(),
                fix: self.screen_fix(),
            },
            Check {
                ok: accessibility,
                name: "Accessibility (read_ui, click, type_text, press_key, scroll, drag)".into(),
                fix: self.accessibility_fix(),
            },
        ]
    }

    fn require_screen(&self) -> Result<()> {
        if unsafe { CGPreflightScreenCaptureAccess() } {
            return Ok(());
        }
        // Asking adds the terminal to the list in System Settings; macOS shows the prompt once.
        if !ASKED_FOR_SCREEN.swap(true, Ordering::Relaxed) {
            unsafe { CGRequestScreenCaptureAccess() };
        }
        fail(format!("Screen Recording is off for {}. {}", self.host_app(), self.screen_fix()))
    }

    fn require_control(&self) -> Result<()> {
        let prompt = !ASKED_FOR_ACCESSIBILITY.swap(true, Ordering::Relaxed);
        if ax::is_trusted(prompt) {
            return Ok(());
        }
        fail(format!(
            "Accessibility is off for {}, so observee can't read interfaces or click and type. {}",
            self.host_app(),
            self.accessibility_fix()
        ))
    }

    fn can_screen(&self) -> bool {
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    fn can_control(&self) -> bool {
        ax::is_trusted(false)
    }

    fn display_bounds(&self) -> Vec<Rect> {
        let mut count = 0u32;
        if unsafe { CGGetActiveDisplayList(0, std::ptr::null_mut(), &mut count) } != 0 || count == 0 {
            return Vec::new();
        }
        let mut ids = vec![0u32; count as usize];
        if unsafe { CGGetActiveDisplayList(count, ids.as_mut_ptr(), &mut count) } != 0 {
            return Vec::new();
        }
        ids.truncate(count as usize);
        let main = unsafe { CGMainDisplayID() };
        // A mirror shows the same pixels as another display, so it isn't a place to click.
        let mut displays: Vec<(bool, Rect)> = ids
            .into_iter()
            .filter(|id| unsafe { CGDisplayMirrorsDisplay(*id) } == 0)
            .map(|id| (id != main, rect(unsafe { CGDisplayBounds(id) })))
            .collect();
        displays.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.x.total_cmp(&b.1.x)).then(a.1.y.total_cmp(&b.1.y)));
        displays.into_iter().map(|(_, bounds)| bounds).collect()
    }

    fn windows(&self) -> Vec<WindowInfo> {
        let raw = unsafe { CGWindowListCopyWindowInfo(WINDOW_LIST_ON_SCREEN_ONLY | WINDOW_LIST_EXCLUDE_DESKTOP, 0) };
        if raw.is_null() {
            return Vec::new();
        }
        let list: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(raw) };
        let own = std::process::id() as i32;
        list.iter()
            .filter_map(|info| {
                let dictionary = info.as_CFTypeRef() as CFDictionaryRef;
                let number = |key: &'static str| value(dictionary, key)?.downcast::<CFNumber>()?.to_f64();
                let string =
                    |key: &'static str| value(dictionary, key)?.downcast::<CFString>().map(|text| text.to_string());
                let pid = number("kCGWindowOwnerPID")? as i32;
                if number("kCGWindowLayer")? != 0.0 || pid == own || number("kCGWindowAlpha").unwrap_or(1.0) <= 0.0 {
                    return None;
                }
                let bounds_info = value(dictionary, "kCGWindowBounds")?;
                let mut bounds = CGRect::default();
                if !unsafe {
                    CGRectMakeWithDictionaryRepresentation(bounds_info.as_CFTypeRef() as CFDictionaryRef, &mut bounds)
                } {
                    return None;
                }
                let bounds = rect(bounds);
                if bounds.width < 40.0 || bounds.height < 40.0 {
                    return None;
                }
                Some(WindowInfo {
                    id: number("kCGWindowNumber")? as u64,
                    pid,
                    app: string("kCGWindowOwnerName").unwrap_or_else(|| apps::identity(pid).0.unwrap_or_default()),
                    title: string("kCGWindowName").unwrap_or_default(),
                    bounds,
                })
            })
            .collect()
    }

    /// Asks Accessibility when allowed, because AppKit's own answer can be stale in a process
    /// without an event loop. Otherwise it's the owner of the frontmost window.
    fn frontmost_app(&self) -> Option<AppRef> {
        if ax::is_trusted(false) {
            if let Some(pid) = ax::element(&ax::system_wide(), "AXFocusedApplication").and_then(|app| ax::pid(&app)) {
                return Some(AppRef { pid, name: apps::identity(pid).0.unwrap_or_else(|| format!("pid {pid}")) });
            }
        }
        self.windows().into_iter().next().map(|window| AppRef { pid: window.pid, name: window.app })
    }

    fn running_apps(&self) -> Vec<AppRef> {
        apps::running()
    }

    fn app_identity(&self, pid: i32) -> (Option<String>, Option<String>) {
        apps::identity(pid)
    }

    fn is_host_app(&self, app: &AppRef) -> bool {
        let host_bundle = std::env::var("__CFBundleIdentifier").ok();
        if host_bundle.is_some() && apps::identity(app.pid).1 == host_bundle {
            return true;
        }
        ancestors().contains(&app.pid)
    }

    fn activate(&self, app: &AppRef) -> Result<()> {
        if self.frontmost_app().is_some_and(|front| front.pid == app.pid) {
            return Ok(());
        }
        ax::set_bool(&ax::application(app.pid), "AXFrontmost", true);
        if wait_until_frontmost(self, app.pid, 1500) {
            return Ok(());
        }
        if let Some(path) = apps::bundle_path(app.pid) {
            let _ = run("/usr/bin/open", &["-a", &path]);
            if wait_until_frontmost(self, app.pid, 1500) {
                return Ok(());
            }
        }
        fail(format!("Couldn't bring {} to the front.", app.name))
    }

    fn open(&self, app: Option<&str>, url: Option<&str>) -> Result<()> {
        let mut arguments = Vec::new();
        if let Some(app) = app {
            arguments.extend(["-a", app]);
        }
        arguments.extend(url);
        let (status, output) = run("/usr/bin/open", &arguments)?;
        if status != 0 {
            return fail(if output.is_empty() { format!("open failed with status {status}.") } else { output });
        }
        Ok(())
    }

    fn capture_screen(&self, rect: Rect) -> Result<Frame> {
        let rect = rect.integral();
        let area = format!("-R{},{},{},{}", rect.x, rect.y, rect.width, rect.height);
        Frame::from_png(screencapture(&[&area])?, rect)
    }

    fn capture_window(&self, window: &WindowInfo) -> Result<Frame> {
        // Without its shadow, the image covers exactly the window's bounds.
        Frame::from_png(screencapture(&[&format!("-l{}", window.id), "-o"])?, window.bounds)
    }

    fn recognize_text(&self, frame: &Frame, query: Option<&str>) -> Result<Vec<OcrText>> {
        ocr::recognize(frame, query)
    }

    /// Electron and Chrome build their accessibility tree only when something asks for it.
    fn prepare_ui(&self, app: &AppRef) {
        let element = ax::application(app.pid);
        if ax::boolean(&element, "AXManualAccessibility") != Some(true)
            && ax::set_bool(&element, "AXManualAccessibility", true)
        {
            sleep_ms(300);
        }
    }

    fn ui_windows(&self, app: &AppRef) -> Vec<AXUIElement> {
        ax::elements(&ax::application(app.pid), "AXWindows")
    }

    fn ui_focused_window(&self, app: &AppRef) -> Option<AXUIElement> {
        let element = ax::application(app.pid);
        ax::element(&element, "AXFocusedWindow").or_else(|| ax::element(&element, "AXMainWindow"))
    }

    fn ui_focused_element(&self, app: &AppRef) -> Option<AXUIElement> {
        ax::element(&ax::application(app.pid), "AXFocusedUIElement")
    }

    fn ui_node(&self, element: &AXUIElement) -> Option<UiNode<AXUIElement>> {
        ax::node(element)
    }

    fn ui_children(&self, element: &AXUIElement) -> Vec<AXUIElement> {
        ax::elements(element, "AXChildren")
    }

    fn ui_same(&self, a: &AXUIElement, b: &AXUIElement) -> bool {
        a == b
    }

    /// A press that opens a modal dialog often times out even though it worked.
    fn ui_press(&self, element: &AXUIElement) -> bool {
        if !ax::actions(element).iter().any(|action| action == "AXPress") {
            return false;
        }
        let result = ax::perform(element, "AXPress");
        if result != AX_SUCCESS && result != AX_CANNOT_COMPLETE {
            return false;
        }
        sleep_ms(150);
        true
    }

    fn ui_focus(&self, element: &AXUIElement) -> bool {
        ax::set_bool(element, "AXFocused", true)
    }

    fn ui_element_at(&self, point: Point) -> Option<(AXUIElement, Option<i32>)> {
        let element = ax::element_at(point)?;
        let pid = ax::pid(&element);
        Some((element, pid))
    }

    fn mouse_location(&self) -> Point {
        let event = unsafe { CGEventCreate(std::ptr::null_mut()) };
        if event.is_null() {
            return Point::default();
        }
        let location = unsafe { CGEventGetLocation(event) };
        release(event);
        Point::new(location.x, location.y)
    }

    fn move_mouse(&self, to: Point) {
        mouse(EVENT_MOUSE_MOVED, to, BUTTON_LEFT, None);
    }

    fn click(&self, at: Point, button: MouseButton, count: u32) {
        let (down, up, code) = match button {
            MouseButton::Left => (EVENT_LEFT_DOWN, EVENT_LEFT_UP, BUTTON_LEFT),
            MouseButton::Right => (EVENT_RIGHT_DOWN, EVENT_RIGHT_UP, BUTTON_RIGHT),
            MouseButton::Middle => (EVENT_OTHER_DOWN, EVENT_OTHER_UP, BUTTON_CENTER),
        };
        // Moving first lets hover effects catch up, like a real pointer.
        self.move_mouse(at);
        sleep_ms(40);
        for state in 1..=count.max(1) {
            mouse(down, at, code, Some(i64::from(state)));
            mouse(up, at, code, Some(i64::from(state)));
            sleep_ms(30);
        }
    }

    fn drag(&self, from: Point, to: Point) {
        self.move_mouse(from);
        sleep_ms(40);
        mouse(EVENT_LEFT_DOWN, from, BUTTON_LEFT, None);
        let steps = 20;
        for step in 1..=steps {
            let t = f64::from(step) / f64::from(steps);
            mouse(
                EVENT_LEFT_DRAGGED,
                Point::new(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t),
                BUTTON_LEFT,
                None,
            );
            sleep_ms(15);
        }
        mouse(EVENT_LEFT_UP, to, BUTTON_LEFT, None);
    }

    /// Each step is one wheel notch of about 60 points.
    fn scroll(&self, at: Point, direction: ScrollDirection, steps: u32) {
        self.move_mouse(at);
        sleep_ms(40);
        let (vertical, horizontal) = match direction {
            ScrollDirection::Up => (60, 0),
            ScrollDirection::Down => (-60, 0),
            ScrollDirection::Left => (0, 60),
            ScrollDirection::Right => (0, -60),
        };
        for _ in 0..steps.max(1) {
            let source = source();
            let event =
                unsafe { CGEventCreateScrollWheelEvent2(source, SCROLL_UNIT_PIXEL, 2, vertical, horizontal, 0) };
            post(event);
            release(source);
            sleep_ms(16);
        }
    }

    /// Types Unicode, so it works with any keyboard layout. Newlines and tabs are sent as the
    /// Return and Tab keys, which apps treat differently from the characters.
    fn type_text(&self, text: &str) {
        for character in text.chars() {
            match character {
                '\n' => key(36, 0),
                '\t' => key(48, 0),
                '\r' => continue,
                _ => {
                    let mut units = [0u16; 2];
                    let units = character.encode_utf16(&mut units);
                    for down in [true, false] {
                        let source = source();
                        let event = unsafe { CGEventCreateKeyboardEvent(source, 0, down) };
                        if !event.is_null() {
                            unsafe {
                                CGEventSetFlags(event, 0);
                                CGEventKeyboardSetUnicodeString(event, units.len(), units.as_ptr());
                            }
                        }
                        post(event);
                        release(source);
                    }
                }
            }
            sleep_ms(8);
        }
    }

    fn press_key(&self, combo: &Combo) -> Result<()> {
        let Some(code) = key_code(combo.key) else { return fail(format!("macOS has no key named {}.", combo.key)) };
        let modifiers = combo.modifiers;
        let flags = [
            (modifiers.command, FLAG_COMMAND),
            (modifiers.control, FLAG_CONTROL),
            (modifiers.option, FLAG_OPTION),
            (modifiers.shift, FLAG_SHIFT),
            (modifiers.function, FLAG_FUNCTION),
        ]
        .into_iter()
        .filter(|(on, _)| *on)
        .fold(0, |flags, (_, flag)| flags | flag);
        key(code, flags);
        Ok(())
    }
}

fn rect(rect: CGRect) -> Rect {
    Rect::new(rect.origin.x, rect.origin.y, rect.size.width, rect.size.height)
}

fn value(dictionary: CFDictionaryRef, key: &'static str) -> Option<CFType> {
    let key = CFString::from_static_string(key);
    let found = unsafe { CFDictionaryGetValue(dictionary, key.as_CFTypeRef()) };
    (!found.is_null()).then(|| unsafe { CFType::wrap_under_get_rule(found) })
}

/// The processes above this one: the shell, the agent, the terminal.
fn ancestors() -> &'static [i32] {
    static ANCESTORS: OnceLock<Vec<i32>> = OnceLock::new();
    ANCESTORS.get_or_init(|| {
        let mut found = Vec::new();
        let mut pid = std::process::id() as i32;
        for _ in 0..32 {
            let parent = run("/bin/ps", &["-o", "ppid=", "-p", &pid.to_string()])
                .ok()
                .and_then(|(_, output)| output.trim().parse::<i32>().ok());
            match parent {
                Some(parent) if parent > 1 => {
                    found.push(parent);
                    pid = parent;
                }
                _ => break,
            }
        }
        found
    })
}

fn screencapture(arguments: &[&str]) -> Result<Vec<u8>> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let folder = temp_dir();
    std::fs::create_dir_all(&folder)?;
    let file = folder.join(format!("capture-{}-{}.png", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)));
    let path = file.to_string_lossy().into_owned();
    let mut all = vec!["-x", "-t", "png"];
    all.extend_from_slice(arguments);
    all.push(&path);
    let (status, output) = run("/usr/sbin/screencapture", &all)?;
    let bytes = std::fs::read(&file);
    let _ = std::fs::remove_file(&file);
    match bytes {
        Ok(bytes) if status == 0 => Ok(bytes),
        _ => fail(format!(
            "The screenshot failed: {}",
            if output.is_empty() { format!("exit status {status}") } else { output }
        )),
    }
}

fn source() -> CGEventSourceRef {
    unsafe { CGEventSourceCreate(EVENT_SOURCE_HID_SYSTEM) }
}

fn release(object: *mut c_void) {
    if !object.is_null() {
        unsafe { CFRelease(object as *const c_void) };
    }
}

/// Posts and releases an event, as real hardware input; macOS drops it silently without
/// Accessibility, so callers check that first.
fn post(event: CGEventRef) {
    if !event.is_null() {
        unsafe { CGEventPost(EVENT_TAP_HID, event) };
        release(event);
    }
}

fn mouse(event_type: u32, at: Point, button: u32, click_state: Option<i64>) {
    let source = source();
    let event = unsafe { CGEventCreateMouseEvent(source, event_type, CGPoint { x: at.x, y: at.y }, button) };
    if let (false, Some(state)) = (event.is_null(), click_state) {
        unsafe { CGEventSetIntegerValueField(event, FIELD_CLICK_STATE, state) };
    }
    post(event);
    release(source);
}

fn key(code: u16, flags: u64) {
    for down in [true, false] {
        let source = source();
        let event = unsafe { CGEventCreateKeyboardEvent(source, code, down) };
        if !event.is_null() {
            unsafe { CGEventSetFlags(event, flags) };
        }
        post(event);
        release(source);
    }
    sleep_ms(20);
}

/// Virtual key codes on the US layout (Carbon's kVK_* constants).
fn key_code(name: &str) -> Option<u16> {
    Some(match name {
        "a" => 0,
        "s" => 1,
        "d" => 2,
        "f" => 3,
        "h" => 4,
        "g" => 5,
        "z" => 6,
        "x" => 7,
        "c" => 8,
        "v" => 9,
        "b" => 11,
        "q" => 12,
        "w" => 13,
        "e" => 14,
        "r" => 15,
        "y" => 16,
        "t" => 17,
        "o" => 31,
        "u" => 32,
        "i" => 34,
        "p" => 35,
        "l" => 37,
        "j" => 38,
        "k" => 40,
        "n" => 45,
        "m" => 46,
        "1" => 18,
        "2" => 19,
        "3" => 20,
        "4" => 21,
        "5" => 23,
        "6" => 22,
        "7" => 26,
        "8" => 28,
        "9" => 25,
        "0" => 29,
        "=" => 24,
        "-" => 27,
        "]" => 30,
        "[" => 33,
        "'" => 39,
        ";" => 41,
        "\\" => 42,
        "," => 43,
        "/" => 44,
        "." => 47,
        "`" => 50,
        "return" => 36,
        "tab" => 48,
        "space" => 49,
        "delete" => 51,
        "escape" => 53,
        "forwarddelete" => 117,
        "home" => 115,
        "end" => 119,
        "pageup" => 116,
        "pagedown" => 121,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        "f1" => 122,
        "f2" => 120,
        "f3" => 99,
        "f4" => 118,
        "f5" => 96,
        "f6" => 97,
        "f7" => 98,
        "f8" => 100,
        "f9" => 101,
        "f10" => 109,
        "f11" => 103,
        "f12" => 111,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::key_code;
    use crate::keys::KEYS;

    #[test]
    fn every_key_has_a_code() {
        for key in KEYS {
            assert!(key_code(key).is_some(), "no macOS key code for {key}");
        }
    }
}
