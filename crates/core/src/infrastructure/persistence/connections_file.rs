//! The saved connections, in `connections.json`, readable only by this user.

use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::domain::model::ConnectionConfig;

pub struct ConnectionsFile {
    path: PathBuf,
}

impl ConnectionsFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The connections as written, secrets included when the file keeps them.
    pub fn read(&self) -> Vec<ConnectionConfig> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| ConnectionConfig::parse_saved(&s).ok())
            .unwrap_or_default()
    }

    pub fn write(&self, list: &[ConnectionConfig]) -> Result<()> {
        super::replace_file::replace_private_file(&self.path, &serde_json::to_string_pretty(&list)?)
    }
}
