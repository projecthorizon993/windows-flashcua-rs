//! Modern frosted-glass HTML/CSS UI assets (`ui/dialog.html` & `ui/settings.html`).
//!
//! Embedded directly into the binary via `include_str!` so the release executable
//! ships as a single lightweight file with zero external web asset dependencies.

pub const DIALOG_HTML: &str = include_str!("../../ui/dialog.html");
pub const SETTINGS_HTML: &str = include_str!("../../ui/settings.html");
