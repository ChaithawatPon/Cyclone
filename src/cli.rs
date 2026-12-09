//! Command line mode of the same binary, for testing conversions without Finder:
//!   cyclone targets <file>...          which slices each file offers
//!   cyclone convert <ext> <file>...    convert every file to <ext> (png, pdf, docx, ...)
//!   cyclone check <file-or-folder>...  open each file with an independent reader, folders searched; exit 1 if any is damaged

use std::path::Path;

use crate::convert::convert;
use crate::formats::Kind;
use crate::tools::Tools;

/// True when the first argument is a CLI command, so the app starts the menu-bar UI otherwise.
pub fn is_command(args: &[String]) -> bool {
    matches!(args.first().map(String::as_str), Some("convert" | "targets" | "check" | "help"))
}

/// Kind for an extension such as `pdf` or `docx`.
fn parse_target(ext: &str) -> Option<Kind> {
    if ext == "cutout" {
        return Some(Kind::Cutout);
    }
    Kind::from_path(Path::new(&format!("x.{}", ext.trim_start_matches('.'))))
}

/// Counts for a `check` run.
#[derive(Debug, PartialEq, Eq)]
struct Summary {
    checked: usize,
    damaged: usize,
    skipped: usize,
}

/// Check every file in `args`; a folder is searched, subfolders included. Hidden files and folders, symbolic links
/// and unsupported types are skipped and counted, never reported as damaged. A path that cannot be read is damaged.
fn check_paths(args: &[String], mut report: impl FnMut(&str)) -> Summary {
    let mut summary = Summary { checked: 0, damaged: 0, skipped: 0 };
    let mut pending: Vec<std::path::PathBuf> = args.iter().map(std::path::PathBuf::from).collect();
    pending.reverse();
    while let Some(path) = pending.pop() {
        let hidden = path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) => {
                // A path the user typed that does not exist is an error, not something to skip.
                summary.checked += 1;
                summary.damaged += 1;
                report(&format!("BAD   {}: cannot read it: {e}", path.display()));
                continue;
            }
        };
        if hidden || meta.file_type().is_symlink() {
            summary.skipped += 1;
            continue;
        }
        if meta.is_dir() {
            match std::fs::read_dir(&path) {
                Ok(rd) => {
                    let mut inside: Vec<_> = rd.flatten().map(|e| e.path()).collect();
                    inside.sort();
                    pending.extend(inside.into_iter().rev());
                }
                Err(e) => {
                    summary.checked += 1;
                    summary.damaged += 1;
                    report(&format!("BAD   {}: cannot read the folder: {e}", path.display()));
                }
            }
            continue;
        }
        let Some(kind) = Kind::from_path(&path) else {
            summary.skipped += 1;
            continue;
        };
        summary.checked += 1;
        match crate::verify::verify(&path, kind) {
            Ok(()) => report(&format!("ok    {}", path.display())),
            Err(e) => {
                summary.damaged += 1;
                report(&format!("BAD   {}: {e}", path.display()));
            }
        }
    }
    summary
}

/// Run a command and return the process exit code: 0 all fine, 1 a conversion failed, 2 bad usage.
pub fn run(args: &[String], tools: Tools) -> i32 {
    match args.first().map(String::as_str) {
        Some("targets") if args.len() > 1 => {
            for file in &args[1..] {
                match Kind::from_path(Path::new(file)) {
                    Some(k) => {
                        let names: Vec<_> = k.targets(tools).iter().map(|t| if *t == Kind::Cutout { "cutout" } else { t.extension() }).collect();
                        println!("{file}: {}", if names.is_empty() { "(none)".into() } else { names.join(" ") });
                    }
                    None => println!("{file}: unsupported"),
                }
            }
            0
        }
        Some("convert") if args.len() > 2 => {
            let Some(target) = parse_target(&args[1]) else {
                eprintln!("unknown target: {}", args[1]);
                return 2;
            };
            let mut code = 0;
            for file in &args[2..] {
                match convert(Path::new(file), target, tools) {
                    Ok(out) => println!("ok    {file} -> {}", out.display()),
                    Err(e) => {
                        println!("FAIL  {file}: {e}");
                        code = 1;
                    }
                }
            }
            code
        }
        Some("check") if args.len() > 1 => {
            let summary = check_paths(&args[1..], |line| println!("{line}"));
            println!("checked {}, damaged {}, skipped {}", summary.checked, summary.damaged, summary.skipped);
            i32::from(summary.damaged > 0)
        }
        other => {
            eprintln!("usage:\n  cyclone targets <file>...\n  cyclone convert <ext> <file>...\n  cyclone check <file-or-folder>...");
            // `help` asked for the usage, so it is not an error.
            if other == Some("help") { 0 } else { 2 }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn only_known_words_are_commands() {
        assert!(is_command(&args(&["convert", "pdf", "a.txt"])));
        assert!(!is_command(&args(&[])));
        assert!(!is_command(&args(&["-psn_0_12345"])));
    }

    #[test]
    fn target_is_parsed_from_an_extension() {
        assert_eq!(parse_target("cutout"), Some(Kind::Cutout));
        assert_eq!(parse_target("pdf"), Some(Kind::Pdf));
        assert_eq!(parse_target(".DOCX"), Some(Kind::Docx));
        assert_eq!(parse_target("gif"), None);
    }

    #[test]
    fn check_searches_folders_skips_the_rest_and_counts_damage() {
        let d = std::env::temp_dir().join(format!("cyclone-cli-check-{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        std::fs::write(d.join("good.txt"), "fine").unwrap();
        std::fs::write(d.join("sub").join("bad.pdf"), b"not a pdf").unwrap();
        std::fs::write(d.join("notes.xyz"), b"unsupported").unwrap();
        std::fs::write(d.join(".hidden.txt"), b"hidden").unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::write(d.join(".git").join("inside.txt"), b"in a hidden folder").unwrap();
        std::os::unix::fs::symlink(d.join("good.txt"), d.join("link.txt")).unwrap();
        let mut lines = Vec::new();
        let summary = check_paths(&[d.to_string_lossy().into_owned()], |l| lines.push(l.to_string()));
        assert_eq!(summary, Summary { checked: 2, damaged: 1, skipped: 4 }); // .xyz, .hidden.txt, .git, link.txt
        assert!(lines.iter().any(|l| l.starts_with("BAD") && l.contains("bad.pdf")));
        assert!(lines.iter().any(|l| l.starts_with("ok") && l.contains("good.txt")));
        // A path that does not exist is an error, not a skip.
        let missing = d.join("no-such-folder");
        assert_eq!(check_paths(&[missing.to_string_lossy().into_owned()], |_| {}), Summary { checked: 1, damaged: 1, skipped: 0 });
        // The command exits 1 when anything is damaged and 0 for a clean folder.
        std::fs::remove_file(d.join("sub").join("bad.pdf")).unwrap();
        assert_eq!(run(&args(&["check", &d.to_string_lossy()]), Tools::default()), 0);
        std::fs::write(d.join("sub").join("bad.pdf"), b"not a pdf").unwrap();
        assert_eq!(run(&args(&["check", &d.to_string_lossy()]), Tools::default()), 1);
    }

    #[test]
    fn convert_many_files_reports_each_and_fails_the_batch_on_one_error() {
        let d = std::env::temp_dir().join(format!("cyclone-cli-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("a.txt"), d.join("b.txt"));
        std::fs::write(&a, "one").unwrap();
        std::fs::write(&b, "two").unwrap();
        let (a, b) = (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned());
        assert_eq!(run(&args(&["convert", "rtf", &a, &b]), Tools::default()), 0);
        assert!(d.join("a.rtf").exists() && d.join("b.rtf").exists());
        // PNG is not offered for TXT: that file fails, the batch exit code says so.
        assert_eq!(run(&args(&["convert", "png", &a]), Tools::default()), 1);
        assert_eq!(run(&args(&["convert", "nope", &a]), Tools::default()), 2);
        assert_eq!(run(&args(&["convert"]), Tools::default()), 2);
        assert_eq!(run(&args(&["help"]), Tools::default()), 0);
    }
}
