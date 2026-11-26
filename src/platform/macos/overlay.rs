//! The sign that shows where observee is working: an outline around the window it's acting in,
//! with a small label on top. Clicks pass through it, it never takes focus, it fades out a few
//! seconds after the last action, and it's hidden while observee takes a screenshot.
//!
//! It runs in its own process (`observee overlay`), because a window needs an event loop and the
//! MCP server's thread is busy reading requests. Commands go to it as JSON lines on its stdin;
//! when stdin closes it finishes fading and exits.

use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSAutoresizingMaskOptions, NSBackingStoreType, NSBox, NSBoxType,
    NSColor, NSEventMask, NSFont, NSStatusWindowLevel, NSTextField, NSTitlePosition, NSWindow,
    NSWindowCollectionBehavior, NSWindowSharingType, NSWindowStyleMask,
};
use objc2_foundation::{NSDate, NSDefaultRunLoopMode, NSPoint, NSRect, NSSize, NSString};
use serde_json::{Value, json};

use super::sys::{CGDisplayBounds, CGMainDisplayID};
use crate::geometry::Rect;

/// How long the sign stays after the last action, and how long it then takes to fade.
const LINGER: Duration = Duration::from_millis(2500);
const FADE: Duration = Duration::from_millis(400);
/// Room above the window for the label, which sits on the outline's top edge.
const LABEL_ROOM: f64 = 11.0;
const PADDING: f64 = 4.0;

// MARK: The side that asks (the MCP server or a CLI call)

struct Helper {
    stdin: ChildStdin,
    replies: Receiver<String>,
    showing_until: Instant,
    last: Option<(Rect, String)>,
}

static HELPER: Mutex<Option<Helper>> = Mutex::new(None);

pub fn show(area: Rect, label: &str) {
    if cfg!(test) {
        return;
    }
    let mut helper = HELPER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if helper.is_none() {
        *helper = spawn();
    }
    let sent = helper.as_mut().is_some_and(|helper| {
        helper.last = Some((area, label.to_string()));
        helper.showing_until = Instant::now() + LINGER + FADE;
        helper.send(&json!({"show": [area.x, area.y, area.width, area.height], "label": label}))
    });
    if !sent {
        *helper = None;
    }
}

/// Hides the sign before a screenshot and returns once it's off the screen. Returns whether it
/// was showing, so `restore` can bring it back.
pub fn hide_for_capture() -> bool {
    let mut guard = HELPER.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let Some(helper) = guard.as_mut() else { return false };
    if Instant::now() >= helper.showing_until {
        return false;
    }
    // A late answer to an earlier hide mustn't count for this one.
    while helper.replies.try_recv().is_ok() {}
    if !helper.send(&json!({"hide": true})) {
        *guard = None;
        return false;
    }
    // A screenshot never waits long on the sign.
    let _ = helper.replies.recv_timeout(Duration::from_millis(500));
    std::thread::sleep(Duration::from_millis(30));
    true
}

pub fn restore() {
    let last = HELPER.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_ref().and_then(|h| h.last.clone());
    if let Some((area, label)) = last {
        show(area, &label);
    }
}

impl Helper {
    fn send(&mut self, message: &Value) -> bool {
        writeln!(self.stdin, "{message}").and_then(|_| self.stdin.flush()).is_ok()
    }
}

fn spawn() -> Option<Helper> {
    let program = std::env::current_exe().ok()?;
    let mut child = Command::new(program)
        .arg("overlay")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let stdin = child.stdin.take()?;
    let stdout = child.stdout.take()?;
    let (sender, replies) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if line.ok().is_none_or(|line| sender.send(line).is_err()) {
                break;
            }
        }
        // Reap it once it exits, so it doesn't linger as a zombie.
        let _ = child.wait();
    });
    Some(Helper { stdin, replies, showing_until: Instant::now(), last: None })
}

// MARK: The side that draws (`observee overlay`)

enum Order {
    Show(Rect, String),
    Hide,
}

pub fn run() -> i32 {
    let Some(mtm) = MainThreadMarker::new() else { return 1 };
    let app = NSApplication::sharedApplication(mtm);
    // No Dock icon and no menu bar, and it never becomes the active app.
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    app.finishLaunching();

    let (sender, orders) = mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
            let order = if let Some(area) = message.get("show").and_then(Value::as_array) {
                let numbers: Vec<f64> = area.iter().filter_map(Value::as_f64).collect();
                let [x, y, width, height] = numbers[..] else { continue };
                let label = message.get("label").and_then(Value::as_str).unwrap_or("observee").to_string();
                Order::Show(Rect::new(x, y, width, height), label)
            } else {
                Order::Hide
            };
            if sender.send(order).is_err() {
                break;
            }
        }
    });

    let mut sign: Option<Sign> = None;
    let mut shown_at: Option<Instant> = None;
    let mut stdout = std::io::stdout();
    loop {
        let until = NSDate::dateWithTimeIntervalSinceNow(0.03);
        let mode = unsafe { NSDefaultRunLoopMode };
        if let Some(event) =
            app.nextEventMatchingMask_untilDate_inMode_dequeue(NSEventMask::Any, Some(&until), mode, true)
        {
            app.sendEvent(&event);
        }
        let mut closed = false;
        loop {
            match orders.try_recv() {
                Ok(Order::Show(area, label)) => {
                    sign.get_or_insert_with(|| Sign::new(mtm)).show(area, &label);
                    shown_at = Some(Instant::now());
                }
                Ok(Order::Hide) => {
                    if let Some(sign) = &sign {
                        sign.hide();
                    }
                    shown_at = None;
                    let _ = writeln!(stdout, "hidden").and_then(|_| stdout.flush());
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    closed = true;
                    break;
                }
            }
        }
        if let (Some(at), Some(sign)) = (shown_at, &sign) {
            let elapsed = at.elapsed();
            if elapsed >= LINGER + FADE {
                sign.hide();
                shown_at = None;
            } else if elapsed > LINGER {
                sign.window.setAlphaValue(1.0 - (elapsed - LINGER).as_secs_f64() / FADE.as_secs_f64());
            }
        }
        if closed && shown_at.is_none() {
            return 0;
        }
    }
}

struct Sign {
    window: Retained<NSWindow>,
    tag: Retained<NSBox>,
    label: Retained<NSTextField>,
}

impl Sign {
    fn new(mtm: MainThreadMarker) -> Sign {
        let color = NSColor::colorWithSRGBRed_green_blue_alpha(0.49, 0.36, 1.0, 1.0);
        let start = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(200.0, 200.0));
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                start,
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setIgnoresMouseEvents(true);
        window.setLevel(NSStatusWindowLevel);
        // Kept out of screen captures, on top of every Space and full-screen app, and out of ⌘`.
        window.setSharingType(NSWindowSharingType::None);
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );

        let content = window.contentView().expect("a borderless window has a content view");
        let outline = NSBox::new(mtm);
        outline.setBoxType(NSBoxType::Custom);
        outline.setTitlePosition(NSTitlePosition::NoTitle);
        outline.setBorderColor(&color);
        outline.setBorderWidth(3.0);
        outline.setCornerRadius(12.0);
        outline.setFillColor(&NSColor::clearColor());
        let bounds = content.bounds();
        outline.setFrame(NSRect::new(bounds.origin, NSSize::new(bounds.size.width, bounds.size.height - LABEL_ROOM)));
        outline.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        content.addSubview(&outline);

        let tag = NSBox::new(mtm);
        tag.setBoxType(NSBoxType::Custom);
        tag.setTitlePosition(NSTitlePosition::NoTitle);
        tag.setBorderWidth(0.0);
        tag.setCornerRadius(10.0);
        tag.setFillColor(&color);
        content.addSubview(&tag);

        let label = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        label.setFont(Some(&NSFont::boldSystemFontOfSize(12.0)));
        label.setTextColor(Some(&NSColor::whiteColor()));
        content.addSubview(&label);
        Sign { window, tag, label }
    }

    /// `area` is in global screen points with the origin at the top-left of the main display;
    /// AppKit's origin is its bottom-left.
    fn show(&self, area: Rect, text: &str) {
        let main_height = unsafe { CGDisplayBounds(CGMainDisplayID()) }.size.height;
        let width = area.width + 2.0 * PADDING;
        let height = area.height + 2.0 * PADDING + LABEL_ROOM;
        let frame = NSRect::new(
            NSPoint::new(area.x - PADDING, main_height - (area.y + area.height) - PADDING),
            NSSize::new(width, height),
        );
        self.window.setFrame_display(frame, true);

        self.label.setStringValue(&NSString::from_str(text));
        self.label.sizeToFit();
        let size = self.label.frame().size;
        let tag_size = NSSize::new(size.width + 18.0, 21.0);
        // Centered on the outline's top edge.
        let tag_origin = NSPoint::new((width - tag_size.width) / 2.0, height - LABEL_ROOM - tag_size.height / 2.0);
        self.tag.setFrame(NSRect::new(tag_origin, tag_size));
        self.label
            .setFrameOrigin(NSPoint::new(tag_origin.x + 9.0, tag_origin.y + (tag_size.height - size.height) / 2.0));
        self.window.setAlphaValue(1.0);
        self.window.orderFrontRegardless();
    }

    fn hide(&self) {
        self.window.orderOut(None);
    }
}
