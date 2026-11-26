//! macOS: Accessibility for the interface, CGEvent for input, `screencapture` for pixels and
//! Vision for text recognition.

mod apps;
mod ax;
mod hold;
mod ocr;
mod overlay;
mod sys;

pub use overlay::run as run_overlay;

use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use core_foundation::array::CFArray;
use core_foundation::base::{CFType, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionaryRef;
use core_foundation::number::CFNumber;
use core_foundation::string::CFString;
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use objc2_foundation::NSString;

use self::ax::AXUIElement;
use self::sys::*;
use super::{
    AppRef, Check, MouseButton, OcrText, Platform, ScrollDirection, UiAction, WindowInfo, wait_until_frontmost,
};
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

    /// The Process Manager's answer comes straight from the system. AppKit's can be stale in a
    /// process without an event loop. Then Accessibility, then the owner of the frontmost window.
    fn frontmost_app(&self) -> Option<AppRef> {
        let mut process = ProcessSerialNumber::default();
        let mut pid = 0;
        if unsafe { GetFrontProcess(&mut process) } == 0 && unsafe { GetProcessPID(&process, &mut pid) } == 0 && pid > 0
        {
            return Some(AppRef { pid, name: apps::identity(pid).0.unwrap_or_else(|| format!("pid {pid}")) });
        }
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
        Frame::from_png(without_sign(|| screencapture(&[&area]))?, rect)
    }

    fn capture_window(&self, window: &WindowInfo) -> Result<Frame> {
        // Without its shadow, the image covers exactly the window's bounds. A window behind others
        // is captured whole.
        Frame::from_png(without_sign(|| screencapture(&[&format!("-l{}", window.id), "-o"]))?, window.bounds)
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

    fn ui_element_in_app_at(&self, pid: i32, point: Point) -> Option<AXUIElement> {
        ax::element_at_in_app(pid, point)
    }

    fn ui_parent(&self, element: &AXUIElement) -> Option<AXUIElement> {
        ax::element(element, "AXParent")
    }

    fn ui_window(&self, element: &AXUIElement) -> Option<AXUIElement> {
        ax::element(element, "AXWindow")
    }

    fn ui_value(&self, element: &AXUIElement) -> Option<String> {
        if ax::is_secure(element) { None } else { ax::string(element, "AXValue") }
    }

    /// Native text views insert at the caret this way. Web pages accept it but ignore it, which
    /// the caller notices because the value doesn't change.
    fn ui_insert_text(&self, element: &AXUIElement, text: &str) -> bool {
        ax::set_string(element, "AXSelectedText", text)
    }

    fn ui_set_value(&self, element: &AXUIElement, value: &str) -> bool {
        ax::set_string(element, "AXValue", value)
    }

    fn ui_selection(&self, element: &AXUIElement) -> Option<(usize, usize)> {
        ax::selection(element)
    }

    fn ui_select(&self, element: &AXUIElement, start: usize, length: usize) -> bool {
        ax::select(element, start, length)
    }

    fn ui_selected_text(&self, element: &AXUIElement) -> Option<String> {
        if ax::is_secure(element) { None } else { ax::string(element, "AXSelectedText") }
    }

    fn clipboard_text(&self) -> Option<String> {
        let board = NSPasteboard::generalPasteboard();
        board.stringForType(unsafe { NSPasteboardTypeString }).map(|text| text.to_string())
    }

    fn set_clipboard_text(&self, text: &str) -> bool {
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        board.setString_forType(&NSString::from_str(text), unsafe { NSPasteboardTypeString })
    }

    fn ui_perform(&self, element: &AXUIElement, action: UiAction) -> bool {
        let name = match action {
            UiAction::ShowMenu => "AXShowMenu",
            UiAction::ScrollToVisible => "AXScrollToVisible",
            UiAction::Confirm => "AXConfirm",
        };
        let done = ax::perform_if_offered(element, name);
        if done {
            sleep_ms(100);
        }
        done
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
        mouse(To::Hid, EVENT_MOUSE_MOVED, to, BUTTON_LEFT, None);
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
            mouse(To::Hid, down, at, code, Some(i64::from(state)));
            mouse(To::Hid, up, at, code, Some(i64::from(state)));
            sleep_ms(30);
        }
    }

    fn drag(&self, from: Point, to: Point) {
        self.move_mouse(from);
        sleep_ms(40);
        drag_with(To::Hid, from, to);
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
            let source = source(To::Hid);
            let event =
                unsafe { CGEventCreateScrollWheelEvent2(source, SCROLL_UNIT_PIXEL, 2, vertical, horizontal, 0) };
            post(event, To::Hid);
            release(source);
            sleep_ms(16);
        }
    }

    fn type_text(&self, text: &str) {
        type_with(To::Hid, text);
    }

    fn press_key(&self, combo: &Combo) -> Result<()> {
        press_with(To::Hid, combo)
    }

    fn background_input(&self) -> bool {
        true
    }

    fn click_in(&self, window: &WindowInfo, at: Point, button: MouseButton, count: u32) {
        let (down, up, code) = match button {
            MouseButton::Left => (EVENT_LEFT_DOWN, EVENT_LEFT_UP, BUTTON_LEFT),
            MouseButton::Right => (EVENT_RIGHT_DOWN, EVENT_RIGHT_UP, BUTTON_RIGHT),
            MouseButton::Middle => (EVENT_OTHER_DOWN, EVENT_OTHER_UP, BUTTON_CENTER),
        };
        let to = To::Window(window);
        mouse(to, EVENT_MOUSE_MOVED, at, BUTTON_LEFT, None);
        sleep_ms(30);
        for state in 1..=count.max(1) {
            mouse(to, down, at, code, Some(i64::from(state)));
            // Held like a real click: a button tracks the press until the release arrives, and
            // iPhone Mirroring passes on only taps that last.
            sleep_ms(60);
            mouse(to, up, at, code, Some(i64::from(state)));
            sleep_ms(30);
        }
    }

    fn scroll_in(&self, window: &WindowInfo, at: Point, direction: ScrollDirection, steps: u32) {
        let (vertical, horizontal) = match direction {
            ScrollDirection::Up => (60, 0),
            ScrollDirection::Down => (-60, 0),
            ScrollDirection::Left => (0, 60),
            ScrollDirection::Right => (0, -60),
        };
        let to = To::Window(window);
        for _ in 0..steps.max(1) {
            let source = source(to);
            let event =
                unsafe { CGEventCreateScrollWheelEvent2(source, SCROLL_UNIT_PIXEL, 2, vertical, horizontal, 0) };
            if !event.is_null() {
                unsafe { CGEventSetLocation(event, CGPoint { x: at.x, y: at.y }) };
                aim(event, window, at);
            }
            post(event, to);
            release(source);
            sleep_ms(16);
        }
    }

    fn drag_in(&self, window: &WindowInfo, from: Point, to: Point) {
        mouse(To::Window(window), EVENT_MOUSE_MOVED, from, BUTTON_LEFT, None);
        sleep_ms(30);
        drag_with(To::Window(window), from, to);
    }

    fn move_mouse_in(&self, window: &WindowInfo, to: Point) {
        mouse(To::Window(window), EVENT_MOUSE_MOVED, to, BUTTON_LEFT, None);
    }

    fn type_text_in(&self, pid: i32, text: &str) {
        type_with(To::App(pid), text);
    }

    fn press_key_in(&self, pid: i32, combo: &Combo) -> Result<()> {
        press_with(To::App(pid), combo)
    }

    fn press_menu_shortcut(&self, app: &AppRef, combo: &Combo) -> Option<String> {
        let modifiers = combo.modifiers;
        let shortcut = ax::Shortcut {
            character: menu_character(combo.key),
            key_code: key_code(combo.key),
            command: modifiers.command,
            shift: modifiers.shift,
            option: modifiers.option,
            control: modifiers.control,
        };
        let path = ax::press_menu_shortcut(app.pid, &shortcut)?;
        sleep_ms(100);
        Some(path)
    }

    fn with_app_in_front<R>(&self, app: &AppRef, action: impl FnOnce() -> R) -> Result<(R, Option<AppRef>)> {
        // Several agents may each run observee: one moment in front at a time, so each puts back
        // the user's app rather than an app another agent brought forward.
        let _turn = FrontTurn::take();
        wait_for_a_pause();
        let previous = self.frontmost_app().filter(|front| front.pid != app.pid);
        // Dropped on every way out of here, which gives the user their keys back.
        let hold = previous.as_ref().and_then(|_| hold::KeyHold::start());
        self.activate(app)?;
        // Let its window become the key window, then let it handle the events while in front.
        sleep_ms(80);
        let result = action();
        sleep_ms(150);
        if let Some(previous) = &previous {
            let _ = self.activate(previous);
        }
        drop(hold);
        Ok((result, previous))
    }

    fn open_in_background(&self, app: Option<&str>, url: Option<&str>) -> Result<()> {
        let mut arguments = vec!["-g"];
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

    /// Windows that exist but aren't on screen. Apps keep small invisible helper windows, so only
    /// sizable, titled ones count.
    fn has_hidden_windows(&self, pid: i32) -> bool {
        let raw = unsafe { CGWindowListCopyWindowInfo(WINDOW_LIST_ALL, 0) };
        if raw.is_null() {
            return false;
        }
        let list: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(raw) };
        list.iter().any(|info| {
            let dictionary = info.as_CFTypeRef() as CFDictionaryRef;
            let number = |key: &'static str| value(dictionary, key)?.downcast::<CFNumber>()?.to_f64();
            let titled = value(dictionary, "kCGWindowName")
                .and_then(|name| name.downcast::<CFString>())
                .is_some_and(|name| !name.to_string().is_empty());
            let mut bounds = CGRect::default();
            let sized = value(dictionary, "kCGWindowBounds").is_some_and(|info| unsafe {
                CGRectMakeWithDictionaryRepresentation(info.as_CFTypeRef() as CFDictionaryRef, &mut bounds)
            }) && bounds.size.width >= 100.0
                && bounds.size.height >= 100.0;
            number("kCGWindowOwnerPID") == Some(f64::from(pid))
                && number("kCGWindowLayer") == Some(0.0)
                && !value(dictionary, "kCGWindowIsOnscreen")
                    .and_then(|on| on.downcast::<CFBoolean>())
                    .is_some_and(bool::from)
                && titled
                && sized
        })
    }

    fn show_activity(&self, area: Rect, label: &str) {
        overlay::show(area, label);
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

/// A turn at bringing an app forward, shared by every observee process through a lock file. The
/// turn lasts as long as the file is open.
struct FrontTurn(#[allow(dead_code)] Option<std::fs::File>);

impl FrontTurn {
    fn take() -> FrontTurn {
        unsafe extern "C" {
            fn flock(fd: i32, operation: i32) -> i32;
        }
        const LOCK_EXCLUSIVE: i32 = 2;
        let folder = temp_dir();
        let _ = std::fs::create_dir_all(&folder);
        let file = std::fs::OpenOptions::new().create(true).append(true).open(folder.join("front.lock")).ok();
        // Without the file, go ahead alone rather than not at all. The lock goes with the file.
        if let Some(file) = &file {
            use std::os::fd::AsRawFd;
            unsafe { flock(file.as_raw_fd(), LOCK_EXCLUSIVE) };
        }
        FrontTurn(file)
    }
}

/// Waits until the user stops typing and clicking for a moment, so bringing an app forward
/// doesn't land in the middle of what they're doing. After a few seconds of nonstop use it goes
/// ahead anyway; their keys are held then.
fn wait_for_a_pause() {
    const PAUSE: f64 = 0.5;
    let busy = || {
        let since = |event_type| unsafe { CGEventSourceSecondsSinceLastEventType(EVENT_SOURCE_HID_SYSTEM, event_type) };
        let held = [BUTTON_LEFT, BUTTON_RIGHT, BUTTON_CENTER]
            .into_iter()
            .any(|button| unsafe { CGEventSourceButtonState(EVENT_SOURCE_HID_SYSTEM, button) });
        held || [
            EVENT_KEY_DOWN,
            EVENT_FLAGS_CHANGED,
            EVENT_LEFT_DOWN,
            EVENT_LEFT_DRAGGED,
            EVENT_RIGHT_DOWN,
            EVENT_OTHER_DOWN,
        ]
        .into_iter()
        .any(|event_type| since(event_type) < PAUSE)
    };
    let start = std::time::Instant::now();
    while busy() && start.elapsed() < std::time::Duration::from_secs(5) {
        sleep_ms(50);
    }
}

/// Runs a capture with the activity sign out of the way, then puts it back.
fn without_sign<T>(capture: impl FnOnce() -> T) -> T {
    let was_showing = overlay::hide_for_capture();
    let result = capture();
    if was_showing {
        overlay::restore();
    }
    result
}

/// Where an event goes: the system's input stream, as if from real hardware (it moves the
/// pointer and lands in the front app), or one app's process only.
#[derive(Clone, Copy)]
enum To<'a> {
    Hid,
    App(i32),
    /// One app's window: mouse events carry the window and where in it they land.
    Window(&'a WindowInfo),
}

fn source(to: To) -> CGEventSourceRef {
    let state = if matches!(to, To::Hid) { EVENT_SOURCE_HID_SYSTEM } else { EVENT_SOURCE_PRIVATE };
    unsafe { CGEventSourceCreate(state) }
}

fn release(object: *mut c_void) {
    if !object.is_null() {
        unsafe { CFRelease(object as *const c_void) };
    }
}

/// Posts and releases an event. macOS drops it silently without Accessibility, so callers check
/// that first.
fn post(event: CGEventRef, to: To) {
    if event.is_null() {
        return;
    }
    match to {
        To::Hid => unsafe { CGEventPost(EVENT_TAP_HID, event) },
        To::App(pid) => unsafe { CGEventPostToPid(pid, event) },
        To::Window(window) => unsafe { CGEventPostToPid(window.pid, event) },
    }
    release(event);
}

/// Points a mouse event at one window, as the window server would for a real one.
fn aim(event: CGEventRef, window: &WindowInfo, at: Point) {
    let inside = CGPoint { x: at.x - window.bounds.x, y: at.y - window.bounds.y };
    unsafe {
        CGEventSetWindowLocation(event, inside);
        for field in [FIELD_WINDOW, FIELD_WINDOW_UNDER_POINTER, FIELD_WINDOW_UNDER_POINTER_THAT_CAN_HANDLE] {
            CGEventSetIntegerValueField(event, field, window.id as i64);
        }
    }
}

fn mouse(to: To, event_type: u32, at: Point, button: u32, click_state: Option<i64>) {
    let source = source(to);
    let event = unsafe { CGEventCreateMouseEvent(source, event_type, CGPoint { x: at.x, y: at.y }, button) };
    if !event.is_null() {
        if let Some(state) = click_state {
            unsafe { CGEventSetIntegerValueField(event, FIELD_CLICK_STATE, state) };
        }
        if let To::Window(window) = to {
            aim(event, window, at);
        }
    }
    post(event, to);
    release(source);
}

fn drag_with(to: To, from: Point, end: Point) {
    mouse(to, EVENT_LEFT_DOWN, from, BUTTON_LEFT, None);
    let steps = 20;
    for step in 1..=steps {
        let t = f64::from(step) / f64::from(steps);
        let point = Point::new(from.x + (end.x - from.x) * t, from.y + (end.y - from.y) * t);
        mouse(to, EVENT_LEFT_DRAGGED, point, BUTTON_LEFT, None);
        sleep_ms(15);
    }
    mouse(to, EVENT_LEFT_UP, end, BUTTON_LEFT, None);
}

fn key(to: To, code: u16, flags: u64) {
    for down in [true, false] {
        let source = source(to);
        let event = unsafe { CGEventCreateKeyboardEvent(source, code, down) };
        if !event.is_null() {
            unsafe { CGEventSetFlags(event, flags) };
        }
        post(event, to);
        release(source);
    }
    sleep_ms(20);
}

/// Types Unicode, so it works with any keyboard layout. Newlines and tabs are sent as the Return
/// and Tab keys, which apps treat differently from the characters.
fn type_with(to: To, text: &str) {
    for character in text.chars() {
        match character {
            '\n' => key(to, 36, 0),
            '\t' => key(to, 48, 0),
            '\r' => continue,
            _ => {
                let mut units = [0u16; 2];
                let units = character.encode_utf16(&mut units);
                for down in [true, false] {
                    let source = source(to);
                    let event = unsafe { CGEventCreateKeyboardEvent(source, 0, down) };
                    if !event.is_null() {
                        unsafe {
                            CGEventSetFlags(event, 0);
                            CGEventKeyboardSetUnicodeString(event, units.len(), units.as_ptr());
                        }
                    }
                    post(event, to);
                    release(source);
                }
            }
        }
        sleep_ms(8);
    }
}

fn press_with(to: To, combo: &Combo) -> Result<()> {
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
    key(to, code, flags);
    Ok(())
}

/// The character a menu shows for a key: the key itself, or AppKit's function-key characters.
fn menu_character(name: &str) -> Option<String> {
    let special = match name {
        "return" => '\r',
        "tab" => '\t',
        "space" => ' ',
        "delete" => '\u{8}',
        "escape" => '\u{1b}',
        "forwarddelete" => '\u{7f}',
        "up" => '\u{f700}',
        "down" => '\u{f701}',
        "left" => '\u{f702}',
        "right" => '\u{f703}',
        "home" => '\u{f729}',
        "end" => '\u{f72b}',
        "pageup" => '\u{f72c}',
        "pagedown" => '\u{f72d}',
        _ => {
            if let Some(number) = name.strip_prefix('f').and_then(|rest| rest.parse::<u32>().ok()).filter(|n| *n >= 1) {
                return char::from_u32(0xf704 + number - 1).map(String::from);
            }
            return (name.chars().count() == 1).then(|| name.to_string());
        }
    };
    Some(special.to_string())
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
