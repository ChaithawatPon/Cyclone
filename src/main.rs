//! Cyclone: hold Shift while dragging a file in Finder, drop it on a wheel slice to convert it.

mod convert;
mod data;
mod formats;
mod monitor;
mod notify;
mod tools;
mod wheel;

use std::rc::Rc;

use formats::Kind;
use monitor::DragEvent;
use tools::Tools;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSMenu, NSMenuItem, NSStatusBar};
use objc2_foundation::ns_string;

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

fn main() {
    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    if !unsafe { AXIsProcessTrusted() } {
        eprintln!("Cyclone needs Accessibility permission to see Shift during a drag. Opening Settings.");
        let _ = std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .status();
    }

    // Menu-bar icon with a Quit item. The item must be kept alive for the whole run.
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0);
    if let Some(button) = item.button(mtm) {
        button.setTitle(ns_string!("🌀"));
    }
    let menu = NSMenu::new(mtm);
    let tools = Tools::detect();
    // Disabled lines (no action) telling Pon which optional tools to install.
    for (name, brew) in tools.missing() {
        let title = objc2_foundation::NSString::from_str(&format!("Missing {name}: {brew}"));
        let line = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(mtm.alloc::<NSMenuItem>(), &title, None, ns_string!(""))
        };
        menu.addItem(&line);
    }
    if !tools.missing().is_empty() {
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    let quit = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc::<NSMenuItem>(),
            ns_string!("Quit Cyclone"),
            Some(sel!(terminate:)),
            ns_string!("q"),
        )
    };
    menu.addItem(&quit);
    item.setMenu(Some(&menu));

    let wheel = Rc::new(wheel::Wheel::new(mtm));
    let _monitor = monitor::start({
        let wheel = wheel.clone();
        move |event| match event {
            DragEvent::Start { point, files } => {
                // A PDF has no slices; then nothing is shown and Drop picks nothing.
                let targets = files.first().and_then(|f| Kind::from_path(f)).map(|k| k.targets(tools));
                if let Some(targets) = targets.filter(|t| !t.is_empty()) {
                    wheel.show(point, &targets);
                }
            }
            DragEvent::Move { point } => {
                wheel.hover(point);
            }
            DragEvent::Cancel => wheel.hide(),
            DragEvent::Drop { point, files } => {
                let picked = wheel.hover(point);
                wheel.hide();
                if let Some(target) = picked {
                    // One thread, files in order: two files can map to the same output name, which must not race.
                    // Files the target does not apply to (a mixed drag) are skipped, not converted wrongly.
                    std::thread::spawn(move || {
                        for file in files {
                            if !Kind::from_path(&file).is_some_and(|k| k.targets(tools).contains(&target)) {
                                continue;
                            }
                            match convert::convert(&file, target, tools) {
                                Ok(out) => eprintln!("converted: {}", out.display()),
                                Err(e) => {
                                    eprintln!("convert failed for {}: {e}", file.display());
                                    notify::show("Cyclone: conversion failed", &notify::failure_text(&file, target, &e));
                                }
                            }
                        }
                    });
                }
            }
        }
    });

    app.run();
}
