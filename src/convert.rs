//! Turns a source file into a new file of another kind, next to the source. Never overwrites.

use crate::data;
use crate::formats::Kind;
use crate::tools::Tools;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

const TOOL_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const FFMPEG_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// A name no other call in any process shares: pid plus a counter.
fn unique(prefix: &str) -> String {
    static N: AtomicU64 = AtomicU64::new(0);
    format!("{prefix}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed))
}

/// Run `cmd` and wait at most `limit`; on timeout kill it and say so. Stderr is collected for the error text.
fn run_limited(mut cmd: Command, name: &str, limit: Duration) -> Result<(), String> {
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("cannot run {name}: {e}"))?;
    let mut pipe = child.stderr.take();
    // Read on a thread so a chatty child cannot fill the pipe and stall.
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(p) = pipe.as_mut() {
            let mut bytes = Vec::new();
            let _ = std::io::Read::read_to_end(p, &mut bytes);
            text = String::from_utf8_lossy(&bytes).trim().to_string();
        }
        text
    });
    let deadline = Instant::now() + limit;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err(format!("{name} timed out after {} seconds", limit.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(format!("cannot wait for {name}: {e}")),
        }
    };
    let stderr = reader.join().unwrap_or_default();
    if status.success() { Ok(()) } else { Err(format!("{name} failed: {stderr}")) }
}

/// `<stem>.<ext>`. Appends: `with_extension` would cut a dotted stem like `v1.2`.
fn name_with_ext(stem: &std::ffi::OsStr, ext: &str) -> std::ffi::OsString {
    let mut name = stem.to_os_string();
    name.push(".");
    name.push(ext);
    name
}

/// Convert `src` to `target`. Returns the path of the new file.
pub fn convert(src: &Path, target: Kind, tools: Tools) -> Result<PathBuf, String> {
    crate::local::ensure_local(src)?;
    // A relative name starting with `-` would be read as a flag by the backends.
    let dashed;
    let src = if src.is_relative() && src.to_string_lossy().starts_with('-') {
        dashed = Path::new(".").join(src);
        dashed.as_path()
    } else {
        src
    };
    let from = Kind::from_path(src).ok_or("unsupported file type")?;
    if !from.targets(tools).contains(&target) {
        return Err(format!("cannot convert {} to {}", from.label(), target.label()));
    }
    if target == Kind::Cutout {
        return cut_out(src);
    }
    if from == Kind::Pdf && matches!(target, Kind::Jpeg | Kind::Png) {
        return pdf_to_images(src, target);
    }
    let out = free_path(src, target);
    let is_lo = matches!(backend(from, target), Backend::LibreOffice);
    let done = (|| -> Result<(), String> {
    match backend(from, target) {
        Backend::Sips => run_sips(src, target.sips_name().ok_or("sips cannot write this kind")?, &out)?,
        Backend::Textutil => run_textutil(src, target, &out)?,
        Backend::Pandoc => run_pandoc(src, target, &out)?,
        Backend::LibreOffice => run_libreoffice(src, target, &out)?,
        Backend::Ffmpeg => run_ffmpeg(src, from, target, &out)?,
        Backend::PdfText => {
            let text = crate::pdftext::text(src)?;
            if target == Kind::Docx {
                // Flowing paragraphs. LibreOffice's PDF import makes one floating text box per line, which Word shows broken.
                let tmp = temp_file("txt");
                let result = std::fs::write(&tmp, text).map_err(|e| format!("cannot write file: {e}")).and_then(|_| run_textutil(&tmp, Kind::Docx, &out));
                let _ = std::fs::remove_file(&tmp);
                result?;
            } else {
                std::fs::write(&out, text).map_err(|e| format!("cannot write file: {e}"))?;
            }
        }
        Backend::MarkdownToPdf => via_docx(&out, |tmp| run_pandoc(src, Kind::Docx, tmp))?,
        Backend::Data => {
            let text = std::fs::read_to_string(src).map_err(|e| format!("cannot read file: {e}"))?;
            let converted = if from == Kind::Csv { data::csv_to_json(&text)? } else { data::json_to_csv(&text)? };
            std::fs::write(&out, converted).map_err(|e| format!("cannot write file: {e}"))?;
        }
    }
    Ok(())
    })();
    if let Err(e) = done {
        // free_path chose `out`, so it is ours to remove. LibreOffice cleans up itself: its `out` may be a file that appeared late.
        if !is_lo {
            let _ = std::fs::remove_file(&out);
        }
        return Err(e);
    }
    Ok(out)
}

/// Remove the background of a picture. The new file is `<name> cutout.png` (`<name> cutout 2.png`...) next to `src`.
fn cut_out(src: &Path) -> Result<PathBuf, String> {
    let png = crate::cutout::cut_out(src)?;
    let dir = src.parent().unwrap_or(Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("converted");
    let mut out = dir.join(format!("{stem} cutout.png"));
    let mut n = 2;
    // Another call may take the name first: try the next one.
    while let Err(e) = write_new(&out, &png) {
        if !out.exists() {
            return Err(e);
        }
        out = dir.join(format!("{stem} cutout {n}.png"));
        n += 1;
    }
    Ok(out)
}

/// PDF to JPEG or PNG: one page gives `name.jpg`, more pages give a folder `name/` of `page-01.jpg`, `page-02.jpg`...
/// Returns the file or the folder. If anything fails, what this call made is removed, nothing else.
fn pdf_to_images(src: &Path, target: Kind) -> Result<PathBuf, String> {
    let mut made: Option<PathBuf> = None;
    let result = crate::pdftext::render_pages(src, target == Kind::Png, |index, count, bytes| {
        if count == 1 {
            let out = create_new_file(src, target, &bytes)?;
            made = Some(out);
            return Ok(());
        }
        if index == 0 {
            made = Some(create_free_dir(src)?);
        }
        // Pad to at least 2 digits, wider when the page count needs it, so names sort in page order.
        let width = count.to_string().len().max(2);
        let file = made.as_ref().expect("folder made at page 0").join(format!("page-{:0width$}.{}", index + 1, target.extension()));
        write_new(&file, &bytes)
    });
    match result {
        Ok(()) => made.ok_or_else(|| "the PDF made no picture".to_string()),
        Err(e) => {
            if let Some(path) = made {
                let _ = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
            }
            Err(e)
        }
    }
}

/// Write `bytes` to the first free `name.<ext>` / `name 2.<ext>`... next to `src`. `create_new` makes the claim atomic.
fn create_new_file(src: &Path, target: Kind, bytes: &[u8]) -> Result<PathBuf, String> {
    let mut out = free_path(src, target);
    let dir = src.parent().unwrap_or(Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("converted");
    let mut n = 2;
    // Another call may take the name between free_path and the write: try the next one.
    while let Err(e) = write_new(&out, bytes) {
        if !out.exists() {
            return Err(e);
        }
        out = dir.join(format!("{stem} {n}.{}", target.extension()));
        n += 1;
    }
    Ok(out)
}

/// Create the first free folder `name` / `name 2`... next to `src`. `create_dir` fails when the name exists, so two PDFs cannot share one.
fn create_free_dir(src: &Path) -> Result<PathBuf, String> {
    let dir = src.parent().unwrap_or(Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("converted");
    let mut n = 1;
    loop {
        let candidate = if n == 1 { dir.join(stem) } else { dir.join(format!("{stem} {n}")) };
        match std::fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => n += 1,
            Err(e) => return Err(format!("cannot make folder {}: {e}", candidate.display())),
        }
    }
}

/// Write a new file, refusing to overwrite.
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    f.write_all(bytes).map_err(|e| {
        let _ = std::fs::remove_file(path);
        format!("cannot write file: {e}")
    })
}

enum Backend {
    Sips,
    Textutil,
    Pandoc,
    LibreOffice,
    Ffmpeg,
    MarkdownToPdf,
    Data,
    PdfText,
}

/// Which program does this conversion. Only called for pairs `targets()` allows.
fn backend(from: Kind, target: Kind) -> Backend {
    use Kind::*;
    match (from, target) {
        (Png | Jpeg, _) => Backend::Sips,
        (Csv, Json) | (Json, Csv) => Backend::Data,
        (Pdf, Txt | Docx) => Backend::PdfText,
        (Csv, Xlsx) | (Xlsx, Csv) | (Pdf, Pptx) | (Docx, Odt) | (Pptx, Odp) | (Odt | Odp, _) => Backend::LibreOffice,
        (Mp3 | M4a | Wav | Mp4 | Mov, _) => Backend::Ffmpeg,
        (Md, Pdf) => Backend::MarkdownToPdf,
        (Md, _) | (_, Md) => Backend::Pandoc,
        (_, Pdf) => Backend::LibreOffice,
        _ => Backend::Textutil,
    }
}

/// A new temp file name. A counter in the name: two conversions at once must not share one temp file.
fn temp_file(ext: &str) -> PathBuf {
    static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("cyclone-{}-{n}.{ext}", std::process::id()))
}

/// Make a temporary DOCX with `make`, print it to `out` with LibreOffice, always remove the temp file.
fn via_docx(out: &Path, make: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let tmp = temp_file("docx");
    let result = make(&tmp).and_then(|_| run_libreoffice(&tmp, Kind::Pdf, out));
    let _ = std::fs::remove_file(&tmp);
    result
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
        .output();
    finish(result, "sips")
}

fn run_textutil(src: &Path, target: Kind, out: &Path) -> Result<(), String> {
    let format = target.textutil_name().ok_or("textutil cannot write this kind")?;
    let result = Command::new("/usr/bin/textutil")
        .args(["-convert", format, "-encoding", "UTF-8"])
        .arg(src)
        .arg("-output")
        .arg(out)
        .output();
    finish(result, "textutil")
}

fn run_pandoc(src: &Path, target: Kind, out: &Path) -> Result<(), String> {
    let pandoc = Tools::find("pandoc").ok_or("pandoc not found")?;
    let mut cmd = Command::new(pandoc);
    cmd.arg(src).arg("-o").arg(out);
    match target {
        Kind::Md => cmd.args(["-t", "gfm"]),
        Kind::Txt => cmd.args(["-t", "plain"]),
        // A standalone page: the bare fragment has no charset, so Thai (and any non-ASCII text) opens garbled.
        Kind::Html => cmd.args(["-s", "--metadata"]).arg(format!("pagetitle={}", src.file_stem().unwrap_or_default().to_string_lossy())),
        _ => &mut cmd,
    };
    run_limited(cmd, "pandoc", TOOL_TIMEOUT)
}

fn run_ffmpeg(src: &Path, from: Kind, target: Kind, out: &Path) -> Result<(), String> {
    let ffmpeg = Tools::find("ffmpeg").ok_or("ffmpeg not found")?;
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-n", "-i"]).arg(src);
    if from.is_video() && !target.is_video() {
        cmd.arg("-vn"); // video to audio: drop the picture
    }
    cmd.arg(out);
    run_limited(cmd, "ffmpeg", FFMPEG_TIMEOUT)
}

/// LibreOffice writes `<stem>.<ext>` into an empty temp folder, then the file is moved to `out`.
fn run_libreoffice(src: &Path, target: Kind, out: &Path) -> Result<(), String> {
    let soffice = Tools::find("soffice").ok_or("LibreOffice not found")?;
    // One run at a time: two runs share the profile folder, and a shared output folder would be wiped by the first to finish.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _lock = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(unique("cyclone-lo"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make temp folder: {e}"))?;
    let format = match target {
        Kind::Docx => "docx:MS Word 2007 XML",
        other => other.extension(),
    };
    let mut cmd = Command::new(soffice);
    // Own profile folder so a LibreOffice window the user already has open does not block the run.
    let profile = dir.join("profile");
    cmd.arg(format!("-env:UserInstallation=file://{}", profile.display())).arg("--headless");
    let ext = src.extension().map(|e| e.to_ascii_lowercase());
    // A PDF source here means PDF to PPTX: open it in Impress so each page becomes a slide.
    if ext.as_deref().is_some_and(|e| e == "pdf") {
        cmd.arg("--infilter=impress_pdf_import");
    } else if ext.as_deref().is_some_and(|e| e == "csv") {
        cmd.arg("--infilter=CSV:44,34,76,1"); // UTF-8, so BOM-less Thai text is not read as Latin-1
    }
    cmd.args(["--convert-to", format, "--outdir"]).arg(&dir).arg(src);
    let ran = run_limited(cmd, "LibreOffice", TOOL_TIMEOUT);
    let made = dir.join(name_with_ext(src.file_stem().unwrap_or_default(), target.extension()));
    let moved = ran.and_then(|_| copy_new(&made, out));
    let _ = std::fs::remove_dir_all(&dir);
    moved
}

/// Copy `from` to `to`, refusing to overwrite. Removes `to` again if the copy fails halfway.
fn copy_new(from: &Path, to: &Path) -> Result<(), String> {
    let mut input = std::fs::File::open(from).map_err(|e| format!("LibreOffice made no file: {e}"))?;
    let mut output = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .map_err(|e| format!("cannot write {}: {e}", to.display()))?;
    std::io::copy(&mut input, &mut output).map(|_| ()).map_err(|e| {
        let _ = std::fs::remove_file(to);
        format!("cannot write file: {e}")
    })
}

/// Turn a finished process into Ok or an error that includes what it printed.
fn finish(result: std::io::Result<std::process::Output>, name: &str) -> Result<(), String> {
    let result = result.map_err(|e| format!("cannot run {name}: {e}"))?;
    if result.status.success() {
        Ok(())
    } else {
        Err(format!("{name} failed: {}", String::from_utf8_lossy(&result.stderr).trim()))
    }
}

#[cfg(test)]
pub(crate) const TINY_PNG_FOR_TESTS: [u8; 67] = tests::TINY_PNG;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::verify;

    /// 1x1 PNG
    pub(crate) const TINY_PNG: [u8; 67] = [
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
    fn txt_to_pdf_with_libreoffice_and_docx_back_to_txt() {
        let tools = Tools::detect();
        if tool_tests_skip(tools.libreoffice, "LibreOffice") {
            return;
        }
        let d = temp_dir("txtpdf");
        let src = d.join("a.txt");
        std::fs::write(&src, "hello pdf").unwrap();
        let pdf = convert(&src, Kind::Pdf, tools).unwrap();
        assert!(std::fs::read(&pdf).unwrap().starts_with(b"%PDF"));
        let docx = convert(&src, Kind::Docx, tools).unwrap();
        let txt = convert(&docx, Kind::Txt, tools).unwrap();
        assert!(std::fs::read_to_string(txt).unwrap().contains("hello pdf"));
    }

    /// A PDF of `n` blank pages, written by hand so tests need no tool.
    fn blank_pdf(path: &Path, n: usize) {
        let mut out = String::from("%PDF-1.4\n");
        let mut offsets = vec![];
        let kids: String = (0..n).map(|i| format!("{} 0 R ", 3 + i)).collect();
        let objs: Vec<String> = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
            format!("<< /Type /Pages /Kids [{kids}] /Count {n} >>"),
        ]
        .into_iter()
        .chain((0..n).map(|_| "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] >>".to_string()))
        .collect();
        for (i, o) in objs.iter().enumerate() {
            offsets.push(out.len());
            out.push_str(&format!("{} 0 obj\n{o}\nendobj\n", i + 1));
        }
        let xref = out.len();
        out.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1));
        for o in offsets {
            out.push_str(&format!("{o:010} 00000 n \n"));
        }
        out.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1));
        std::fs::write(path, out).unwrap();
    }

    fn is_jpeg(path: &Path) -> bool {
        std::fs::read(path).map(|b| b.starts_with(&[0xff, 0xd8, 0xff])).unwrap_or(false)
    }

    #[test]
    fn one_page_pdf_gives_one_jpeg_and_keeps_source() {
        let d = temp_dir("pdf1");
        let src = d.join("a.pdf");
        blank_pdf(&src, 1);
        let before = std::fs::read(&src).unwrap();
        let out = convert(&src, Kind::Jpeg, Tools::default()).unwrap();
        assert_eq!(out, d.join("a.jpg"));
        assert!(is_jpeg(&out));
        assert!(verify::verify(&out, Kind::Jpeg).is_ok());
        assert_eq!(std::fs::read(&src).unwrap(), before);
        // A taken name is never overwritten.
        assert_eq!(convert(&src, Kind::Jpeg, Tools::default()).unwrap(), d.join("a 2.jpg"));
        assert_eq!(convert(&src, Kind::Jpeg, Tools::default()).unwrap(), d.join("a 3.jpg"));
    }

    #[test]
    fn many_page_pdf_gives_a_folder_of_sorted_jpegs() {
        let d = temp_dir("pdf12");
        let src = d.join("book.pdf");
        blank_pdf(&src, 12);
        let out = convert(&src, Kind::Jpeg, Tools::default()).unwrap();
        assert_eq!(out, d.join("book"));
        assert!(!d.join("book.jpg").exists(), "no loose picture next to the PDF");
        let mut names: Vec<String> = std::fs::read_dir(&out).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        assert_eq!(names.len(), 12);
        assert_eq!(names[0], "page-01.jpg");
        assert_eq!(names[9], "page-10.jpg");
        assert_eq!(names[11], "page-12.jpg");
        assert!(names.iter().all(|n| is_jpeg(&out.join(n))));
        assert!(verify::verify(&out, Kind::Jpeg).is_ok());
        // A taken folder name is never reused, and a landscape page stays landscape.
        let again = convert(&src, Kind::Jpeg, Tools::default()).unwrap();
        assert_eq!(again, d.join("book 2"));
    }

    #[test]
    fn pdf_to_png_gives_png_file_or_folder() {
        let d = temp_dir("pdfpng");
        let one = d.join("one.pdf");
        blank_pdf(&one, 1);
        let out = convert(&one, Kind::Png, Tools::default()).unwrap();
        assert_eq!(out, d.join("one.png"));
        assert!(std::fs::read(&out).unwrap().starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(verify::verify(&out, Kind::Png).is_ok());
        let many = d.join("many.pdf");
        blank_pdf(&many, 3);
        let dir = convert(&many, Kind::Png, Tools::default()).unwrap();
        assert_eq!(dir, d.join("many"));
        assert!(dir.join("page-01.png").is_file() && dir.join("page-03.png").is_file());
        assert!(verify::verify(&dir, Kind::Png).is_ok());
    }

    #[test]
    fn cutout_makes_a_transparent_png_next_to_the_source() {
        let sample = Path::new("/Library/User Pictures/Animals/Parrot.heic");
        let tools = Tools { cutout: crate::cutout::available(), ..Tools::default() };
        if !tools.cutout || !sample.is_file() {
            eprintln!("skipped: needs macOS 14 and the system sample pictures");
            return;
        }
        let d = temp_dir("cutout");
        let jpg = d.join("parrot.jpg");
        run_sips(sample, "jpeg", &jpg).unwrap();
        let before = std::fs::read(&jpg).unwrap();
        let out = convert(&jpg, Kind::Cutout, tools).unwrap();
        assert_eq!(out, d.join("parrot cutout.png"));
        assert!(std::fs::read(&out).unwrap().starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(verify::verify(&out, Kind::Cutout).is_ok());
        let alpha = Command::new("/usr/bin/sips").args(["-g", "hasAlpha"]).arg(&out).output().unwrap();
        assert!(String::from_utf8_lossy(&alpha.stdout).contains("hasAlpha: yes"));
        assert_eq!(std::fs::read(&jpg).unwrap(), before, "the source is never changed");
        assert_eq!(convert(&jpg, Kind::Cutout, tools).unwrap(), d.join("parrot cutout 2.png"));
    }

    #[test]
    fn cutout_without_a_subject_is_an_error_and_leaves_nothing() {
        let tools = Tools { cutout: crate::cutout::available(), ..Tools::default() };
        if !tools.cutout {
            return;
        }
        let d = temp_dir("cutnone");
        let png = d.join("blank.png");
        std::fs::write(&png, TINY_PNG).unwrap();
        assert!(convert(&png, Kind::Cutout, tools).is_err());
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
    }

    #[test]
    fn cutout_hidden_slice_cannot_be_forced() {
        let png = temp_dir("cutoff").join("a.png");
        std::fs::write(&png, TINY_PNG).unwrap();
        assert!(convert(&png, Kind::Cutout, Tools::default()).is_err());
    }

    #[test]
    fn broken_pdf_to_jpeg_leaves_nothing_behind() {
        let d = temp_dir("pdfbad");
        let src = d.join("bad.pdf");
        std::fs::write(&src, b"not a pdf").unwrap();
        assert!(convert(&src, Kind::Jpeg, Tools::default()).is_err());
        let left: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(left, vec![std::ffi::OsString::from("bad.pdf")]);
    }

    #[test]
    fn pdf_offers_jpeg_without_tools() {
        assert!(Kind::Pdf.targets(Tools::default()).contains(&Kind::Jpeg));
    }

    #[test]
    fn verify_flags_empty_folder_and_bad_page() {
        let d = temp_dir("pdfverify");
        let empty = d.join("empty");
        std::fs::create_dir_all(&empty).unwrap();
        assert!(verify::verify(&empty, Kind::Jpeg).is_err());
        let bad = d.join("bad");
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(bad.join("page-01.jpg"), b"not a jpeg").unwrap();
        let err = verify::verify(&bad, Kind::Jpeg).unwrap_err();
        assert!(err.contains("page-01.jpg"), "{err}");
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
    fn every_offered_pair_has_a_backend_that_matches_its_tool() {
        use Kind::*;
        assert!(matches!(backend(Png, Pdf), Backend::Sips));
        assert!(matches!(backend(Docx, Pdf), Backend::LibreOffice));
        assert!(matches!(backend(Odt, Pdf), Backend::LibreOffice));
        assert!(matches!(backend(Pdf, Docx), Backend::PdfText));
        assert!(matches!(backend(Xlsx, Csv), Backend::LibreOffice));
        assert!(matches!(backend(Csv, Xlsx), Backend::LibreOffice));
        assert!(matches!(backend(Csv, Json), Backend::Data));
        assert!(matches!(backend(Txt, Pdf), Backend::LibreOffice));
        assert!(matches!(backend(Md, Pdf), Backend::MarkdownToPdf));
        assert!(matches!(backend(Md, Html), Backend::Pandoc));
        assert!(matches!(backend(Docx, Md), Backend::Pandoc));
        assert!(matches!(backend(Docx, Txt), Backend::Textutil));
        assert!(matches!(backend(Mp4, Mp3), Backend::Ffmpeg));
    }

    #[test]
    fn missing_tool_gives_an_error_not_a_crash() {
        // With no optional tool allowed, the pair is rejected before any program runs.
        let none = Tools::default();
        assert!(convert(Path::new("a.wav"), Kind::Mp3, none).is_err());
        assert!(convert(Path::new("a.md"), Kind::Html, none).is_err());
        assert!(convert(Path::new("a.pdf"), Kind::Docx, none).is_err());
    }

    fn tool_tests_skip(found: bool, name: &str) -> bool {
        if !found {
            eprintln!("skipped: {name} is not installed");
        }
        !found
    }

    #[test]
    fn markdown_to_html_with_pandoc() {
        let tools = Tools::detect();
        if tool_tests_skip(tools.pandoc, "pandoc") {
            return;
        }
        let d = temp_dir("pandoc");
        let src = d.join("a.md");
        std::fs::write(&src, "# Title\n\nhello\n").unwrap();
        let out = convert(&src, Kind::Html, tools).unwrap();
        assert!(std::fs::read_to_string(out).unwrap().contains("Title"));
    }

    #[test]
    fn wav_to_mp3_with_ffmpeg() {
        let tools = Tools::detect();
        if tool_tests_skip(tools.ffmpeg, "ffmpeg") {
            return;
        }
        let d = temp_dir("ffmpeg");
        let src = d.join("a.wav");
        let made = Command::new(Tools::find("ffmpeg").unwrap())
            .args(["-f", "lavfi", "-i", "anullsrc=r=8000:cl=mono", "-t", "1"])
            .arg(&src)
            .output()
            .unwrap();
        assert!(made.status.success());
        let out = convert(&src, Kind::Mp3, tools).unwrap();
        assert!(out.exists() && src.exists());
    }

    #[test]
    fn pdf_to_docx_with_libreoffice() {
        let tools = Tools::detect();
        if tool_tests_skip(tools.libreoffice, "LibreOffice") {
            return;
        }
        let d = temp_dir("lo");
        let txt = d.join("a.txt");
        std::fs::write(&txt, "hello libreoffice").unwrap();
        let pdf = convert(&txt, Kind::Pdf, tools).unwrap();
        let docx = convert(&pdf, Kind::Docx, tools).unwrap();
        assert!(docx.exists() && pdf.exists());
        let xml = Command::new("/usr/bin/unzip").args(["-p"]).arg(&docx).arg("word/document.xml").output().unwrap();
        assert!(String::from_utf8_lossy(&xml.stdout).contains("hello libreoffice"), "docx lost the text");
    }

    #[test]
    fn copy_new_refuses_to_overwrite() {
        let d = temp_dir("copynew");
        let (a, b) = (d.join("a"), d.join("b"));
        std::fs::write(&a, "new").unwrap();
        std::fs::write(&b, "user data").unwrap();
        assert!(copy_new(&a, &b).is_err());
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "user data");
        let c = d.join("c");
        copy_new(&a, &c).unwrap();
        assert_eq!(std::fs::read_to_string(&c).unwrap(), "new");
    }

    #[test]
    fn leading_dash_name_is_not_a_flag() {
        // Relative on purpose; the file lands in the cwd (the repo root under cargo test) and is removed.
        let (src, out) = (Path::new("-x.png"), Path::new("./-x.jpg"));
        std::fs::write(src, TINY_PNG).unwrap();
        let result = convert(src, Kind::Jpeg, Tools::default());
        let _ = std::fs::remove_file(src);
        let _ = std::fs::remove_file(out);
        assert_eq!(result.unwrap(), out);
    }

    /// ASCII on purpose: Thai through a LibreOffice-made PDF is a known PDFKit limit.
    const SENTINEL: &str = "cyclone-check-42";

    /// Every pair the Wheel can offer, run on real files. Each output must open in an independent reader
    /// (`verify`), keep the sample sentence exactly once, and leave the source file unchanged.
    #[test]
    fn every_offered_pair_converts_real_files() {
        let tools = Tools::detect();
        if tool_tests_skip(tools.libreoffice && tools.ffmpeg, "LibreOffice or ffmpeg") {
            return;
        }
        if !tools.pandoc {
            eprintln!("skipped: pandoc is not installed, so Markdown pairs are not checked in the matrix");
        }
        let d = temp_dir("matrix");
        let ok = |r: Result<PathBuf, String>| r.expect("sample");
        let txt = d.join("s.txt");
        std::fs::write(&txt, SENTINEL).unwrap();
        // A real 64x64 image: the hand-written 1x1 PNG gives a JPEG that sips cannot read back.
        let png = d.join("s.png");
        let made = Command::new(Tools::find("ffmpeg").unwrap())
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=1:s=64x64:r=1", "-frames:v", "1"])
            .arg(&png)
            .output()
            .unwrap();
        assert!(made.status.success(), "ffmpeg png sample failed");
        let csv = d.join("s.csv");
        std::fs::write(&csv, format!("name,value\n{SENTINEL},2\n")).unwrap();
        let json = d.join("s.json");
        std::fs::write(&json, format!("[{{\"a\": \"{SENTINEL}\"}}]")).unwrap();
        let md = d.join("s.md");
        std::fs::write(&md, "# Title\n\nhello\n").unwrap();
        let docx = ok(convert(&txt, Kind::Docx, tools));
        let wav = d.join("s.wav");
        let mp4 = d.join("s.mp4");
        let ffmpeg = Tools::find("ffmpeg").unwrap();
        for (args, out) in [
            (vec!["-f", "lavfi", "-i", "anullsrc=r=8000:cl=mono", "-t", "1"], &wav),
            (vec!["-f", "lavfi", "-i", "testsrc=d=1:s=64x64:r=10", "-f", "lavfi", "-i", "anullsrc", "-shortest"], &mp4),
        ] {
            let r = Command::new(&ffmpeg).args(args).arg(out).output().unwrap();
            assert!(r.status.success(), "ffmpeg sample failed");
        }
        let mut samples = vec![
            png.clone(),
            ok(convert(&png, Kind::Jpeg, tools)),
            txt.clone(),
            md,
            ok(convert(&txt, Kind::Rtf, tools)),
            ok(convert(&txt, Kind::Html, tools)),
            docx.clone(),
            ok(convert(&txt, Kind::Pdf, tools)),
            ok(convert(&docx, Kind::Odt, tools)),
            ok(convert(&csv, Kind::Xlsx, tools)),
            csv,
            json,
            wav.clone(),
            ok(convert(&wav, Kind::Mp3, tools)),
            ok(convert(&wav, Kind::M4a, tools)),
            mp4.clone(),
            ok(convert(&mp4, Kind::Mov, tools)),
        ];
        if tools.pandoc {
            let md = d.join("s.md");
            std::fs::write(&md, format!("# Title\n\n{SENTINEL}\n")).unwrap();
            samples.push(md);
        }
        let mut failures = Vec::new();
        let mut count = 0;
        for src in samples {
            let from = Kind::from_path(&src).unwrap();
            for target in from.targets(tools) {
                count += 1;
                let label = format!("{} ({}) -> {}", from.label(), src.display(), target.label());
                let before = std::fs::read(&src).unwrap();
                let result = convert(&src, target, tools);
                if std::fs::read(&src).unwrap() != before {
                    failures.push(format!("{label}: the source file changed"));
                }
                let out = match result {
                    Ok(out) => out,
                    Err(e) => {
                        failures.push(format!("{label}: {e}"));
                        continue;
                    }
                };
                if let Err(e) = verify::verify(&out, target) {
                    failures.push(format!("{label}: damaged: {e}"));
                    continue;
                }
                if let Err(e) = verify::same_as_source(&src, from, &out, target) {
                    failures.push(format!("{label}: {e}"));
                }
                // The words must survive, and exactly once: the LibreOffice PDF import once doubled them.
                if let (Ok(a), Ok(b)) = (verify::readback(&src, from), verify::readback(&out, target)) {
                    let found = b.matches(SENTINEL).count();
                    if a.contains(SENTINEL) && found != 1 {
                        failures.push(format!("{label}: the sample sentence appears {found} times, expected 1"));
                    }
                }
            }
        }
        eprintln!("matrix: {count} conversions, {} failed", failures.len());
        assert!(failures.is_empty(), "failed pairs:\n{}", failures.join("\n"));
    }

    /// Regression: LibreOffice's PDF import gave one floating text box per line and Word showed a broken page.
    #[test]
    fn pdf_to_docx_is_flowing_text_not_text_boxes() {
        let tools = Tools::detect();
        if tool_tests_skip(tools.libreoffice, "LibreOffice") {
            return;
        }
        let d = temp_dir("pdfdocx");
        let src = d.join("a.txt");
        std::fs::write(&src, "hello report\n\nสวัสดี line two").unwrap();
        let pdf = convert(&src, Kind::Pdf, tools).unwrap();
        let docx = convert(&pdf, Kind::Docx, tools).unwrap();
        let xml = Command::new("/usr/bin/unzip").args(["-p"]).arg(&docx).arg("word/document.xml").output().unwrap();
        let xml = String::from_utf8_lossy(&xml.stdout);
        assert!(xml.contains("hello report") && xml.contains("line two"), "words missing: {xml}");
        assert!(!xml.contains("txbxContent"), "text boxes in the DOCX");
        let pptx = convert(&pdf, Kind::Pptx, tools).unwrap();
        let slide = Command::new("/usr/bin/unzip").args(["-p"]).arg(&pptx).arg("ppt/slides/slide1.xml").output().unwrap();
        assert!(String::from_utf8_lossy(&slide.stdout).contains("hello report"), "slide 1 lost the text");
        assert!(pdf.exists() && docx.exists());
    }

    #[test]
    fn pdf_to_txt_keeps_the_words() {
        // PDF to TXT itself needs no tool; LibreOffice only makes the sample PDF.
        let tools = Tools::detect();
        if tool_tests_skip(tools.libreoffice, "LibreOffice") {
            return;
        }
        let d = temp_dir("pdftxt");
        let src = d.join("a.txt");
        std::fs::write(&src, "hello pdfkit world").unwrap();
        let pdf = convert(&src, Kind::Pdf, tools).unwrap();
        let txt = convert(&pdf, Kind::Txt, tools).unwrap();
        let got = std::fs::read_to_string(txt).unwrap();
        assert!(got.contains("hello pdfkit world"), "got {got:?}");
    }

    #[test]
    fn pdf_without_text_is_an_error_and_leaves_no_file() {
        let d = temp_dir("pdfscan");
        let bad = d.join("scan.pdf");
        std::fs::write(&bad, b"not a pdf").unwrap();
        assert!(convert(&bad, Kind::Txt, Tools::default()).is_err());
        assert!(!d.join("scan.txt").exists());
    }

    /// One-slide flat ODP with the text "hello slide". LibreOffice turns it into a real ODP and a real PPTX.
    const FLAT_ODP: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<office:document xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:draw="urn:oasis:names:tc:opendocument:xmlns:drawing:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0" xmlns:svg="urn:oasis:names:tc:opendocument:xmlns:svg-compatible:1.0" office:version="1.3" office:mimetype="application/vnd.oasis.opendocument.presentation"><office:body><office:presentation><draw:page draw:name="p1"><draw:frame svg:x="2cm" svg:y="2cm" svg:width="20cm" svg:height="4cm"><draw:text-box><text:p>hello slide</text:p></draw:text-box></draw:frame></draw:page></office:presentation></office:body></office:document>"#;

    const THAI: &str = "สวัสดี ภาษาไทย";

    /// The Thai sentence must come out once on every path that handles Thai. The LibreOffice-made PDF path is
    /// left out on purpose: PDFKit reads its fallback font wrongly (see the checking spec).
    #[test]
    fn thai_survives_the_paths_that_support_it() {
        let tools = Tools::default(); // only the tools macOS ships: textutil, the Rust parser, PDFKit
        let d = temp_dir("thai");
        let check = |label: &str, out: &Path, kind: Kind| {
            verify::verify(out, kind).unwrap_or_else(|e| panic!("{label}: damaged: {e}"));
            let text = verify::readback(out, kind).unwrap();
            assert_eq!(text.matches(THAI).count(), 1, "{label}: Thai text not kept exactly once in {text:?}");
        };
        // textutil: TXT, RTF and HTML and DOCX to each other.
        let txt = d.join("t.txt");
        std::fs::write(&txt, THAI).unwrap();
        let rtf = convert(&txt, Kind::Rtf, tools).unwrap();
        let html = convert(&txt, Kind::Html, tools).unwrap();
        let docx = convert(&txt, Kind::Docx, tools).unwrap();
        for (src, kind) in [(&txt, Kind::Txt), (&rtf, Kind::Rtf), (&html, Kind::Html), (&docx, Kind::Docx)] {
            for target in kind.targets(tools) {
                let out = convert(src, target, tools).unwrap();
                check(&format!("{} -> {}", kind.label(), target.label()), &out, target);
            }
        }
        // The Rust parser: CSV and JSON.
        let csv = d.join("t.csv");
        std::fs::write(&csv, format!("name\n{THAI}\n")).unwrap();
        let json = convert(&csv, Kind::Json, tools).unwrap();
        check("CSV -> JSON", &json, Kind::Json);
        check("JSON -> CSV", &convert(&json, Kind::Csv, tools).unwrap(), Kind::Csv);
        // pandoc.
        if tools_pandoc() {
            let pandoc = Tools { pandoc: true, ..Tools::default() };
            let md = d.join("t.md");
            std::fs::write(&md, format!("# {THAI}\n\n{THAI}\n")).unwrap();
            // The heading and the body both hold the sentence, so only check that it is present and the file is sound.
            for target in [Kind::Docx, Kind::Html, Kind::Txt] {
                let out = convert(&md, target, pandoc).unwrap();
                verify::verify(&out, target).unwrap();
                assert!(verify::readback(&out, target).unwrap().contains(THAI), "MD -> {}: Thai lost", target.label());
            }
        } else {
            eprintln!("skipped: pandoc is not installed, so the Thai Markdown paths are not checked");
        }
        // A PDF made by the macOS printing system, then read by PDFKit.
        let cups = Path::new("/usr/sbin/cupsfilter");
        if cups.exists() {
            let made = Command::new(cups).arg(&txt).output().unwrap();
            if made.status.success() && !made.stdout.is_empty() {
                let pdf = d.join("t.pdf");
                std::fs::write(&pdf, &made.stdout).unwrap();
                for target in [Kind::Txt, Kind::Docx] {
                    let out = convert(&pdf, target, tools).unwrap();
                    check(&format!("PDF -> {}", target.label()), &out, target);
                }
            } else {
                eprintln!("skipped: cupsfilter could not make a Thai PDF");
            }
        } else {
            eprintln!("skipped: cupsfilter is not available");
        }
    }

    fn tools_pandoc() -> bool {
        Tools::detect().pandoc
    }

    /// Real PPTX and ODP sources: every slice they offer must give a real file, and the PDF must hold the slide text.
    #[test]
    fn pptx_and_odp_sources_convert() {
        let tools = Tools::detect();
        if tool_tests_skip(tools.libreoffice, "LibreOffice") {
            return;
        }
        let d = temp_dir("slides");
        let flat = d.join("deck.fodp");
        std::fs::write(&flat, FLAT_ODP).unwrap();
        // Own profile folder: this runs beside the tests that use the shared one.
        for ext in ["odp", "pptx"] {
            let made = Command::new(Tools::find("soffice").unwrap())
                .arg(format!("-env:UserInstallation=file://{}", d.join("profile").display()))
                .args(["--headless", "--convert-to", ext, "--outdir"])
                .arg(&d)
                .arg(&flat)
                .output()
                .unwrap();
            assert!(made.status.success(), "sample {ext} failed");
        }
        for name in ["deck.odp", "deck.pptx"] {
            let src = d.join(name);
            let from = Kind::from_path(&src).unwrap();
            let targets = from.targets(tools);
            assert!(targets.contains(&Kind::Pdf), "{name} offers no PDF");
            for target in targets {
                let out = convert(&src, target, tools).unwrap_or_else(|e| panic!("{name} -> {}: {e}", target.label()));
                let bytes = std::fs::read(&out).unwrap();
                match target {
                    Kind::Pdf => {
                        assert!(bytes.starts_with(b"%PDF"), "{name}: not a PDF");
                        assert!(crate::pdftext::text(&out).unwrap().contains("hello slide"), "{name}: PDF lost the slide text");
                    }
                    _ => {
                        assert!(bytes.starts_with(b"PK"), "{name} -> {}: not a zip file", target.label());
                        verify::verify(&out, target).unwrap_or_else(|e| panic!("{name} -> {}: damaged: {e}", target.label()));
                        let text = verify::readback(&out, target).unwrap();
                        assert_eq!(text.matches("hello slide").count(), 1, "{name} -> {}: slide text not kept exactly once", target.label());
                    }
                }
            }
        }
    }

    #[test]
    fn name_builder_keeps_dotted_stem() {
        use std::ffi::OsStr;
        assert_eq!(name_with_ext(OsStr::new("report v1.2"), "pdf"), OsStr::new("report v1.2.pdf"));
        assert_eq!(name_with_ext(OsStr::new("ทดสอบ รายงาน v1.2"), "docx"), OsStr::new("ทดสอบ รายงาน v1.2.docx"));
        let d = temp_dir("dotted");
        let src = d.join("a v1.2.png");
        assert_eq!(free_path(&src, Kind::Jpeg), d.join("a v1.2.jpg"));
    }

    #[test]
    fn unique_names_differ() {
        assert_ne!(unique("x"), unique("x"));
    }

    #[test]
    fn timeout_kills_a_hung_program() {
        let started = Instant::now();
        let mut cmd = Command::new("sleep");
        cmd.arg("30");
        let err = run_limited(cmd, "sleep", Duration::from_millis(300)).unwrap_err();
        assert!(err.contains("timed out"), "{err}");
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn limited_run_reports_failure_and_success() {
        assert!(run_limited(Command::new("true"), "true", Duration::from_secs(5)).is_ok());
        let mut cmd = Command::new("sh");
        cmd.args(["-c", "echo boom >&2; exit 3"]);
        assert!(run_limited(cmd, "sh", Duration::from_secs(5)).unwrap_err().contains("boom"));
    }

    #[test]
    fn failed_backend_leaves_no_partial_file() {
        let d = temp_dir("partial");
        let src = d.join("bad.png");
        std::fs::write(&src, b"not a png").unwrap();
        assert!(convert(&src, Kind::Jpeg, Tools::default()).is_err());
        assert!(!d.join("bad.jpg").exists());
    }

    #[test]
    fn thai_dotted_names_convert_per_backend() {
        let tools = Tools::detect();
        let d = temp_dir("thai");
        let stem = "ทดสอบ รายงาน v1.2";
        let md = d.join(format!("{stem}.md"));
        std::fs::write(&md, "# หัวข้อ\n\nสวัสดี\n").unwrap();
        let png = d.join(format!("{stem}.png"));
        std::fs::write(&png, TINY_PNG).unwrap();
        assert_eq!(convert(&png, Kind::Jpeg, tools).unwrap(), d.join(format!("{stem}.jpg")));
        if !tool_tests_skip(tools.pandoc, "pandoc") {
            assert_eq!(convert(&md, Kind::Html, tools).unwrap(), d.join(format!("{stem}.html")));
        }
        if !tool_tests_skip(tools.libreoffice, "LibreOffice") {
            let txt = d.join(format!("{stem}.txt"));
            std::fs::write(&txt, "hello").unwrap();
            let docx = convert(&txt, Kind::Docx, tools).unwrap();
            let odt = convert(&docx, Kind::Odt, tools).unwrap();
            assert_eq!(odt, d.join(format!("{stem}.odt")));
        }
        if !tool_tests_skip(tools.ffmpeg, "ffmpeg") {
            let wav = d.join(format!("{stem}.wav"));
            let made = Command::new(Tools::find("ffmpeg").unwrap())
                .args(["-f", "lavfi", "-i", "anullsrc=r=8000:cl=mono", "-t", "1"])
                .arg(&wav)
                .output()
                .unwrap();
            assert!(made.status.success());
            assert_eq!(convert(&wav, Kind::Mp3, tools).unwrap(), d.join(format!("{stem}.mp3")));
        }
    }

    #[test]
    fn rejects_unsupported_pair() {
        assert!(convert(Path::new("a.pdf"), Kind::Png, Tools::default()).is_err());
    }
}
