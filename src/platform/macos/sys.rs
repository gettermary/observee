//! The C functions observee calls in ApplicationServices, CoreGraphics and CoreFoundation.
#![allow(non_snake_case, dead_code)]

use std::ffi::c_void;

use core_foundation::array::CFArrayRef;
use core_foundation::base::{CFTypeID, CFTypeRef};
use core_foundation::dictionary::CFDictionaryRef;
use core_foundation::string::CFStringRef;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CGSize {
    pub width: f64,
    pub height: f64,
}

/// A range of UTF-16 units, as Accessibility reports text selections.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CFRange {
    pub location: isize,
    pub length: isize,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

pub type CGEventRef = *mut c_void;
pub type CGEventSourceRef = *mut c_void;
pub type CFMachPortRef = *mut c_void;
pub type CFRunLoopRef = *mut c_void;
pub type CFRunLoopSourceRef = *mut c_void;
pub type CGEventTapCallBack =
    unsafe extern "C" fn(proxy: *mut c_void, event_type: u32, event: CGEventRef, user_info: *mut c_void) -> CGEventRef;

#[repr(C)]
pub struct __AXUIElement(c_void);
pub type AXUIElementRef = *const __AXUIElement;

#[repr(C)]
pub struct __AXValue(c_void);
pub type AXValueRef = *const __AXValue;

pub const AX_SUCCESS: i32 = 0;
/// The app didn't answer in time; for a press that opened a modal dialog, it still worked.
pub const AX_CANNOT_COMPLETE: i32 = -25204;
pub const AX_VALUE_CGPOINT: u32 = 1;
pub const AX_VALUE_CGSIZE: u32 = 2;
pub const AX_VALUE_CFRANGE: u32 = 4;
pub const AX_VALUE_ERROR: u32 = 5;

/// Carbon's process handle, still how the system names the front app.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessSerialNumber {
    pub high: u32,
    pub low: u32,
}

/// An event source of our own, so the user's held modifier keys never mix into events sent to
/// one app.
pub const EVENT_SOURCE_PRIVATE: i32 = -1;
pub const EVENT_SOURCE_HID_SYSTEM: i32 = 1;
/// The window a mouse event belongs to. AppKit reads this one; without it, an event sent to an
/// app's process reaches no window.
pub const FIELD_WINDOW: u32 = 51;
/// Which event source state an event came from: 1 for the real keyboard and mouse.
pub const FIELD_SOURCE_STATE: u32 = 45;
pub const EVENT_KEY_DOWN: u32 = 10;
pub const EVENT_KEY_UP: u32 = 11;
pub const EVENT_FLAGS_CHANGED: u32 = 12;
pub const TAP_SESSION: u32 = 1;
pub const TAP_HEAD_INSERT: u32 = 0;
pub const TAP_OPTION_DEFAULT: u32 = 0;
pub const FIELD_WINDOW_UNDER_POINTER: u32 = 91;
pub const FIELD_WINDOW_UNDER_POINTER_THAT_CAN_HANDLE: u32 = 92;
pub const EVENT_TAP_HID: u32 = 0;
pub const EVENT_LEFT_DOWN: u32 = 1;
pub const EVENT_LEFT_UP: u32 = 2;
pub const EVENT_RIGHT_DOWN: u32 = 3;
pub const EVENT_RIGHT_UP: u32 = 4;
pub const EVENT_MOUSE_MOVED: u32 = 5;
pub const EVENT_LEFT_DRAGGED: u32 = 6;
pub const EVENT_OTHER_DOWN: u32 = 25;
pub const EVENT_OTHER_UP: u32 = 26;
pub const BUTTON_LEFT: u32 = 0;
pub const BUTTON_RIGHT: u32 = 1;
pub const BUTTON_CENTER: u32 = 2;
pub const FIELD_CLICK_STATE: u32 = 1;
pub const SCROLL_UNIT_PIXEL: u32 = 0;
pub const FLAG_SHIFT: u64 = 0x0002_0000;
pub const FLAG_CONTROL: u64 = 0x0004_0000;
pub const FLAG_OPTION: u64 = 0x0008_0000;
pub const FLAG_COMMAND: u64 = 0x0010_0000;
pub const FLAG_FUNCTION: u64 = 0x0080_0000;

pub const WINDOW_LIST_ALL: u32 = 0;
pub const WINDOW_LIST_ON_SCREEN_ONLY: u32 = 1 << 0;
pub const WINDOW_LIST_EXCLUDE_DESKTOP: u32 = 1 << 4;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    pub fn AXUIElementGetTypeID() -> CFTypeID;
    pub fn AXValueGetTypeID() -> CFTypeID;
    pub fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    pub fn AXUIElementCreateSystemWide() -> AXUIElementRef;
    pub fn AXUIElementCopyAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: *mut CFTypeRef)
    -> i32;
    pub fn AXUIElementCopyMultipleAttributeValues(
        element: AXUIElementRef,
        attributes: CFArrayRef,
        options: u32,
        values: *mut CFArrayRef,
    ) -> i32;
    pub fn AXUIElementSetAttributeValue(element: AXUIElementRef, attribute: CFStringRef, value: CFTypeRef) -> i32;
    pub fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> i32;
    pub fn AXUIElementCopyActionNames(element: AXUIElementRef, names: *mut CFArrayRef) -> i32;
    pub fn AXUIElementGetPid(element: AXUIElementRef, pid: *mut i32) -> i32;
    pub fn AXUIElementCopyElementAtPosition(
        application: AXUIElementRef,
        x: f32,
        y: f32,
        element: *mut AXUIElementRef,
    ) -> i32;
    pub fn AXUIElementSetMessagingTimeout(element: AXUIElementRef, seconds: f32) -> i32;
    pub fn AXValueGetType(value: AXValueRef) -> u32;
    pub fn AXValueGetValue(value: AXValueRef, value_type: u32, pointer: *mut c_void) -> u8;
    pub fn AXValueCreate(value_type: u32, pointer: *const c_void) -> AXValueRef;
    pub fn AXIsProcessTrusted() -> u8;
    pub fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
    pub fn GetFrontProcess(process: *mut ProcessSerialNumber) -> i32;
    pub fn GetProcessPID(process: *const ProcessSerialNumber, pid: *mut i32) -> i32;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub fn CGPreflightScreenCaptureAccess() -> bool;
    pub fn CGRequestScreenCaptureAccess() -> bool;
    pub fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
    pub fn CGMainDisplayID() -> u32;
    pub fn CGDisplayBounds(display: u32) -> CGRect;
    pub fn CGDisplayMirrorsDisplay(display: u32) -> u32;
    pub fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> CFArrayRef;
    pub fn CGRectMakeWithDictionaryRepresentation(dictionary: CFDictionaryRef, rect: *mut CGRect) -> bool;
    pub fn CGEventSourceCreate(state: i32) -> CGEventSourceRef;
    pub fn CGEventCreate(source: CGEventSourceRef) -> CGEventRef;
    pub fn CGEventCreateMouseEvent(
        source: CGEventSourceRef,
        event_type: u32,
        position: CGPoint,
        button: u32,
    ) -> CGEventRef;
    pub fn CGEventCreateKeyboardEvent(source: CGEventSourceRef, key: u16, down: bool) -> CGEventRef;
    pub fn CGEventCreateScrollWheelEvent2(
        source: CGEventSourceRef,
        units: u32,
        wheel_count: u32,
        wheel1: i32,
        wheel2: i32,
        wheel3: i32,
    ) -> CGEventRef;
    pub fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
    pub fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
    pub fn CGEventSetFlags(event: CGEventRef, flags: u64);
    pub fn CGEventKeyboardSetUnicodeString(event: CGEventRef, length: usize, string: *const u16);
    pub fn CGEventPost(tap: u32, event: CGEventRef);
    /// Sends an event to one process only: the pointer doesn't move and the app stays where it is.
    pub fn CGEventPostToPid(pid: i32, event: CGEventRef);
    /// Where a mouse event lands inside its window (top-left origin). Not in the public headers,
    /// but exported, and needed for events sent to one process.
    pub fn CGEventSetWindowLocation(event: CGEventRef, location: CGPoint);
    pub fn CGEventSetLocation(event: CGEventRef, location: CGPoint);
    pub fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    pub fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    pub fn CGEventSourceButtonState(state: i32, button: u32) -> bool;
    pub fn CGEventCreateCopy(event: CGEventRef) -> CGEventRef;
    pub fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: CGEventTapCallBack,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    pub fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub fn CFNullGetTypeID() -> CFTypeID;
    pub fn CFAttributedStringGetTypeID() -> CFTypeID;
    pub fn CFAttributedStringGetString(string: CFTypeRef) -> CFStringRef;
    pub fn CFDictionaryGetValue(dictionary: CFDictionaryRef, key: *const c_void) -> *const c_void;
    pub fn CFRelease(object: CFTypeRef);
    pub fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    pub fn CFMachPortInvalidate(port: CFMachPortRef);
    pub fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    pub fn CFRunLoopAddSource(run_loop: CFRunLoopRef, source: CFRunLoopSourceRef, mode: CFStringRef);
    pub fn CFRunLoopRunInMode(mode: CFStringRef, seconds: f64, return_after_source_handled: bool) -> i32;
    pub fn CFRunLoopStop(run_loop: CFRunLoopRef);
    pub static kCFRunLoopCommonModes: CFStringRef;
    pub static kCFRunLoopDefaultMode: CFStringRef;
}
