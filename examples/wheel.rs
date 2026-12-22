//! Manual check: shows the Wheel for a PNG at screen point (600, 500), hovers slice 1, quits after 4 s.
//! With WHEEL_PNG_DIR set, renders offscreen instead: one PNG per source kind (all tools on), plus
//! a wheel of the Cutout and AirDrop slices, a two-PNG drag (five slices), a two-image drag, the same with the page-size ring open
//! (hovering MERGE PDF), and a single picture with its ring open. Nothing is shown on screen.
#[path = "../src/formats.rs"]
mod formats;
#[path = "../src/cutout.rs"]
mod cutout;
#[path = "../src/icon_art.rs"]
mod icon_art;
#[path = "../src/icons.rs"]
mod icons;
#[path = "../src/tools.rs"]
mod tools;
#[path = "../src/wheel.rs"]
mod wheel;

use std::path::PathBuf;

use formats::Kind;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
use objc2_foundation::{NSDate, NSRunLoop};

fn main() {
    let mtm = MainThreadMarker::new().unwrap();
    let app = NSApplication::sharedApplication(mtm);
    app.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let w = wheel::Wheel::new(mtm);

    if let Ok(dir) = std::env::var("WHEEL_PNG_DIR") {
        let all_tools = tools::Tools { libreoffice: true, ffmpeg: true, pandoc: true, cutout: true };
        let sources = [
            (Kind::Png, "photo.png"),
            (Kind::Jpeg, "photo.jpg"),
            (Kind::Pdf, "report.pdf"),
            (Kind::Docx, "letter.docx"),
            (Kind::Xlsx, "budget.xlsx"),
            (Kind::Pptx, "deck.pptx"),
            (Kind::Odt, "notes.odt"),
            (Kind::Odp, "slides.odp"),
            (Kind::Txt, "readme.txt"),
            (Kind::Rtf, "memo.rtf"),
            (Kind::Html, "page.html"),
            (Kind::Md, "README.md"),
            (Kind::Csv, "data.csv"),
            (Kind::Json, "config.json"),
            (Kind::Mp3, "song.mp3"),
            (Kind::M4a, "voice.m4a"),
            (Kind::Wav, "take.wav"),
            (Kind::Mp4, "clip.mp4"),
            (Kind::Mov, "movie.mov"),
        ];
        type Row = (String, Vec<Kind>, String, Option<usize>, wheel::Drag);
        std::fs::create_dir_all(&dir).expect("create WHEEL_PNG_DIR");
        // (file stem, slices, centre title, hovered slice, drag)
        let mut wheels: Vec<Row> = sources
            .iter()
            .map(|(kind, name)| {
                let files = [PathBuf::from(name)];
                (format!("from-{}", kind.extension()), formats::wheel_slices(&files, all_tools), name.to_string(), None, wheel::Drag::of(&files))
            })
            .collect();
        // Cutout and AirDrop are not file-type targets, so they get their own wheel.
        wheels.push(("special".into(), vec![Kind::Cutout, Kind::AirDrop], "slices".into(), None, wheel::Drag::default()));

        let pair = [PathBuf::from("a.png"), PathBuf::from("b.jpg")];
        let pair_slices = formats::wheel_slices(&pair, all_tools);
        let at = |slices: &[Kind], kind: Kind| slices.iter().position(|k| *k == kind);
        // Two PNGs: JPEG, SINGLE PDF, CUTOUT, MERGE PDF, AIRDROP (five slices).
        let two_png = [PathBuf::from("a.png"), PathBuf::from("b.png")];
        let two_png_slices = formats::wheel_slices(&two_png, all_tools);
        wheels.push(("two-png".into(), two_png_slices, "2 files".into(), None, wheel::Drag::of(&two_png)));
        wheels.push(("two-images".into(), pair_slices.clone(), "2 files".into(), None, wheel::Drag::of(&pair)));
        wheels.push(("two-images-ring".into(), pair_slices.clone(), "2 files".into(), at(&pair_slices, Kind::MergePdf), wheel::Drag::of(&pair)));
        let photo = [PathBuf::from("photo.png")];
        let photo_slices = formats::wheel_slices(&photo, all_tools);
        wheels.push(("png-ring".into(), photo_slices.clone(), "photo.png".into(), at(&photo_slices, Kind::Pdf), wheel::Drag::of(&photo)));

        for (stem, slices, title, hovered, drag) in &wheels {
            let Some(png) = w.snapshot_png(slices, title, *hovered, *drag) else {
                eprintln!("render failed: {stem}");
                continue;
            };
            let path = format!("{dir}/{stem}.png");
            std::fs::write(&path, png).expect("write png");
            println!("{path}: {}", slices.iter().map(|k| k.label()).collect::<Vec<_>>().join(" "));
        }
        return;
    }

    let files = [PathBuf::from("photo.png")];
    w.show((600.0, 500.0), &Kind::Png.targets(tools::Tools::default()), "photo.png", wheel::Drag::of(&files));
    println!("hover: {:?}", w.hover((700.0, 500.0))); // right of centre
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(4.0));
    w.hide();
}
