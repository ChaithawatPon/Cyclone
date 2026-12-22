//! Checks that a converted file is not damaged, by opening it with a reader that is independent of
//! the tool that wrote it: PDFKit, textutil, unzip, sips, ffmpeg or the plain-Rust data parser.
//! This is not Word. These readers accept some files Word would reject, so a final look in the real
//! app is still the last word.

use std::path::Path;
use std::process::Command;

use crate::data;
use crate::formats::Kind;
use crate::pdftext;
use crate::tools::Tools;

/// Ok when the file opens and has a sane structure for its kind.
pub fn verify(path: &Path, kind: Kind) -> Result<(), String> {
    // A folder result (a PDF turned into page pictures): every file in it must be sound, and it must not be empty.
    if path.is_dir() {
        let mut files: Vec<_> = std::fs::read_dir(path).map_err(|e| format!("cannot read the folder: {e}"))?.filter_map(|e| e.ok()).map(|e| e.path()).collect();
        if files.is_empty() {
            return Err("the folder is empty".into());
        }
        files.sort();
        return files.iter().try_for_each(|f| verify(f, kind).map_err(|e| format!("{}: {e}", f.file_name().unwrap_or_default().to_string_lossy())));
    }
    let size = std::fs::metadata(path).map_err(|e| format!("cannot read the file: {e}"))?.len();
    if size == 0 {
        return Err("the file is empty".into());
    }
    match kind {
        Kind::Pdf | Kind::MergePdf => match pdftext::page_count(path)? {
            0 => Err("the PDF has no pages".into()),
            _ => Ok(()),
        },
        // textutil falls back to plain text on a broken zip, so DOCX and ODT also need a sound zip.
        Kind::Docx => zip_with(path, "word/document.xml")
            .and_then(|_| no_text_boxes(path))
            .and_then(|_| readback(path, kind).map(|_| ())),
        Kind::Odt => zip_with(path, "content.xml").and_then(|_| readback(path, kind).map(|_| ())),
        Kind::Rtf | Kind::Html | Kind::Txt => readback(path, kind).map(|_| ()),
        Kind::Xlsx => zip_with(path, "xl/workbook.xml"),
        Kind::Pptx => zip_with(path, "ppt/slides/slide1.xml"),
        Kind::Odp => zip_with(path, "content.xml"),
        Kind::Png | Kind::Jpeg | Kind::Cutout => image_size(path),
        Kind::Csv => data::csv_to_json(&text_file(path)?).map(|_| ()),
        Kind::Json => data::json_to_csv(&text_file(path)?).map(|_| ()),
        Kind::Md => text_file(path).map(|_| ()),
        Kind::Mp3 | Kind::M4a | Kind::Wav | Kind::Mp4 | Kind::Mov => decode_all(path),
        // Not a file type: AirDrop writes nothing to check.
        Kind::AirDrop => Ok(()),
    }
}

/// The text a reader sees in the file, for the kinds that hold text. Used to compare content before and after.
pub fn readback(path: &Path, kind: Kind) -> Result<String, String> {
    match kind {
        Kind::Pdf => pdftext::text(path),
        Kind::Docx | Kind::Odt | Kind::Rtf | Kind::Html => {
            let out = Command::new("/usr/bin/textutil")
                .args(["-convert", "txt", "-stdout"])
                .arg(path)
                .output()
                .map_err(|e| format!("cannot run textutil: {e}"))?;
            if out.status.success() {
                Ok(String::from_utf8_lossy(&out.stdout).into_owned())
            } else {
                Err(format!("textutil cannot read the file: {}", String::from_utf8_lossy(&out.stderr).trim()))
            }
        }
        Kind::Txt | Kind::Md | Kind::Csv | Kind::Json => text_file(path),
        // The raw XML that holds the content: cell strings, slide text, or the OpenDocument body.
        Kind::Xlsx => unzip_text(path, "xl/sharedStrings.xml"),
        Kind::Pptx => unzip_text(path, "ppt/slides/slide*.xml"),
        Kind::Odp => unzip_text(path, "content.xml"),
        _ => Err("this kind holds no text".into()),
    }
}

fn unzip_text(path: &Path, part: &str) -> Result<String, String> {
    let out = Command::new("/usr/bin/unzip").arg("-p").arg(path).arg(part).output().map_err(|e| format!("cannot run unzip: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(format!("cannot read {part} from the file"))
    }
}

fn text_file(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("not readable text: {e}"))
}

/// A zip file that passes `unzip -t` and holds the main part of its format.
fn zip_with(path: &Path, part: &str) -> Result<(), String> {
    let test = Command::new("/usr/bin/unzip").arg("-tq").arg(path).output().map_err(|e| format!("cannot run unzip: {e}"))?;
    if !test.status.success() {
        return Err("not a valid zip file".into());
    }
    let list = Command::new("/usr/bin/unzip").arg("-Z1").arg(path).output().map_err(|e| format!("cannot run unzip: {e}"))?;
    if String::from_utf8_lossy(&list.stdout).lines().any(|l| l == part) {
        Ok(())
    } else {
        Err(format!("the zip has no {part}"))
    }
}

/// A DOCX whose text sits in floating boxes (one per line) opens fine but looks broken in Word.
/// That is what LibreOffice's PDF import produced, so a DOCX with text boxes counts as damaged.
fn no_text_boxes(path: &Path) -> Result<(), String> {
    let xml = Command::new("/usr/bin/unzip").args(["-p"]).arg(path).arg("word/document.xml").output().map_err(|e| format!("cannot run unzip: {e}"))?;
    if String::from_utf8_lossy(&xml.stdout).contains("<w:txbxContent>") {
        Err("the text is in floating text boxes, not in paragraphs".into())
    } else {
        Ok(())
    }
}

fn image_size(path: &Path) -> Result<(), String> {
    image_dims(path).map(|_| ())
}

/// Width and height in pixels, read by sips. Fails when sips cannot read the image.
pub fn image_dims(path: &Path) -> Result<(u32, u32), String> {
    let out = Command::new("/usr/bin/sips")
        .args(["-g", "pixelWidth", "-g", "pixelHeight"])
        .arg(path)
        .output()
        .map_err(|e| format!("cannot run sips: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let value = |key: &str| text.lines().find_map(|l| l.trim().strip_prefix(key)?.trim().parse::<u32>().ok()).filter(|n| *n > 0);
    match (out.status.success(), value("pixelWidth:"), value("pixelHeight:")) {
        (true, Some(w), Some(h)) => Ok((w, h)),
        _ => Err("sips cannot read the image".into()),
    }
}

/// Length in seconds, read from the header line that `ffmpeg -i` prints.
pub fn duration_secs(path: &Path) -> Result<f64, String> {
    let ffmpeg = Tools::find("ffmpeg").ok_or("ffmpeg is needed to read the duration")?;
    let out = Command::new(ffmpeg).arg("-i").arg(path).output().map_err(|e| format!("cannot run ffmpeg: {e}"))?;
    let text = String::from_utf8_lossy(&out.stderr);
    let stamp = text.split("Duration:").nth(1).and_then(|r| r.split(',').next()).map(str::trim).ok_or("no duration in the file")?;
    let mut parts = stamp.split(':').map(|p| p.parse::<f64>());
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(h)), Some(Ok(m)), Some(Ok(s))) => Ok(h * 3600.0 + m * 60.0 + s),
        _ => Err(format!("cannot read the duration {stamp:?}")),
    }
}

/// Checks that a conversion kept what must not change: the pixel size of an image, the length of audio or video.
/// Other pairs have nothing to compare and pass.
pub fn same_as_source(src: &Path, from: Kind, out: &Path, to: Kind) -> Result<(), String> {
    let image = |k: Kind| matches!(k, Kind::Png | Kind::Jpeg);
    let media = |k: Kind| matches!(k, Kind::Mp3 | Kind::M4a | Kind::Wav | Kind::Mp4 | Kind::Mov);
    if image(from) && image(to) {
        let (a, b) = (image_dims(src)?, image_dims(out)?);
        if a != b {
            return Err(format!("the image is {}x{} but the source is {}x{}", b.0, b.1, a.0, a.1));
        }
    } else if media(from) && media(to) {
        let (a, b) = (duration_secs(src)?, duration_secs(out)?);
        // Encoders add a little padding; allow 0.15 s or 2 percent, whichever is larger.
        if (a - b).abs() > f64::max(0.15, a * 0.02) {
            return Err(format!("the output lasts {b:.2} s but the source lasts {a:.2} s"));
        }
    }
    Ok(())
}

/// Decode the whole stream; any warning counts as damage.
fn decode_all(path: &Path) -> Result<(), String> {
    let ffmpeg = Tools::find("ffmpeg").ok_or("ffmpeg is needed to check audio and video")?;
    let out = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "null", "-"])
        .output()
        .map_err(|e| format!("cannot run ffmpeg: {e}"))?;
    let errors = String::from_utf8_lossy(&out.stderr);
    if out.status.success() && errors.trim().is_empty() {
        Ok(())
    } else {
        Err(format!("ffmpeg found damage: {}", errors.trim()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("cyclone-verify-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// Write the first half of a file: a typical damaged download or interrupted write.
    fn cut_in_half(from: &Path, to: &Path) {
        let bytes = std::fs::read(from).unwrap();
        std::fs::write(to, &bytes[..bytes.len() / 2]).unwrap();
    }

    #[test]
    fn good_files_pass_and_half_files_fail() {
        let d = dir("neg");
        let txt = d.join("a.txt");
        std::fs::write(&txt, "cyclone-check-42 ".repeat(200)).unwrap();
        // PDF (sips from an image is enough: no LibreOffice), DOCX (textutil), PNG (sips from a TXT-free source below).
        let docx = crate::convert::convert(&txt, Kind::Docx, Tools::default()).unwrap();
        let png = d.join("a.png");
        std::fs::write(&png, crate::convert::TINY_PNG_FOR_TESTS).unwrap();
        let pdf = crate::convert::convert(&png, Kind::Pdf, Tools::default()).unwrap();
        for (good, kind) in [(&docx, Kind::Docx), (&pdf, Kind::Pdf), (&png, Kind::Png)] {
            assert_eq!(verify(good, kind), Ok(()), "{kind:?} should pass");
            let bad = d.join(format!("bad.{}", kind.extension()));
            cut_in_half(good, &bad);
            assert!(verify(&bad, kind).is_err(), "half a {kind:?} must fail");
        }
        // The old LibreOffice PDF import output: a valid DOCX whose text is in floating boxes.
        let boxed = d.join("boxed.docx");
        let make = Command::new("/bin/sh")
            .arg("-c")
            .arg(format!(
                "cd '{0}'; unzip -q -o '{1}' -d bx && printf '%s' '<w:document><w:body><w:txbxContent>x</w:txbxContent></w:body></w:document>' > bx/word/document.xml && cd bx && zip -q -r '{2}' .",
                d.display(), docx.display(), boxed.display()
            ))
            .output()
            .unwrap();
        assert!(make.status.success(), "could not build the boxed DOCX sample");
        assert!(verify(&boxed, Kind::Docx).unwrap_err().contains("text boxes"));
        std::fs::write(d.join("empty.pdf"), b"").unwrap();
        assert!(verify(&d.join("empty.pdf"), Kind::Pdf).is_err());
        std::fs::write(d.join("junk.json"), b"{not json").unwrap();
        assert!(verify(&d.join("junk.json"), Kind::Json).is_err());
    }

    #[test]
    fn invalid_utf8_markdown_fails() {
        let d = dir("md");
        std::fs::write(d.join("bad.md"), [0xffu8, 0xfe, 0x00, 0x80]).unwrap();
        assert!(verify(&d.join("bad.md"), Kind::Md).is_err());
        std::fs::write(d.join("good.md"), "# title\n").unwrap();
        assert_eq!(verify(&d.join("good.md"), Kind::Md), Ok(()));
    }

    #[test]
    fn image_of_another_size_fails_the_size_check() {
        let d = dir("size");
        let a = d.join("a.png");
        std::fs::write(&a, crate::convert::TINY_PNG_FOR_TESTS).unwrap();
        assert_eq!(image_dims(&a), Ok((1, 1)));
        let big = d.join("big.png");
        let r = Command::new("/usr/bin/sips").args(["-z", "4", "4"]).arg(&a).arg("--out").arg(&big).output().unwrap();
        assert!(r.status.success());
        assert_eq!(same_as_source(&a, Kind::Png, &a, Kind::Png), Ok(()));
        assert!(same_as_source(&a, Kind::Png, &big, Kind::Png).unwrap_err().contains("4x4"));
    }

    #[test]
    fn media_of_another_length_fails_the_duration_check() {
        let Some(ffmpeg) = Tools::find("ffmpeg") else {
            eprintln!("skipped: ffmpeg is not installed");
            return;
        };
        let d = dir("dur");
        let make = |name: &str, secs: &str| {
            let p = d.join(name);
            let r = Command::new(&ffmpeg).args(["-loglevel", "error", "-f", "lavfi", "-i", "anullsrc=r=8000:cl=mono", "-t", secs]).arg(&p).output().unwrap();
            assert!(r.status.success());
            p
        };
        let (one, short) = (make("one.wav", "1"), make("short.wav", "0.3"));
        let secs = duration_secs(&one).unwrap();
        assert!((secs - 1.0).abs() < 0.05, "got {secs}");
        assert_eq!(same_as_source(&one, Kind::Wav, &one, Kind::Wav), Ok(()));
        assert!(same_as_source(&one, Kind::Wav, &short, Kind::Wav).unwrap_err().contains("lasts"));
    }

    #[test]
    fn a_well_formed_workbook_without_the_value_is_caught() {
        let tools = Tools::detect();
        if !tools.libreoffice {
            eprintln!("skipped: LibreOffice is not installed");
            return;
        }
        let d = dir("xlsx");
        let (full, other) = (d.join("full.csv"), d.join("other.csv"));
        std::fs::write(&full, "name,value\ncyclone-check-42,2\n").unwrap();
        std::fs::write(&other, "name,value\nsomething-else,2\n").unwrap();
        let good = crate::convert::convert(&full, Kind::Xlsx, tools).unwrap();
        let empty = crate::convert::convert(&other, Kind::Xlsx, tools).unwrap();
        // Both are well-formed workbooks; only the content tells them apart.
        assert_eq!(verify(&good, Kind::Xlsx), Ok(()));
        assert_eq!(verify(&empty, Kind::Xlsx), Ok(()));
        assert!(readback(&good, Kind::Xlsx).unwrap().contains("cyclone-check-42"));
        assert!(!readback(&empty, Kind::Xlsx).unwrap().contains("cyclone-check-42"));
    }
}
