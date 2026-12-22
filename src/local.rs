//! iCloud can leave a file on disk as an empty placeholder. ImageIO and the sharing service do not fetch it,
//! a plain read does.

use std::path::Path;

/// Read the whole file so it is on this Mac before a system framework opens it.
pub fn ensure_local(path: &Path) -> Result<(), String> {
    let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
    std::fs::File::open(path)
        .and_then(|mut f| std::io::copy(&mut f, &mut std::io::sink()))
        .map(|_| ())
        .map_err(|e| format!("cannot read {name} (if it is in iCloud, check the download): {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_cannot_be_read_is_an_error_that_names_it() {
        let err = ensure_local(Path::new("/nonexistent/photo.png")).unwrap_err();
        assert!(err.contains("photo.png"), "{err}");
    }

    #[test]
    fn a_readable_file_passes() {
        assert!(ensure_local(Path::new("Cargo.toml")).is_ok());
    }
}
