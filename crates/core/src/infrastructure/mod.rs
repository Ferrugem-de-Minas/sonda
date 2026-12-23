//! Everything that talks to the outside: database drivers, SSH, the
//! keychain, files on disk, export formats and Claude Code.

pub mod claude_code;
pub mod db;
pub mod dbeaver;
pub mod download;
pub mod export;
pub mod import_formats;
pub mod java;
pub mod jdbc_drivers;
pub mod persistence;
pub mod tunnel;
pub mod vault;

/// Starts a program on Windows without a console window (CREATE_NO_WINDOW).
#[cfg(windows)]
pub(crate) const NO_WINDOW: u32 = 0x0800_0000;
