//! Holding the user's keystrokes while observee has an app in front for a moment, then giving
//! them to the user's app, so nothing they type lands in the wrong place or gets lost.

use std::ffi::c_void;
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use super::sys::*;

/// Copies of the held events, as addresses so they can cross threads.
type Held = Arc<Mutex<Vec<usize>>>;

/// The longest the keyboard is ever held, even if observee gets stuck in between.
const LIMIT: Duration = Duration::from_secs(3);

/// Holds keys until it's dropped, then delivers them.
pub struct KeyHold {
    run_loop: usize,
    thread: Option<JoinHandle<()>>,
    held: Held,
}

impl KeyHold {
    /// Starts holding keys typed on the real keyboard. None if macOS won't allow it (the tap
    /// needs Accessibility), in which case keys typed in that moment go to the app in front.
    pub fn start() -> Option<KeyHold> {
        let held: Held = Arc::new(Mutex::new(Vec::new()));
        let (ready, started) = mpsc::channel();
        let for_tap = held.clone();
        let thread = std::thread::spawn(move || {
            let info = Box::into_raw(Box::new(for_tap)) as *mut c_void;
            let mask = (1u64 << EVENT_KEY_DOWN) | (1u64 << EVENT_KEY_UP) | (1u64 << EVENT_FLAGS_CHANGED);
            let port =
                unsafe { CGEventTapCreate(TAP_SESSION, TAP_HEAD_INSERT, TAP_OPTION_DEFAULT, mask, hold_key, info) };
            if port.is_null() {
                let _ = ready.send(None);
                drop(unsafe { Box::from_raw(info as *mut Held) });
                return;
            }
            let source = unsafe { CFMachPortCreateRunLoopSource(std::ptr::null(), port, 0) };
            let run_loop = unsafe { CFRunLoopGetCurrent() };
            unsafe {
                CFRunLoopAddSource(run_loop, source, kCFRunLoopCommonModes);
                CGEventTapEnable(port, true);
            }
            let _ = ready.send(Some(run_loop as usize));
            unsafe {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, LIMIT.as_secs_f64(), false);
                CGEventTapEnable(port, false);
                CFMachPortInvalidate(port);
                CFRelease(source as *const c_void);
                CFRelease(port as *const c_void);
                drop(Box::from_raw(info as *mut Held));
            }
        });
        match started.recv_timeout(Duration::from_secs(1)) {
            Ok(Some(run_loop)) => Some(KeyHold { run_loop, thread: Some(thread), held }),
            _ => None,
        }
    }
}

impl Drop for KeyHold {
    /// Stops holding and types the held keys, in order, into whatever app is in front now.
    fn drop(&mut self) {
        let Some(thread) = self.thread.take() else { return };
        // The run loop may not have started yet when it's first asked to stop.
        while !thread.is_finished() {
            unsafe { CFRunLoopStop(self.run_loop as CFRunLoopRef) };
            std::thread::sleep(Duration::from_millis(5));
        }
        let _ = thread.join();
        let held = std::mem::take(&mut *self.held.lock().unwrap_or_else(|poisoned| poisoned.into_inner()));
        for event in held {
            let event = event as CGEventRef;
            unsafe {
                CGEventPost(EVENT_TAP_HID, event);
                CFRelease(event as *const c_void);
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// Keeps a copy of each key from the real keyboard and stops it there. Anything else, including
/// observee's own events, passes through.
unsafe extern "C" fn hold_key(
    _proxy: *mut c_void,
    event_type: u32,
    event: CGEventRef,
    info: *mut c_void,
) -> CGEventRef {
    let real = matches!(event_type, EVENT_KEY_DOWN | EVENT_KEY_UP | EVENT_FLAGS_CHANGED)
        && unsafe { CGEventGetIntegerValueField(event, FIELD_SOURCE_STATE) } == i64::from(EVENT_SOURCE_HID_SYSTEM);
    if !real || info.is_null() {
        return event;
    }
    let held = unsafe { &*(info as *const Held) };
    let copy = unsafe { CGEventCreateCopy(event) };
    if copy.is_null() {
        return event;
    }
    held.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push(copy as usize);
    std::ptr::null_mut()
}
