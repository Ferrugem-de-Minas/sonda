//! The backups made here, in `backups.json` next to the connections file.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::domain::safe_backup::BackupRecord;

const KEEP: usize = 300;

/// A database made to test a backup, that may have been left behind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Leftover {
    pub conn_id: String,
    pub database: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Content {
    backups: Vec<BackupRecord>,
    leftovers: Vec<Leftover>,
}

#[derive(Clone)]
pub struct Backups {
    file: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl Backups {
    pub fn new(dir: &Path) -> Self {
        Self {
            file: dir.join("backups.json"),
            lock: Default::default(),
        }
    }

    fn read(&self) -> Content {
        std::fs::read_to_string(&self.file)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn change(&self, f: impl FnOnce(&mut Content)) -> Result<()> {
        let _one = self.lock.lock().unwrap();
        let mut c = self.read();
        f(&mut c);
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = self.file.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string(&c)?)?;
        std::fs::rename(tmp, &self.file)?;
        Ok(())
    }

    /// The newest first, without the ones whose file is gone.
    pub fn list(&self) -> Vec<BackupRecord> {
        let mut all = self.read().backups;
        all.retain(|b| Path::new(&b.path).exists());
        all.sort_by_key(|b| std::cmp::Reverse(b.at));
        all
    }

    /// Adds a backup, or puts it in the place of the one with its file.
    pub fn save(&self, b: BackupRecord) -> Result<()> {
        self.change(|c| {
            c.backups.retain(|x| x.id != b.id && x.path != b.path);
            c.backups.push(b);
            let extra = c.backups.len().saturating_sub(KEEP);
            c.backups.drain(..extra);
        })
    }

    pub fn leftovers(&self, conn_id: &str) -> Vec<String> {
        let all = self.read().leftovers;
        all.into_iter()
            .filter(|l| l.conn_id == conn_id)
            .map(|l| l.database)
            .collect()
    }

    pub fn remember(&self, l: Leftover) -> Result<()> {
        self.change(|c| c.leftovers.push(l))
    }

    pub fn forget(&self, l: &Leftover) -> Result<()> {
        self.change(|c| c.leftovers.retain(|x| x != l))
    }
}
