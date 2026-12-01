//! Command line mode of the same binary, for testing conversions without Finder:
//!   cyclone targets <file>...          which slices each file offers
//!   cyclone convert <ext> <file>...    convert every file to <ext> (png, pdf, docx, ...)
//!   cyclone check <file>...            open each file with an independent reader; exit 1 if any is damaged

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
    Kind::from_path(Path::new(&format!("x.{}", ext.trim_start_matches('.'))))
}

/// Run a command and return the process exit code: 0 all fine, 1 a conversion failed, 2 bad usage.
pub fn run(args: &[String], tools: Tools) -> i32 {
    match args.first().map(String::as_str) {
        Some("targets") if args.len() > 1 => {
            for file in &args[1..] {
                match Kind::from_path(Path::new(file)) {
                    Some(k) => {
                        let names: Vec<_> = k.targets(tools).iter().map(|t| t.extension()).collect();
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
            let mut code = 0;
            for file in &args[1..] {
                let path = Path::new(file);
                match Kind::from_path(path).ok_or("unsupported file type".to_string()).and_then(|k| crate::verify::verify(path, k)) {
                    Ok(()) => println!("ok    {file}"),
                    Err(e) => {
                        println!("BAD   {file}: {e}");
                        code = 1;
                    }
                }
            }
            code
        }
        other => {
            eprintln!("usage:\n  cyclone targets <file>...\n  cyclone convert <ext> <file>...\n  cyclone check <file>...");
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
        assert_eq!(parse_target("pdf"), Some(Kind::Pdf));
        assert_eq!(parse_target(".DOCX"), Some(Kind::Docx));
        assert_eq!(parse_target("gif"), None);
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
