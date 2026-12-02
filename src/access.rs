//! Accessibility permission: Cyclone needs it to see Shift during a drag.

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn AXIsProcessTrusted() -> bool;
}

pub fn is_trusted() -> bool {
    unsafe { AXIsProcessTrusted() }
}

/// Open the Accessibility page of System Settings.
pub fn open_settings() {
    let _ = std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
        .status();
}

/// Menu line that shows the current permission.
pub fn status_line(trusted: bool) -> &'static str {
    if trusted { "Accessibility: allowed" } else { "Accessibility: not allowed (System Settings > Privacy)" }
}

/// What a change of the permission means for the monitor.
#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    /// Same as before: nothing to do.
    None,
    /// Just granted: the old monitor sees no events, so start a new one.
    Granted,
    /// Just revoked: only the menu line changes.
    Revoked,
}

pub fn change(was_trusted: bool, now_trusted: bool) -> Change {
    match (was_trusted, now_trusted) {
        (false, true) => Change::Granted,
        (true, false) => Change::Revoked,
        _ => Change::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_flip_is_a_change() {
        assert_eq!(change(false, true), Change::Granted);
        assert_eq!(change(true, false), Change::Revoked);
        assert_eq!(change(true, true), Change::None);
        assert_eq!(change(false, false), Change::None);
    }

    #[test]
    fn status_line_says_allowed_or_not() {
        assert!(status_line(true).ends_with("allowed"));
        assert!(status_line(false).contains("not allowed"));
    }
}
