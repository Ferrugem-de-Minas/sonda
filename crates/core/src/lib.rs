//! Sonda core: drivers, metadata, SQL splitting and export, shared by the
//! desktop app (Tauri) and the web server.

pub mod driver;
pub mod model;
pub mod service;
pub mod split;

pub use service::Service;
