//! Sonda core: drivers, metadata, SQL splitting and export, shared by the
//! desktop app (Tauri) and the web server.

pub mod admin;
pub mod ai;
pub mod compare;
pub mod debug;
pub mod design;
pub mod driver;
pub mod edit;
pub mod er;
pub mod export;
pub mod i18n;
pub mod import_formats;
pub mod mcp;
pub mod model;
pub mod parquet_out;
pub mod scripts;
pub mod search;
pub mod service;
pub mod split;
pub mod tasks;
pub mod transfer;
pub mod tunnel;
pub mod vault;

pub use service::Service;
