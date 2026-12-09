//! Manual check: shows the Wheel for a PNG at screen point (600, 500), hovers slice 1, quits after 4 s.
#[path = "../src/formats.rs"]
mod formats;
#[path = "../src/cutout.rs"]
mod cutout;
#[path = "../src/tools.rs"]
mod tools;
#[path = "../src/wheel.rs"]
mod wheel;

use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::{NSDate, NSRunLoop};

fn main() {
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let w = wheel::Wheel::new(mtm);
    w.show((600.0, 500.0), &formats::Kind::Png.targets(tools::Tools::default()), "photo.png");
    println!("hover: {:?}", w.hover((700.0, 500.0))); // right of centre
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(4.0));
    w.hide();
}
