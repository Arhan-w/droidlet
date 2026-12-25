//! Core engine for **droidlet** — an ultra-lightweight, zero-bloat Android
//! emulator runner and developer toolkit written in pure Rust.

pub mod adb;
pub mod apk;
pub mod bench;
pub mod bzimage;
pub mod config;
pub mod devices;
pub mod doctor;
pub mod hypervisor;
pub mod image;
pub mod input;
pub mod instance;
pub mod longmode;
pub mod media;
pub mod setup;
pub mod vmm;

use std::env;
use std::fmt;
use std::io;
use std::path::PathBuf;

/// Unified result type for `droidlet-core`.
pub type Result<T> = std::result::Result<T, Error>;

/// Structured error returned by core operations.
#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    InvalidInput(String),
    NotFound(String),
    AlreadyExists(String),
    Config(String),
    Hypervisor(String),
    Adb(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "I/O error: {e}"),
            Error::InvalidInput(m) => write!(f, "invalid input: {m}"),
            Error::NotFound(m) => write!(f, "not found: {m}"),
            Error::AlreadyExists(m) => write!(f, "already exists: {m}"),
            Error::Config(m) => write!(f, "config error: {m}"),
            Error::Hypervisor(m) => write!(f, "hypervisor error: {m}"),
            Error::Adb(m) => write!(f, "adb error: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(value: io::Error) -> Self {
        Error::Io(value)
    }
}

/// Returns the root data directory used to store instances, keymaps, and cache.
///
/// Honors `DROIDLET_HOME` if set; otherwise uses:
/// - Windows: `%LOCALAPPDATA%\droidlet`
/// - Unix: `$XDG_DATA_HOME/droidlet` or `$HOME/.local/share/droidlet`
pub fn data_dir() -> PathBuf {
    if let Some(custom) = env::var_os("DROIDLET_HOME") {
        if !custom.is_empty() {
            return PathBuf::from(custom);
        }
    }
    #[cfg(windows)]
    {
        if let Some(local) = env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("droidlet");
        }
        if let Some(profile) = env::var_os("USERPROFILE") {
            return PathBuf::from(profile).join(".droidlet");
        }
    }
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("droidlet");
        }
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let Some(xdg) = env::var_os("XDG_DATA_HOME") {
            if !xdg.is_empty() {
                return PathBuf::from(xdg).join("droidlet");
            }
        }
        if let Some(home) = env::var_os("HOME") {
            return PathBuf::from(home).join(".local").join("share").join("droidlet");
        }
    }
    PathBuf::from(".droidlet")
}

/// Formats a byte count in human-readable binary units (B, KiB, MiB, GiB).
pub fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.1} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

/// Escapes a string for inclusion inside a JSON string literal.
pub(crate) fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_bytes_cleanly() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2.0 KiB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MiB");
        assert_eq!(format_bytes(2 * 1024 * 1024 * 1024), "2.00 GiB");
    }

    #[test]
    fn escapes_json_strings() {
        assert_eq!(json_escape("a\"b\\c\n"), "a\\\"b\\\\c\\n");
    }
}
