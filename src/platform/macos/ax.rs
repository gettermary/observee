//! The Accessibility API: reading interface elements, pressing and focusing them.

use std::ptr;

use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{CFType, CFTypeRef, TCFType};
use core_foundation::boolean::CFBoolean;
use core_foundation::dictionary::CFDictionary;
use core_foundation::number::CFNumber;
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::{declare_TCFType, impl_TCFType};

use super::sys::*;
use crate::geometry::{Point, Rect};
use crate::text;
use crate::ui::UiNode;
use crate::util::number;

declare_TCFType!(AXUIElement, AXUIElementRef);
impl_TCFType!(AXUIElement, AXUIElementRef, AXUIElementGetTypeID);

/// Read for every element, in one round trip to its app.
const ATTRIBUTES: [&str; 12] = [
    "AXRole",
    "AXSubrole",
    "AXTitle",
    "AXDescription",
    "AXValue",
    "AXPlaceholderValue",
    "AXPosition",
    "AXSize",
    "AXChildren",
    "AXFocused",
    "AXEnabled",
    "AXSelected",
];

/// Roles whose subrole would hide that they're containers, so the role names them instead.
const CONTAINER_ROLES: &[&str] = &[
    "AXGroup",
    "AXScrollArea",
    "AXSplitGroup",
    "AXLayoutArea",
    "AXLayoutItem",
    "AXUnknown",
    "AXRow",
    "AXCell",
    "AXColumn",
    "AXList",
    "AXOutline",
    "AXTable",
    "AXBrowser",
    "AXGrid",
    "AXTabGroup",
    "AXToolbar",
    "AXImage",
    "AXMatte",
];
/// Roles whose AXPress is a real click. Others (text, groups) may claim AXPress but ignore it.
const PRESSABLE_ROLES: &[&str] = &[
    "AXButton",
    "AXLink",
    "AXMenuItem",
    "AXMenuBarItem",
    "AXCheckBox",
    "AXRadioButton",
    "AXPopUpButton",
    "AXMenuButton",
    "AXDisclosureTriangle",
    "AXTab",
    "AXSwitch",
    "AXToggle",
    "AXComboBox",
    "AXDockItem",
];
const TOGGLE_ROLES: &[&str] = &["AXCheckBox", "AXRadioButton", "AXSwitch", "AXToggle"];

thread_local! {
    static NAMES: CFArray<CFString> = CFArray::from_CFTypes(&ATTRIBUTES.map(CFString::from_static_string));
}

pub fn application(pid: i32) -> AXUIElement {
    let element = unsafe { AXUIElement::wrap_under_create_rule(AXUIElementCreateApplication(pid)) };
    // A frozen app would otherwise hang every call for the default six seconds.
    unsafe { AXUIElementSetMessagingTimeout(element.as_concrete_TypeRef(), 2.0) };
    element
}

pub fn system_wide() -> AXUIElement {
    let element = unsafe { AXUIElement::wrap_under_create_rule(AXUIElementCreateSystemWide()) };
    unsafe { AXUIElementSetMessagingTimeout(element.as_concrete_TypeRef(), 1.0) };
    element
}

pub fn is_trusted(prompt: bool) -> bool {
    if !prompt {
        return unsafe { AXIsProcessTrusted() } != 0;
    }
    let key = CFString::from_static_string("AXTrustedCheckOptionPrompt");
    let options = CFDictionary::from_CFType_pairs(&[(key.as_CFType(), CFBoolean::true_value().as_CFType())]);
    unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 }
}

pub fn copy(element: &AXUIElement, attribute: &str) -> Option<CFType> {
    let name = CFString::new(attribute);
    let mut value: CFTypeRef = ptr::null();
    let error =
        unsafe { AXUIElementCopyAttributeValue(element.as_concrete_TypeRef(), name.as_concrete_TypeRef(), &mut value) };
    (error == AX_SUCCESS && !value.is_null()).then(|| unsafe { CFType::wrap_under_create_rule(value) })
}

pub fn element(element: &AXUIElement, attribute: &str) -> Option<AXUIElement> {
    copy(element, attribute).and_then(|value| as_element(&value))
}

pub fn elements(element: &AXUIElement, attribute: &str) -> Vec<AXUIElement> {
    copy(element, attribute).map(|value| as_elements(&value)).unwrap_or_default()
}

pub fn boolean(element: &AXUIElement, attribute: &str) -> Option<bool> {
    copy(element, attribute).and_then(|value| as_bool(&value))
}

pub fn set_bool(element: &AXUIElement, attribute: &str, value: bool) -> bool {
    let name = CFString::new(attribute);
    let value = if value { CFBoolean::true_value() } else { CFBoolean::false_value() };
    unsafe {
        AXUIElementSetAttributeValue(element.as_concrete_TypeRef(), name.as_concrete_TypeRef(), value.as_CFTypeRef())
            == AX_SUCCESS
    }
}

pub fn set_string(element: &AXUIElement, attribute: &str, value: &str) -> bool {
    let name = CFString::new(attribute);
    let value = CFString::new(value);
    unsafe {
        AXUIElementSetAttributeValue(element.as_concrete_TypeRef(), name.as_concrete_TypeRef(), value.as_CFTypeRef())
            == AX_SUCCESS
    }
}

/// The selected text range, in UTF-16 units.
pub fn selection(element: &AXUIElement) -> Option<(usize, usize)> {
    let mut range = CFRange::default();
    let value = copy(element, "AXSelectedTextRange")?;
    ax_value(&value, AX_VALUE_CFRANGE, &mut range as *mut CFRange as *mut _)
        .then(|| (range.location.max(0) as usize, range.length.max(0) as usize))
}

pub fn select(element: &AXUIElement, start: usize, length: usize) -> bool {
    let range = CFRange { location: start as isize, length: length as isize };
    let value = unsafe { AXValueCreate(AX_VALUE_CFRANGE, &range as *const CFRange as *const _) };
    if value.is_null() {
        return false;
    }
    let value = unsafe { CFType::wrap_under_create_rule(value as CFTypeRef) };
    let name = CFString::from_static_string("AXSelectedTextRange");
    unsafe {
        AXUIElementSetAttributeValue(element.as_concrete_TypeRef(), name.as_concrete_TypeRef(), value.as_CFTypeRef())
            == AX_SUCCESS
    }
}

pub fn string(element: &AXUIElement, attribute: &str) -> Option<String> {
    copy(element, attribute).as_ref().and_then(as_string)
}

pub fn is_secure(element: &AXUIElement) -> bool {
    string(element, "AXRole").as_deref() == Some("AXSecureTextField")
        || string(element, "AXSubrole").as_deref() == Some("AXSecureTextField")
}

/// Performs an action the element offers. False when it doesn't offer it or the app refused.
pub fn perform_if_offered(element: &AXUIElement, action: &str) -> bool {
    if !actions(element).iter().any(|offered| offered == action) {
        return false;
    }
    let result = perform(element, action);
    result == AX_SUCCESS || result == AX_CANNOT_COMPLETE
}

/// The app's own element at a point. Unlike the system-wide lookup, another app's window on top
/// doesn't get in the way.
pub fn element_at_in_app(pid: i32, point: Point) -> Option<AXUIElement> {
    let app = application(pid);
    let mut found: AXUIElementRef = ptr::null();
    let error = unsafe {
        AXUIElementCopyElementAtPosition(app.as_concrete_TypeRef(), point.x as f32, point.y as f32, &mut found)
    };
    (error == AX_SUCCESS && !found.is_null()).then(|| unsafe { AXUIElement::wrap_under_create_rule(found) })
}

/// What a menu shortcut is: the key as its menu would show it, and which modifiers it needs.
pub struct Shortcut {
    /// Lowercase character, e.g. "a", or a function-key character for arrows and F-keys.
    pub character: Option<String>,
    pub key_code: Option<u16>,
    pub command: bool,
    pub shift: bool,
    pub option: bool,
    pub control: bool,
}

/// The app's enabled menu item for a shortcut, pressed, and its path like "Edit → Select All".
/// The Apple menu is skipped: its shortcuts (log out, lock the screen, force quit) are the
/// system's, not the app's.
pub fn press_menu_shortcut(pid: i32, shortcut: &Shortcut) -> Option<String> {
    let bar = element(&application(pid), "AXMenuBar")?;
    let menus = elements(&bar, "AXChildren");
    let mut visited = 0;
    for menu in menus.iter().skip(1) {
        let title = string(menu, "AXTitle").unwrap_or_default();
        if let Some((item, path)) = find_menu_item(menu, shortcut, &mut visited, 0) {
            let path = std::iter::once(title).chain(path).filter(|part| !part.is_empty()).collect::<Vec<_>>();
            return perform_if_offered(&item, "AXPress").then(|| path.join(" → "));
        }
    }
    None
}

fn find_menu_item(
    element: &AXUIElement,
    shortcut: &Shortcut,
    visited: &mut usize,
    depth: usize,
) -> Option<(AXUIElement, Vec<String>)> {
    // Some apps have menus of thousands of items (history, bookmarks); shortcuts sit near the top.
    if depth > 4 || *visited > 4000 {
        return None;
    }
    for child in elements(element, "AXChildren") {
        *visited += 1;
        let role = string(&child, "AXRole");
        if role.as_deref() == Some("AXMenuItem") && matches_shortcut(&child, shortcut) {
            if boolean(&child, "AXEnabled") == Some(true) {
                return Some((child.clone(), vec![string(&child, "AXTitle").unwrap_or_default()]));
            }
            continue;
        }
        if let Some((item, mut path)) = find_menu_item(&child, shortcut, visited, depth + 1) {
            if role.as_deref() == Some("AXMenuItem") {
                path.insert(0, string(&child, "AXTitle").unwrap_or_default());
            }
            return Some((item, path));
        }
    }
    None
}

fn matches_shortcut(item: &AXUIElement, shortcut: &Shortcut) -> bool {
    let raw = string(item, "AXMenuItemCmdChar").unwrap_or_default();
    let key_code = copy(item, "AXMenuItemCmdVirtualKey").as_ref().and_then(as_number).map(|code| code as u16);
    let key_matches = if !raw.is_empty() {
        shortcut.character.as_deref() == Some(raw.to_lowercase().as_str())
    } else {
        key_code.is_some() && shortcut.key_code == key_code
    };
    if !key_matches {
        return false;
    }
    // kAXMenuItemModifier*: shift 1, option 2, control 4, and 8 for "no ⌘".
    let Some(modifiers) = copy(item, "AXMenuItemCmdModifiers").as_ref().and_then(as_number).map(|value| value as u32)
    else {
        return false;
    };
    // An uppercase key, like "T" in ⇧⌘T, means Shift.
    let shift = modifiers & 1 != 0 || raw.chars().any(char::is_uppercase);
    (modifiers & 8 == 0) == shortcut.command
        && shift == shortcut.shift
        && (modifiers & 2 != 0) == shortcut.option
        && (modifiers & 4 != 0) == shortcut.control
}

pub fn pid(element: &AXUIElement) -> Option<i32> {
    let mut pid = 0;
    (unsafe { AXUIElementGetPid(element.as_concrete_TypeRef(), &mut pid) } == AX_SUCCESS).then_some(pid)
}

pub fn actions(element: &AXUIElement) -> Vec<String> {
    let mut names: CFArrayRef = ptr::null();
    if unsafe { AXUIElementCopyActionNames(element.as_concrete_TypeRef(), &mut names) } != AX_SUCCESS || names.is_null()
    {
        return Vec::new();
    }
    let names: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(names) };
    names.iter().filter_map(|name| as_string(&name)).collect()
}

pub fn perform(element: &AXUIElement, action: &str) -> i32 {
    let name = CFString::new(action);
    unsafe { AXUIElementPerformAction(element.as_concrete_TypeRef(), name.as_concrete_TypeRef()) }
}

pub fn element_at(point: Point) -> Option<AXUIElement> {
    let system = system_wide();
    let mut found: AXUIElementRef = ptr::null();
    let error = unsafe {
        AXUIElementCopyElementAtPosition(system.as_concrete_TypeRef(), point.x as f32, point.y as f32, &mut found)
    };
    (error == AX_SUCCESS && !found.is_null()).then(|| unsafe { AXUIElement::wrap_under_create_rule(found) })
}

/// Everything about an element in one round trip. None if it no longer exists.
pub fn node(element: &AXUIElement) -> Option<UiNode<AXUIElement>> {
    let mut raw: CFArrayRef = ptr::null();
    let error = NAMES.with(|names| unsafe {
        AXUIElementCopyMultipleAttributeValues(element.as_concrete_TypeRef(), names.as_concrete_TypeRef(), 0, &mut raw)
    });
    if error != AX_SUCCESS || raw.is_null() {
        return None;
    }
    let values: CFArray<CFType> = unsafe { CFArray::wrap_under_create_rule(raw) };
    if values.len() as usize != ATTRIBUTES.len() {
        return None;
    }
    let get = |name: &str| -> Option<CFType> {
        let index = ATTRIBUTES.iter().position(|attribute| *attribute == name)?;
        let value = values.get(index as isize)?;
        let value: CFType = (*value).clone();
        (!is_missing(&value)).then_some(value)
    };
    let clean = |value: Option<CFType>| value.as_ref().and_then(as_string).and_then(|text| text::clean(&text, 300));

    let role = get("AXRole").as_ref().and_then(as_string)?;
    let subrole = get("AXSubrole").as_ref().and_then(as_string);
    let is_toggle = TOGGLE_ROLES.contains(&role.as_str())
        || subrole.as_deref().is_some_and(|subrole| TOGGLE_ROLES.contains(&subrole));
    let secure = role == "AXSecureTextField" || subrole.as_deref() == Some("AXSecureTextField");
    let raw_value = get("AXValue");
    let frame = match (get("AXPosition").as_ref().and_then(as_point), get("AXSize").as_ref().and_then(as_size)) {
        (Some(origin), Some(size)) => Some(Rect::new(origin.x, origin.y, size.width, size.height)),
        _ => None,
    };
    Some(UiNode {
        kind: kind(&role, subrole.as_deref()),
        title: clean(get("AXTitle")),
        detail: clean(get("AXDescription")),
        value: if secure || is_toggle { None } else { clean(raw_value.clone()) },
        placeholder: clean(get("AXPlaceholderValue")),
        is_on: if is_toggle { raw_value.as_ref().and_then(as_number).map(|value| value == 1.0) } else { None },
        frame,
        children: get("AXChildren").as_ref().map(as_elements).unwrap_or_default(),
        focused: get("AXFocused").as_ref().and_then(as_bool).unwrap_or(false),
        enabled: get("AXEnabled").as_ref().and_then(as_bool).unwrap_or(true),
        selected: get("AXSelected").as_ref().and_then(as_bool).unwrap_or(false),
        secure,
        pressable: PRESSABLE_ROLES.contains(&role.as_str()),
    })
}

/// AXStaticText → Text, AXButton + AXCloseButton → CloseButton, AXGroup + any subrole → Group.
fn kind(role: &str, subrole: Option<&str>) -> String {
    if role == "AXStaticText" {
        return "Text".into();
    }
    let name = match subrole {
        Some(subrole) if subrole != "AXUnknown" && !CONTAINER_ROLES.contains(&role) => subrole,
        _ => role,
    };
    name.strip_prefix("AX").unwrap_or(name).to_string()
}

/// Missing attributes come back as an error value, or null, in their slot.
fn is_missing(value: &CFType) -> bool {
    let type_id = value.type_of();
    if type_id == unsafe { CFNullGetTypeID() } {
        return true;
    }
    type_id == unsafe { AXValueGetTypeID() }
        && unsafe { AXValueGetType(value.as_CFTypeRef() as AXValueRef) } == AX_VALUE_ERROR
}

pub fn as_element(value: &CFType) -> Option<AXUIElement> {
    (value.type_of() == AXUIElement::type_id())
        .then(|| unsafe { AXUIElement::wrap_under_get_rule(value.as_CFTypeRef() as AXUIElementRef) })
}

pub fn as_elements(value: &CFType) -> Vec<AXUIElement> {
    if value.type_of() != CFArray::<CFType>::type_id() {
        return Vec::new();
    }
    let array: CFArray<CFType> = unsafe { CFArray::wrap_under_get_rule(value.as_CFTypeRef() as CFArrayRef) };
    array.iter().filter_map(|item| as_element(&item)).collect()
}

pub fn as_string(value: &CFType) -> Option<String> {
    let type_id = value.type_of();
    if type_id == CFString::type_id() {
        return Some(unsafe { CFString::wrap_under_get_rule(value.as_CFTypeRef() as CFStringRef) }.to_string());
    }
    if type_id == unsafe { CFAttributedStringGetTypeID() } {
        let string = unsafe { CFAttributedStringGetString(value.as_CFTypeRef()) };
        return (!string.is_null()).then(|| unsafe { CFString::wrap_under_get_rule(string) }.to_string());
    }
    as_number(value).map(number)
}

pub fn as_number(value: &CFType) -> Option<f64> {
    if let Some(number) = value.downcast::<CFNumber>() {
        return number.to_f64();
    }
    value.downcast::<CFBoolean>().map(|boolean| if bool::from(boolean) { 1.0 } else { 0.0 })
}

fn as_bool(value: &CFType) -> Option<bool> {
    as_number(value).map(|number| number != 0.0)
}

fn as_point(value: &CFType) -> Option<Point> {
    let mut point = CGPoint::default();
    ax_value(value, AX_VALUE_CGPOINT, &mut point as *mut CGPoint as *mut _).then(|| Point::new(point.x, point.y))
}

fn as_size(value: &CFType) -> Option<CGSize> {
    let mut size = CGSize::default();
    ax_value(value, AX_VALUE_CGSIZE, &mut size as *mut CGSize as *mut _).then_some(size)
}

fn ax_value(value: &CFType, value_type: u32, out: *mut std::ffi::c_void) -> bool {
    if value.type_of() != unsafe { AXValueGetTypeID() } {
        return false;
    }
    let reference = value.as_CFTypeRef() as AXValueRef;
    unsafe { AXValueGetType(reference) == value_type && AXValueGetValue(reference, value_type, out) != 0 }
}

#[cfg(test)]
mod tests {
    use super::kind;

    #[test]
    fn names_kinds_like_people_do() {
        assert_eq!(kind("AXStaticText", None), "Text");
        assert_eq!(kind("AXButton", Some("AXCloseButton")), "CloseButton");
        assert_eq!(kind("AXTextField", Some("AXSearchField")), "SearchField");
        assert_eq!(kind("AXGroup", Some("AXLandmarkMain")), "Group");
        assert_eq!(kind("AXButton", Some("AXUnknown")), "Button");
    }
}
