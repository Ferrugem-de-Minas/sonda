//! Sonda core, shared by the desktop app (Tauri) and the web server.
//!
//! The layers depend inward only (a test checks it):
//!
//! - [`domain`]: the rules, with no input or output: SQL text, the table
//!   editor's plans, CSV, value types.
//! - [`application`]: what the app does with a database, through the ports in
//!   [`application::ports`]: backups, comparisons, copies, search, the debugger.
//! - [`infrastructure`]: the drivers, SSH tunnels, the keychain, files on
//!   disk, export formats and Claude Code.
//! - [`service`]: the composition root and the single entry point
//!   (`Service::call`) used by the desktop app and the web server; [`mcp`] is
//!   the assistant's read-only database server.

pub mod application;
pub mod domain;
pub mod i18n;
pub mod infrastructure;
pub mod mcp;
pub mod service;

pub use service::Service;
