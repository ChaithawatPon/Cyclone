//! Turns a source file into a new file of another kind, next to the source. Never overwrites.

use crate::data;
use crate::formats::Kind;
use crate::tools::Tools;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Convert `src` to `target`. Returns the path of the new file.
pub fn convert(src: &Path, target: Kind, tools: Tools) -> Result<PathBuf, String> {
    let from = Kind::from_path(src).ok_or("unsupported file type")?;
    if !from.targets(tools).contains(&target) {
        return Err(format!("cannot convert {} to {}", from.label(), target.label()));
    }
    let out = free_path(src, target);
    match backend(from, target) {
        Backend::Sips => run_sips(src, target.sips_name().ok_or("sips cannot write this kind")?, &out)?,
        Backend::Office => run_office(src, &out)?,
        Backend::Textutil => run_textutil(src, target, &out)?,
        Backend::TextToPdf => {
            // textutil cannot write PDF: make a temporary DOCX, then print it with office2pdf.
            let tmp = std::env::temp_dir().join(format!("cyclone-{}.docx", std::process::id()));
            run_textutil(src, Kind::Docx, &tmp)?;
            let pdf = run_office(&tmp, &out);
            let _ = std::fs::remove_file(&tmp);
            pdf?
        }
        Backend::Data => {
            let text = std::fs::read_to_string(src).map_err(|e| format!("cannot read file: {e}"))?;
            let converted = if from == Kind::Csv { data::csv_to_json(&text)? } else { data::json_to_csv(&text)? };
            std::fs::write(&out, converted).map_err(|e| format!("cannot write file: {e}"))?;
        }
    }
    Ok(out)
}

enum Backend {
    Sips,
    Office,
    Textutil,
    TextToPdf,
    Data,
}

/// Which program does this conversion. Only called for pairs `targets()` allows.
fn backend(from: Kind, target: Kind) -> Backend {
    match (from, target) {
        (Kind::Png | Kind::Jpeg, _) => Backend::Sips,
        (Kind::Csv | Kind::Json, _) => Backend::Data,
        (Kind::Txt | Kind::Rtf | Kind::Html, Kind::Pdf) => Backend::TextToPdf,
        (_, Kind::Pdf) => Backend::Office,
        _ => Backend::Textutil,
    }
}

/// `name.ext`, or `name 2.ext`, `name 3.ext`... when taken.
fn free_path(src: &Path, target: Kind) -> PathBuf {
    let dir = src.parent().unwrap_or(Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("converted");
    let ext = target.extension();
    let mut out = dir.join(format!("{stem}.{ext}"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{stem} {n}.{ext}"));
        n += 1;
    }
    out
}

fn run_sips(src: &Path, format: &str, out: &Path) -> Result<(), String> {
    let result = Command::new("/usr/bin/sips")
        .args(["-s", "format", format])
        .arg(src)
        .arg("--out")
        .arg(out)
        .output()
        .map_err(|e| format!("cannot run sips: {e}"))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!("sips failed: {}", String::from_utf8_lossy(&result.stderr).trim()))
    }
}

fn run_textutil(src: &Path, target: Kind, out: &Path) -> Result<(), String> {
    let format = target.textutil_name().ok_or("textutil cannot write this kind")?;
    let result = Command::new("/usr/bin/textutil")
        .args(["-convert", format])
        .arg(src)
        .arg("-output")
        .arg(out)
        .output()
        .map_err(|e| format!("cannot run textutil: {e}"))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!("textutil failed: {}", String::from_utf8_lossy(&result.stderr).trim()))
    }
}

fn run_office(src: &Path, out: &Path) -> Result<(), String> {
    let result = office2pdf::convert(src).map_err(|e| format!("office2pdf failed: {e}"))?;
    std::fs::write(out, result.pdf).map_err(|e| format!("cannot write PDF: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1x1 PNG
    const TINY_PNG: [u8; 67] = [
            0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
            0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0xf8, 0xff, 0xff, 0x3f,
            0, 5, 0xfe, 2, 0xfe, 0xa7, 0x35, 0x81, 0x84, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42,
        ];

    fn temp_dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cyclone-test-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn free_path_skips_existing() {
        let d = temp_dir("free");
        let src = d.join("a.png");
        std::fs::write(d.join("a.jpg"), b"x").unwrap();
        assert_eq!(free_path(&src, Kind::Jpeg), d.join("a 2.jpg"));
    }

    #[test]
    fn png_to_jpeg_via_sips_keeps_source() {
        let d = temp_dir("sips");
        let src = d.join("a.png");
        std::fs::write(&src, TINY_PNG).unwrap();
        let out = convert(&src, Kind::Jpeg, Tools::default()).unwrap();
        assert_eq!(out, d.join("a.jpg"));
        assert!(out.exists() && src.exists());
    }

    #[test]
    fn png_to_pdf_via_sips() {
        let d = temp_dir("pdf");
        let src = d.join("a.png");
        std::fs::write(&src, TINY_PNG).unwrap();
        let out = convert(&src, Kind::Pdf, Tools::default()).unwrap();
        assert_eq!(out, d.join("a.pdf"));
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF"));
    }

    #[test]
    fn txt_to_rtf_and_html_via_textutil() {
        let d = temp_dir("textutil");
        let src = d.join("a.txt");
        std::fs::write(&src, "hello world").unwrap();
        let rtf = convert(&src, Kind::Rtf, Tools::default()).unwrap();
        assert!(std::fs::read_to_string(&rtf).unwrap().starts_with("{\\rtf"));
        let html = convert(&src, Kind::Html, Tools::default()).unwrap();
        assert!(std::fs::read_to_string(&html).unwrap().contains("hello world"));
        assert!(src.exists());
    }

    #[test]
    fn txt_to_pdf_via_docx_and_back_to_txt() {
        let d = temp_dir("txtpdf");
        let src = d.join("a.txt");
        std::fs::write(&src, "hello pdf").unwrap();
        let pdf = convert(&src, Kind::Pdf, Tools::default()).unwrap();
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
        let docx = convert(&src, Kind::Docx, Tools::default()).unwrap();
        let txt = convert(&docx, Kind::Txt, Tools::default()).unwrap();
        assert!(std::fs::read_to_string(txt).unwrap().contains("hello pdf"));
    }

    #[test]
    fn csv_to_json_file_next_to_source() {
        let d = temp_dir("csv");
        let src = d.join("a.csv");
        std::fs::write(&src, "x,y\n1,2\n").unwrap();
        let out = convert(&src, Kind::Json, Tools::default()).unwrap();
        assert_eq!(out, d.join("a.json"));
        assert!(std::fs::read_to_string(out).unwrap().contains("\"x\": \"1\""));
    }

    #[test]
    fn rejects_unsupported_pair() {
        assert!(convert(Path::new("a.pdf"), Kind::Png, Tools::default()).is_err());
    }
}
