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
    let out = free_path(src, target);
    let is_lo = matches!(backend(from, target), Backend::LibreOffice);
    let done = (|| -> Result<(), String> {
    match backend(from, target) {
        Backend::Sips => run_sips(src, target.sips_name().ok_or("sips cannot write this kind")?, &out)?,
        Backend::Office => run_office(src, &out)?,
        Backend::Textutil => run_textutil(src, target, &out)?,
        Backend::Pandoc => run_pandoc(src, target, &out)?,
        Backend::LibreOffice => run_libreoffice(src, from, target, &out)?,
        Backend::Ffmpeg => run_ffmpeg(src, from, target, &out)?,
        Backend::TextToPdf => via_docx(&out, |tmp| run_textutil(src, Kind::Docx, tmp))?,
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

enum Backend {
    Sips,
    Office,
    Textutil,
    Pandoc,
    LibreOffice,
    Ffmpeg,
    TextToPdf,
    MarkdownToPdf,
    Data,
}

/// Which program does this conversion. Only called for pairs `targets()` allows.
fn backend(from: Kind, target: Kind) -> Backend {
    use Kind::*;
    match (from, target) {
        (Png | Jpeg, _) => Backend::Sips,
        (Csv, Json) | (Json, Csv) => Backend::Data,
        (Csv, Xlsx) | (Xlsx, Csv) | (Pdf, Docx) | (Docx, Odt) | (Pptx, Odp) | (Odt | Odp, _) => Backend::LibreOffice,
        (Mp3 | M4a | Wav | Mp4 | Mov, _) => Backend::Ffmpeg,
        (Md, Pdf) => Backend::MarkdownToPdf,
        (Md, _) | (_, Md) => Backend::Pandoc,
        (Txt | Rtf | Html, Pdf) => Backend::TextToPdf,
        (_, Pdf) => Backend::Office,
        _ => Backend::Textutil,
    }
}

/// Make a temporary DOCX with `make`, print it to `out` with office2pdf, always remove the temp file.
fn via_docx(out: &Path, make: impl FnOnce(&Path) -> Result<(), String>) -> Result<(), String> {
    let tmp = std::env::temp_dir().join(format!("{}.docx", unique("cyclone")));
    let result = make(&tmp).and_then(|_| run_office(&tmp, out));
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
        .args(["-convert", format])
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
fn run_libreoffice(src: &Path, from: Kind, target: Kind, out: &Path) -> Result<(), String> {
    let soffice = Tools::find("soffice").ok_or("LibreOffice not found")?;
    let dir = std::env::temp_dir().join(unique("cyclone-lo"));
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot make temp folder: {e}"))?;
    let format = match target {
        Kind::Docx => "docx:MS Word 2007 XML",
        other => other.extension(),
    };
    let mut cmd = Command::new(soffice);
    // Own profile folder so a LibreOffice window Pon already has open does not block the run.
    let profile = dir.join("profile");
    cmd.arg(format!("-env:UserInstallation=file://{}", profile.display())).arg("--headless");
    if from == Kind::Pdf {
        cmd.arg("--infilter=writer_pdf_import");
    } else if from == Kind::Csv {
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
    fn every_offered_pair_has_a_backend_that_matches_its_tool() {
        use Kind::*;
        assert!(matches!(backend(Png, Pdf), Backend::Sips));
        assert!(matches!(backend(Docx, Pdf), Backend::Office));
        assert!(matches!(backend(Odt, Pdf), Backend::LibreOffice));
        assert!(matches!(backend(Pdf, Docx), Backend::LibreOffice));
        assert!(matches!(backend(Xlsx, Csv), Backend::LibreOffice));
        assert!(matches!(backend(Csv, Xlsx), Backend::LibreOffice));
        assert!(matches!(backend(Csv, Json), Backend::Data));
        assert!(matches!(backend(Txt, Pdf), Backend::TextToPdf));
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

    #[test]
    fn every_offered_pair_converts_real_files() {
        let tools = Tools::detect();
        if tool_tests_skip(tools.libreoffice && tools.ffmpeg, "LibreOffice or ffmpeg") {
            return;
        }
        let d = temp_dir("matrix");
        let ok = |r: Result<PathBuf, String>| r.expect("sample");
        let txt = d.join("s.txt");
        std::fs::write(&txt, "hello cyclone").unwrap();
        // A real 64x64 image: the hand-written 1x1 PNG gives a JPEG that sips cannot read back.
        let png = d.join("s.png");
        let made = Command::new(Tools::find("ffmpeg").unwrap())
            .args(["-loglevel", "error", "-f", "lavfi", "-i", "testsrc=d=1:s=64x64:r=1", "-frames:v", "1"])
            .arg(&png)
            .output()
            .unwrap();
        assert!(made.status.success(), "ffmpeg png sample failed");
        let csv = d.join("s.csv");
        std::fs::write(&csv, "a,b\n1,2\n").unwrap();
        let json = d.join("s.json");
        std::fs::write(&json, "[{\"a\": \"1\"}]").unwrap();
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
        let samples = vec![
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
        let mut failures = Vec::new();
        let mut count = 0;
        for src in samples {
            let from = Kind::from_path(&src).unwrap();
            for target in from.targets(tools) {
                count += 1;
                match convert(&src, target, tools) {
                    Ok(out) if std::fs::metadata(&out).map(|m| m.len() > 0).unwrap_or(false) => {}
                    other => failures.push(format!("{} ({}) -> {}: {:?}", from.label(), src.display(), target.label(), other)),
                }
            }
        }
        eprintln!("matrix: {count} conversions, {} failed", failures.len());
        assert!(failures.is_empty(), "failed pairs:\n{}", failures.join("\n"));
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
