//! On-screen error notices. Uses `osascript`, so no extra crate and no notification entitlement.

use std::path::Path;
use std::process::Command;

use crate::formats::Kind;

/// Longest body shown; a notification cuts longer text anyway and tool errors can be long.
const MAX_BODY: usize = 200;

/// AppleScript that posts a notification. Quotes and backslashes are escaped so a file name cannot break out.
fn script(title: &str, body: &str) -> String {
    let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', " ");
    format!("display notification \"{}\" with title \"{}\"", esc(body), esc(title))
}

/// One line telling the user which file failed and why.
pub fn failure_text(file: &Path, target: Kind, error: &str) -> String {
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let text = format!("{name} to {}: {error}", target.label());
    match text.char_indices().nth(MAX_BODY) {
        Some((i, _)) => format!("{}...", &text[..i]),
        None => text,
    }
}

/// Body for a new file that failed the damage check. The file is kept so the user can still look at it.
pub fn damaged_text(file: &Path, target: Kind, problem: &str) -> String {
    failure_text(file, target, &format!("the new file may be damaged ({problem})"))
}

/// Show a notification. Failure to show it is ignored; the error is on stderr too.
pub fn show(title: &str, body: &str) {
    let _ = Command::new("/usr/bin/osascript").arg("-e").arg(script(title, body)).output();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_escapes_quotes_backslashes_and_newlines() {
        let s = script("T\"x", "a\\b\nc\"d");
        assert_eq!(s, "display notification \"a\\\\b c\\\"d\" with title \"T\\\"x\"");
    }

    #[test]
    fn failure_text_names_file_target_and_error() {
        let t = failure_text(Path::new("/a/b/report.docx"), Kind::Pdf, "boom");
        assert_eq!(t, "report.docx to PDF: boom");
    }

    #[test]
    fn damaged_text_says_may_be_damaged_and_names_the_problem() {
        let t = damaged_text(Path::new("/a/report.pdf"), Kind::Docx, "not a valid zip file");
        assert_eq!(t, "report.pdf to DOCX: the new file may be damaged (not a valid zip file)");
    }

    #[test]
    fn failure_text_is_cut_on_a_char_boundary() {
        let t = failure_text(Path::new("x.txt"), Kind::Pdf, &"é".repeat(500));
        assert!(t.ends_with("...") && t.chars().count() == MAX_BODY + 3);
    }
}
