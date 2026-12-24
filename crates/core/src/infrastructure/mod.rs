//! Everything that talks to the outside: database drivers, SSH, the
//! keychain, files on disk, export formats and Claude Code.

pub mod claude_code;
pub mod db;
pub mod dbeaver;
pub mod download;
pub mod export;
pub mod extensions;
pub mod git;
pub mod import_formats;
pub mod java;
pub mod jdbc_drivers;
pub mod native_backup;
pub mod persistence;
pub mod proxy;
pub mod sheet_file;
pub mod tunnel;
pub mod vault;

/// Starts a program on Windows without a console window (CREATE_NO_WINDOW).
#[cfg(windows)]
pub(crate) const NO_WINDOW: u32 = 0x0800_0000;

/// `~/x` as a path of this user.
pub fn expand_home(path: &str) -> std::path::PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => dirs::home_dir()
            .map(|h| h.join(rest))
            .unwrap_or_else(|| rest.into()),
        None => path.into(),
    }
}
