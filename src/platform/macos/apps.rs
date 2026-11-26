//! Running apps, through AppKit.

use std::path::Path;

use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication, NSWorkspace};
use objc2_foundation::NSString;

use crate::platform::AppRef;

/// The app's name and bundle ID.
pub fn identity(pid: i32) -> (Option<String>, Option<String>) {
    match NSRunningApplication::runningApplicationWithProcessIdentifier(pid) {
        Some(app) => {
            (app.localizedName().map(|name| name.to_string()), app.bundleIdentifier().map(|id| id.to_string()))
        }
        None => (None, None),
    }
}

pub fn bundle_path(pid: i32) -> Option<String> {
    let app = NSRunningApplication::runningApplicationWithProcessIdentifier(pid)?;
    Some(app.bundleURL()?.path()?.to_string())
}

/// Apps with a Dock icon.
pub fn running() -> Vec<AppRef> {
    NSWorkspace::sharedWorkspace()
        .runningApplications()
        .iter()
        .filter(|app| app.activationPolicy() == NSApplicationActivationPolicy::Regular)
        .filter_map(|app| Some(AppRef { pid: app.processIdentifier(), name: app.localizedName()?.to_string() }))
        .collect()
}

/// "Terminal" for com.apple.Terminal.
pub fn name_for_bundle(bundle_id: &str) -> Option<String> {
    let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(bundle_id))?;
    let path = url.path()?.to_string();
    Path::new(&path).file_stem().map(|stem| stem.to_string_lossy().into_owned())
}
