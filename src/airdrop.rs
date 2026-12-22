//! Send files by AirDrop through the system sharing service. Main thread only.

use std::path::PathBuf;

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplication, NSSharingService, NSSharingServiceNameSendViaAirDrop};
use objc2_foundation::{NSArray, NSString, NSURL};

use crate::notify;

/// Send every file at once. Shows a notification when AirDrop cannot take them.
pub fn send(files: &[PathBuf]) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    // An Accessory app is never frontmost, so without this the AirDrop window opens behind other apps.
    // Not `activate()`: that one needs macOS 14 and the app supports 13.
    #[allow(deprecated)]
    NSApplication::sharedApplication(mtm).activateIgnoringOtherApps(true);
    // Opening each file makes macOS ask for access to a protected folder (Desktop, Documents, Downloads).
    // The sharing service only checks access and never asks, so without this it just says no.
    for file in files {
        // Reading it all also downloads an iCloud placeholder.
        if let Err(e) = crate::local::ensure_local(file) {
            eprintln!("AirDrop: {e}");
            notify::show(
                "Cyclone: cannot read the file",
                "Allow Cyclone in System Settings > Privacy & Security > Files and Folders, then try again.",
            );
            return;
        }
    }
    let urls: Vec<_> = files
        .iter()
        .map(|f| NSURL::fileURLWithPath(&NSString::from_str(&f.to_string_lossy())))
        .collect();
    // Untyped array, as performWithItems takes: the URLs are the items.
    let items: Retained<NSArray> = unsafe { Retained::cast_unchecked(NSArray::from_retained_slice(&urls)) };
    let service = unsafe { NSSharingService::sharingServiceNamed(NSSharingServiceNameSendViaAirDrop) };
    match service {
        Some(service) if unsafe { service.canPerformWithItems(Some(&items)) } => unsafe { service.performWithItems(&items) },
        _ => {
            eprintln!("AirDrop is not available for these files");
            notify::show("Cyclone: AirDrop unavailable", "AirDrop cannot send these files right now.");
        }
    }
}
