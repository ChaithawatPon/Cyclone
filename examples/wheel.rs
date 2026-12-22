//! Manual check: shows the Wheel for a PNG at screen point (600, 500), hovers slice 1, quits after 4 s.
//! With WHEEL_PNG_DIR set, renders offscreen instead: one PNG per source kind (all tools on), plus
//! a wheel of the Cutout and AirDrop slices, so every Kind appears. Nothing is shown on screen.
#[path = "../src/formats.rs"]
mod formats;
#[path = "../src/cutout.rs"]
mod cutout;
#[path = "../src/icons.rs"]
mod icons;
#[path = "../src/tools.rs"]
mod tools;
#[path = "../src/wheel.rs"]
mod wheel;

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
        std::fs::create_dir_all(&dir).expect("create WHEEL_PNG_DIR");
        let mut wheels: Vec<(String, Vec<Kind>, &str)> = sources
            .iter()
            .map(|(kind, name)| (format!("from-{}", kind.extension()), formats::wheel_slices(&[name.into()], all_tools), *name))
            .collect();
        // Cutout and AirDrop are not file-type targets, so they get their own wheel.
        wheels.push(("special".to_string(), vec![Kind::Cutout, Kind::AirDrop], "slices"));
        for (stem, targets, title) in &wheels {
            let Some(png) = w.snapshot_png(targets, title, None) else {
                eprintln!("render failed: {stem}");
                continue;
            };
            let path = format!("{dir}/{stem}.png");
            std::fs::write(&path, png).expect("write png");
            println!("{path}: {}", targets.iter().map(|k| k.label()).collect::<Vec<_>>().join(" "));
        }
        return;
    }

    w.show((600.0, 500.0), &Kind::Png.targets(tools::Tools::default()), "photo.png");
    println!("hover: {:?}", w.hover((700.0, 500.0))); // right of centre
    NSRunLoop::currentRunLoop().runUntilDate(&NSDate::dateWithTimeIntervalSinceNow(4.0));
    w.hide();
}
