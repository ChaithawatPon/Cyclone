//! Cyclone: hold Shift while dragging a file in Finder, drop it on a wheel slice to convert it.

mod access;
mod airdrop;
mod cli;
mod convert;
mod data;
mod formats;
mod icons;
mod local;
mod monitor;
mod notify;
mod pdfmake;
mod pdftext;
mod cutout;
mod tools;
mod verify;
mod wheel;

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;
use std::rc::Rc;

use formats::Kind;
use monitor::DragEvent;
use tools::Tools;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy, NSMenu, NSMenuItem, NSStatusBar};
use block2::RcBlock;
use objc2_foundation::{NSTimer, ns_string};

/// How often to look for a change of the Accessibility permission, in seconds.
const TRUST_POLL_SECS: f64 = 2.0;

/// The PDF page size for a ring choice.
fn page_size(page: icons::Page) -> pdfmake::PageSize {
    match page {
        icons::Page::Original => pdfmake::PageSize::Original,
        icons::Page::A4 => pdfmake::PageSize::A4,
        icons::Page::A5 => pdfmake::PageSize::A5,
        icons::Page::A6 => pdfmake::PageSize::A6,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if cli::is_command(&args) {
        std::process::exit(cli::run(&args, Tools::detect()));
    }
    let mtm = MainThreadMarker::new().expect("main thread");
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);

    let trusted = access::is_trusted();
    if !trusted {
        eprintln!("Cyclone needs Accessibility permission to see Shift during a drag. Opening Settings.");
        access::open_settings();
    }

    // Menu-bar icon with a Quit item. The item must be kept alive for the whole run.
    let item = NSStatusBar::systemStatusBar().statusItemWithLength(-1.0);
    if let Some(button) = item.button(mtm) {
        button.setTitle(ns_string!("🌀"));
    }
    let menu = NSMenu::new(mtm);
    let tools = Tools::detect();
    let status = unsafe {
        NSMenuItem::initWithTitle_action_keyEquivalent(
            mtm.alloc::<NSMenuItem>(),
            &objc2_foundation::NSString::from_str(access::status_line(trusted)),
            None,
            ns_string!(""),
        )
    };
    menu.addItem(&status);
    menu.addItem(&NSMenuItem::separatorItem(mtm));
    // Disabled lines (no action) telling the user which optional tools to install.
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
    let make_monitor = {
        let wheel = wheel.clone();
        move || monitor::start({
        let wheel = wheel.clone();
        move |event| match event {
            DragEvent::Start { point, files } => {
                // No files shows nothing. AirDrop is always offered for a drag, so the list is never empty then.
                let targets = formats::wheel_slices(&files, tools);
                if !targets.is_empty() {
                    wheel.show(point, &targets, &wheel::title_for(&files), wheel::Drag::of(&files));
                }
            }
            DragEvent::Move { point } => {
                wheel.hover(point);
            }
            DragEvent::Cancel => wheel.hide(),
            DragEvent::Drop { point, files } => {
                let drag = wheel::Drag::of(&files);
                let picked = wheel.hover(point);
                wheel.hide();
                match picked.map(|pick| wheel::drop_action(pick, drag)) {
                    Some(wheel::Action::AirDrop) => {
                        // Main thread: the sharing service needs it, and the conversion thread must not wait on it.
                        airdrop::send(&files);
                    }
                    Some(wheel::Action::Merge(page)) => {
                    // All dragged pictures into one PDF, in drag order. Same check and notices as a conversion.
                    let first = files.first().cloned().unwrap_or_default();
                    std::thread::spawn(move || match pdfmake::merge_pdf(&files, page_size(page)) {
                        Ok(out) => {
                            eprintln!("converted: {}", out.display());
                            if let Err(problem) = verify::verify(&out, Kind::Pdf) {
                                eprintln!("check failed for {}: {problem}", out.display());
                                notify::show("Cyclone: check the new file", &notify::damaged_text(&first, Kind::MergePdf, &problem));
                            }
                        }
                        Err(e) => {
                            eprintln!("merge failed: {e}");
                            notify::show("Cyclone: conversion failed", &notify::failure_text(&first, Kind::MergePdf, &e));
                        }
                    });
                    }
                    Some(wheel::Action::SinglePdfs(page)) => {
                        // One PDF per picture, one page each, at the chosen size. Same check and notices as a conversion.
                        std::thread::spawn(move || {
                            for file in files {
                                match pdfmake::image_pdf(&file, page_size(page)) {
                                    Ok(out) => {
                                        eprintln!("converted: {}", out.display());
                                        if let Err(problem) = verify::verify(&out, Kind::Pdf) {
                                            eprintln!("check failed for {}: {problem}", out.display());
                                            notify::show("Cyclone: check the new file", &notify::damaged_text(&file, Kind::Pdf, &problem));
                                        }
                                    }
                                    Err(e) => {
                                        eprintln!("convert failed for {}: {e}", file.display());
                                        notify::show("Cyclone: conversion failed", &notify::failure_text(&file, Kind::Pdf, &e));
                                    }
                                }
                            }
                        });
                    }
                    Some(wheel::Action::Convert(target)) => {
                    // One thread, files in order: two files can map to the same output name, which must not race.
                    // Files the target does not apply to (a mixed drag) are skipped, not converted wrongly.
                    std::thread::spawn(move || {
                        for file in files {
                            if !Kind::from_path(&file).is_some_and(|k| k.targets(tools).contains(&target)) {
                                continue;
                            }
                            match convert::convert(&file, target, tools) {
                                Ok(out) => {
                                    eprintln!("converted: {}", out.display());
                                    // Open the new file with an independent reader. A bad one is kept and flagged.
                                    if let Err(problem) = verify::verify(&out, target) {
                                        eprintln!("check failed for {}: {problem}", out.display());
                                        notify::show("Cyclone: check the new file", &notify::damaged_text(&file, target, &problem));
                                    }
                                }
                                Err(e) => {
                                    eprintln!("convert failed for {}: {e}", file.display());
                                    notify::show("Cyclone: conversion failed", &notify::failure_text(&file, target, &e));
                                }
                            }
                        }
                    });
                    }
                    None => {}
                }
            }
        }
        })
    };

    let monitor = Rc::new(RefCell::new(Some(make_monitor())));
    // The monitor sees nothing until Accessibility is granted, so a grant after launch needs a new one.
    let was_trusted = Cell::new(trusted);
    let timer_monitor = monitor.clone();
    let tick = RcBlock::new(move |_timer: NonNull<NSTimer>| {
        let now = access::is_trusted();
        match access::change(was_trusted.replace(now), now) {
            access::Change::None => return,
            access::Change::Granted => {
                // Drop the old monitor first so one event is never handled twice.
                timer_monitor.borrow_mut().take();
                *timer_monitor.borrow_mut() = Some(make_monitor());
            }
            access::Change::Revoked => {}
        }
        status.setTitle(&objc2_foundation::NSString::from_str(access::status_line(now)));
    });
    unsafe { NSTimer::scheduledTimerWithTimeInterval_repeats_block(TRUST_POLL_SECS, true, &tick) };

    app.run();
}
