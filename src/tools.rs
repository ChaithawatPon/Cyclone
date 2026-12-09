//! Optional tools the user installs with brew. Cyclone only looks for them, it never installs anything.

use std::path::PathBuf;

/// Which optional tools exist on this Mac. Slices that need a missing tool are hidden.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tools {
    pub libreoffice: bool,
    pub ffmpeg: bool,
    pub pandoc: bool,
    /// Background removal: built into macOS 14 and newer, nothing to install.
    pub cutout: bool,
}

const DIRS: [&str; 4] =
    ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/Applications/LibreOffice.app/Contents/MacOS"];

impl Tools {
    /// Look in the usual brew and app folders. Run once at launch; restart the app after installing.
    pub fn detect() -> Tools {
        let dirs: Vec<PathBuf> = DIRS.iter().map(PathBuf::from).collect();
        Tools { cutout: crate::cutout::available(), ..Tools::detect_in(&dirs) }
    }

    pub fn detect_in(dirs: &[PathBuf]) -> Tools {
        let has = |name: &str| dirs.iter().any(|d| d.join(name).is_file());
        Tools { libreoffice: has("soffice"), ffmpeg: has("ffmpeg"), pandoc: has("pandoc"), cutout: false }
    }

    /// Full path of an installed tool, for the backends that run it.
    pub fn find(name: &str) -> Option<PathBuf> {
        DIRS.iter().map(|d| PathBuf::from(d).join(name)).find(|p| p.is_file())
    }

    /// (name, brew command) for each tool that was not found.
    pub fn missing(self) -> Vec<(&'static str, &'static str)> {
        let mut out = Vec::new();
        if !self.libreoffice {
            out.push(("LibreOffice", "brew install --cask libreoffice"));
        }
        if !self.ffmpeg {
            out.push(("ffmpeg", "brew install ffmpeg"));
        }
        if !self.pandoc {
            out.push(("pandoc", "brew install pandoc"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir_with(files: &[&str], tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cyclone-tools-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in files {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        d
    }

    #[test]
    fn finds_only_tools_that_exist() {
        let d = dir_with(&["ffmpeg", "soffice"], "some");
        let t = Tools::detect_in(&[d]);
        assert_eq!(t, Tools { libreoffice: true, ffmpeg: true, pandoc: false, cutout: false });
    }

    #[test]
    fn nothing_found_in_empty_dir_and_all_listed_missing() {
        let t = Tools::detect_in(&[dir_with(&[], "none")]);
        assert_eq!(t, Tools::default());
        assert_eq!(t.missing().len(), 3);
    }

    #[test]
    fn found_tool_is_not_listed_missing() {
        let t = Tools { pandoc: true, ..Tools::default() };
        assert!(t.missing().iter().all(|(name, _)| *name != "pandoc"));
    }
}
