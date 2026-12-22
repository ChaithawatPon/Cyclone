//! Cyclone: hold Shift while dragging a file in Finder, drop it on a wheel slice to convert it.

mod access;
mod airdrop;
mod cli;
mod convert;
mod data;
mod formats;
mod icon_art;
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

use std::path::PathBuf;

use formats::Kind;
use monitor::DragEvent;
use tools::Tools;
use wheel::Screen;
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

/// What a drop asks for. AirDrop runs on the main thread; every file job runs on a worker thread.
enum Job {
    AirDrop(Vec<PathBuf>),
    Files(wheel::Action, Vec<PathBuf>),
}

/// One monitor event, handled against the screen. Returns the drop's job, if it has one.
fn on_event(event: DragEvent, screen: &dyn Screen, tools: Tools) -> Option<Job> {
    match event {
        DragEvent::Start { point, files } => {
            // No files shows nothing. AirDrop is always offered for a drag, so the list is never empty then.
            let targets = formats::wheel_slices(&files, tools);
            if !targets.is_empty() {
                screen.show(point, &targets, &wheel::title_for(&files), wheel::Drag::of(&files));
            }
            None
        }
        DragEvent::Move { point } => {
            screen.hover(point);
            None
        }
        DragEvent::Cancel => {
            screen.hide();
            None
        }
        DragEvent::Drop { point, files } => {
            let drag = wheel::Drag::of(&files);
            let picked = screen.hover(point);
            screen.hide();
            match picked.map(|pick| wheel::drop_action(pick, drag))? {
                wheel::Action::AirDrop => Some(Job::AirDrop(files)),
                action => Some(Job::Files(action, files)),
            }
        }
    }
}

/// The file work of a drop, synchronous. `main` runs it on a thread; the tests run it directly.
fn run_files(action: wheel::Action, files: &[PathBuf], tools: Tools) {
    match action {
        wheel::Action::Merge(page) => {
            // All dragged pictures into one PDF, in file-name order. Same check and notices as a conversion.
            let first = pdfmake::in_name_order(files).first().cloned().unwrap_or_default();
            match pdfmake::merge_pdf(files, page_size(page)) {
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
            }
        }
        wheel::Action::SinglePdfs(page) => {
            // One PDF per picture, one page each, at the chosen size. Same check and notices as a conversion.
            for file in files {
                match pdfmake::image_pdf(file, page_size(page)) {
                    Ok(out) => {
                        eprintln!("converted: {}", out.display());
                        if let Err(problem) = verify::verify(&out, Kind::Pdf) {
                            eprintln!("check failed for {}: {problem}", out.display());
                            notify::show("Cyclone: check the new file", &notify::damaged_text(file, Kind::Pdf, &problem));
                        }
                    }
                    Err(e) => {
                        eprintln!("convert failed for {}: {e}", file.display());
                        notify::show("Cyclone: conversion failed", &notify::failure_text(file, Kind::Pdf, &e));
                    }
                }
            }
        }
        wheel::Action::Convert(target) => {
            // Files in order. Files the target does not apply to (a mixed drag) are skipped, not converted wrongly.
            for file in files {
                if !Kind::from_path(file).is_some_and(|k| k.targets(tools).contains(&target)) {
                    continue;
                }
                match convert::convert(file, target, tools) {
                    Ok(out) => {
                        eprintln!("converted: {}", out.display());
                        // Open the new file with an independent reader. A bad one is kept and flagged.
                        if let Err(problem) = verify::verify(&out, target) {
                            eprintln!("check failed for {}: {problem}", out.display());
                            notify::show("Cyclone: check the new file", &notify::damaged_text(file, target, &problem));
                        }
                    }
                    Err(e) => {
                        eprintln!("convert failed for {}: {e}", file.display());
                        notify::show("Cyclone: conversion failed", &notify::failure_text(file, target, &e));
                    }
                }
            }
        }
        // Never reaches here: AirDrop is sent on the main thread by `main`.
        wheel::Action::AirDrop => {}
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
        move |event| match on_event(event, &*wheel, tools) {
            Some(Job::AirDrop(files)) => {
                // Main thread: the sharing service needs it, and the conversion thread must not wait on it.
                airdrop::send(&files);
            }
            Some(Job::Files(action, files)) => {
                // One thread for the whole drop, files in order: two files can map to the same output name, which must not race.
                std::thread::spawn(move || run_files(action, &files, tools));
            }
            None => {}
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

#[cfg(test)]
mod e2e {
    //! End to end without a window: raw inputs go through the real Machine, the real event handler and the real
    //! file work. Only the Wheel's screen is a fake; it runs the same hover decision as the Wheel.
    use super::*;
    use crate::formats::Kind;
    use monitor::{Input, Machine};
    use std::cell::{Cell, RefCell};
    use std::path::Path;
    use wheel::{Drag, Pick, Ring, Screen};

    /// Where the Shift drag starts: the Wheel opens here.
    const CENTER: (f64, f64) = (400.0, 400.0);

    /// A point `r` from the centre, `deg` clockwise from the top (y-up, as the Wheel uses).
    fn at(deg: f64, r: f64) -> (f64, f64) {
        (CENTER.0 + r * deg.to_radians().sin(), CENTER.1 + r * deg.to_radians().cos())
    }

    /// The Wheel's state without AppKit. Two pictures give slices Jpeg, Pdf, MergePdf, AirDrop at 0, 90, 180, 270 degrees.
    #[derive(Default)]
    struct FakeScreen {
        center: Cell<(f64, f64)>,
        targets: RefCell<Vec<Kind>>,
        drag: Cell<Drag>,
        ring: RefCell<Option<(usize, Ring)>>,
    }

    impl Screen for FakeScreen {
        fn show(&self, center: (f64, f64), targets: &[Kind], _title: &str, drag: Drag) {
            self.center.set(center);
            *self.targets.borrow_mut() = targets.to_vec();
            self.drag.set(drag);
            *self.ring.borrow_mut() = None;
        }

        fn hover(&self, point: (f64, f64)) -> Option<Pick> {
            let prev = *self.ring.borrow();
            let h = wheel::hover_step(prev, self.center.get(), &self.targets.borrow(), self.drag.get(), None, point);
            *self.ring.borrow_mut() = h.ring;
            h.pick
        }

        fn hide(&self) {}
    }

    /// The monitor state and the handler, wired the way the monitor closure in `main` wires them.
    struct Drive {
        machine: Machine,
        screen: FakeScreen,
        jobs: Vec<Job>,
    }

    impl Drive {
        fn new() -> Drive {
            Drive { machine: Machine::default(), screen: FakeScreen::default(), jobs: Vec::new() }
        }

        fn feed(&mut self, input: Input) {
            if let Some(event) = self.machine.feed(input) {
                self.jobs.extend(on_event(event, &self.screen, Tools::default()));
            }
        }
    }

    /// Mouse down, a drag past the threshold without Shift, then Shift pressed: the Wheel opens at CENTER.
    fn start_drag(d: &mut Drive, files: &[PathBuf]) {
        d.feed(Input::Down { point: (380.0, 400.0) });
        d.feed(Input::Dragged { point: CENTER, shift: false, files: files.to_vec() });
        d.feed(Input::Flags { point: CENTER, shift: true, button_down: true, files: files.to_vec() });
    }

    fn move_to(d: &mut Drive, point: (f64, f64), files: &[PathBuf]) {
        d.feed(Input::Dragged { point, shift: true, files: files.to_vec() });
    }

    /// Runs the jobs the way `main` does, except AirDrop, which only the main thread may run.
    fn finish(d: Drive) {
        for job in d.jobs {
            match job {
                Job::Files(action, files) => run_files(action, &files, Tools::default()),
                Job::AirDrop(_) => panic!("a test must not send by AirDrop"),
            }
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cyclone-e2e-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A PNG of the given pixel size, made by sips from the crate's 1x1 test picture.
    fn picture(d: &Path, name: &str, w: u32, h: u32) -> PathBuf {
        let base = d.join(".base.png");
        if !base.exists() {
            std::fs::write(&base, crate::convert::tests::TINY_PNG).unwrap();
        }
        let out = d.join(name);
        let ok = std::process::Command::new("/usr/bin/sips")
            .args(["-z", &h.to_string(), &w.to_string()])
            .arg(&base)
            .arg("--out")
            .arg(&out)
            .status()
            .unwrap()
            .success();
        assert!(ok, "sips resize");
        out
    }

    /// Names of the PDFs in `d`, sorted.
    fn pdfs(d: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(d)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".pdf"))
            .collect();
        names.sort();
        names
    }

    fn sizes(path: &Path) -> Vec<(f64, f64)> {
        pdftext::page_sizes(path).unwrap()
    }

    #[test]
    fn shift_drag_two_pictures_onto_merge_makes_one_pdf_in_name_order() {
        let d = dir("merge");
        let files = [picture(&d, "a.png", 40, 20), picture(&d, "b.png", 10, 30)];
        let mut drive = Drive::new();
        start_drag(&mut drive, &files);
        move_to(&mut drive, at(180.0, 100.0), &files); // MERGE PDF slice
        drive.feed(Input::Up { point: at(180.0, 100.0) });
        finish(drive);
        assert_eq!(pdfs(&d), vec!["a-merged.pdf"]);
        assert_eq!(sizes(&d.join("a-merged.pdf")), vec![(40.0, 20.0), (10.0, 30.0)]);
    }

    #[test]
    fn merge_moved_out_to_the_a4_chip_makes_a4_pages_in_orientation() {
        let d = dir("a4");
        let files = [picture(&d, "wide.png", 400, 200), picture(&d, "tall.png", 100, 300)];
        let mut drive = Drive::new();
        start_drag(&mut drive, &files);
        move_to(&mut drive, at(180.0, 100.0), &files); // MERGE PDF slice opens the page ring
        move_to(&mut drive, at(170.0, 150.0), &files); // across the band between slice and ring
        move_to(&mut drive, at(167.0, 180.0), &files); // A4 chip, 13 degrees clockwise of the slice's middle
        drive.feed(Input::Up { point: at(167.0, 180.0) });
        finish(drive);
        // Name order puts tall.png first, so the first page is the portrait one and the file is named after it.
        assert_eq!(pdfs(&d), vec!["tall-merged.pdf"]);
        assert_eq!(sizes(&d.join("tall-merged.pdf")), vec![(595.0, 842.0), (842.0, 595.0)]);
    }

    #[test]
    fn single_pdf_at_a5_makes_one_pdf_per_picture() {
        let d = dir("single");
        let files = [picture(&d, "a.png", 100, 300), picture(&d, "b.png", 100, 300)];
        let mut drive = Drive::new();
        start_drag(&mut drive, &files);
        move_to(&mut drive, at(90.0, 100.0), &files); // PDF slice of a picture drag
        move_to(&mut drive, at(97.0, 150.0), &files);
        move_to(&mut drive, at(103.0, 180.0), &files); // A5 chip
        drive.feed(Input::Up { point: at(103.0, 180.0) });
        finish(drive);
        assert_eq!(pdfs(&d), vec!["a.pdf", "b.pdf"]);
        assert_eq!(sizes(&d.join("a.pdf")), vec![(420.0, 595.0)]);
        assert_eq!(sizes(&d.join("b.pdf")), vec![(420.0, 595.0)]);
    }

    #[test]
    fn shift_released_before_the_drop_makes_no_file() {
        let d = dir("released");
        let files = [picture(&d, "a.png", 40, 20), picture(&d, "b.png", 10, 30)];
        let mut drive = Drive::new();
        start_drag(&mut drive, &files);
        move_to(&mut drive, at(180.0, 100.0), &files);
        drive.feed(Input::Flags { point: at(180.0, 100.0), shift: false, button_down: true, files: files.to_vec() });
        drive.feed(Input::Up { point: at(180.0, 100.0) });
        assert!(drive.jobs.is_empty());
        finish(drive);
        assert!(pdfs(&d).is_empty());
    }

    #[test]
    fn release_in_the_centre_dead_zone_makes_no_file() {
        let d = dir("centre");
        let files = [picture(&d, "a.png", 40, 20), picture(&d, "b.png", 10, 30)];
        let mut drive = Drive::new();
        start_drag(&mut drive, &files);
        move_to(&mut drive, at(180.0, 100.0), &files);
        move_to(&mut drive, CENTER, &files);
        drive.feed(Input::Up { point: CENTER });
        assert!(drive.jobs.is_empty());
        finish(drive);
        assert!(pdfs(&d).is_empty());
    }

    #[test]
    fn drag_that_never_held_shift_makes_no_file() {
        let d = dir("noshift");
        let files = [picture(&d, "a.png", 40, 20), picture(&d, "b.png", 10, 30)];
        let mut drive = Drive::new();
        drive.feed(Input::Down { point: (380.0, 400.0) });
        drive.feed(Input::Dragged { point: CENTER, shift: false, files: files.to_vec() });
        drive.feed(Input::Dragged { point: at(180.0, 100.0), shift: false, files: files.to_vec() });
        drive.feed(Input::Up { point: at(180.0, 100.0) });
        assert!(drive.jobs.is_empty());
        finish(drive);
        assert!(pdfs(&d).is_empty());
    }
}
