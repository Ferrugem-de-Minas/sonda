//! Downloads checked by their SHA-256, with their progress.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;
use std::sync::{Arc, Mutex};

use anyhow::{anyhow, Context, Result};
use sha2::{Digest, Sha256};

/// How much of each running download arrived, by a name the caller picks.
#[derive(Clone, Default)]
pub struct Progress(Arc<Mutex<HashMap<String, (u64, u64)>>>);

impl Progress {
    pub fn get(&self, name: &str) -> Option<(u64, u64)> {
        self.0.lock().unwrap().get(name).copied()
    }

    /// Starts counting `name` towards `total`, until the guard is dropped.
    pub fn start(&self, name: &str, total: u64) -> Running {
        self.0.lock().unwrap().insert(name.into(), (0, total));
        Running {
            progress: self.clone(),
            name: name.into(),
        }
    }
}

pub struct Running {
    progress: Progress,
    name: String,
}

impl Running {
    fn add(&self, bytes: u64) {
        if let Some(p) = self.progress.0.lock().unwrap().get_mut(&self.name) {
            p.0 += bytes;
        }
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.progress.0.lock().unwrap().remove(&self.name);
    }
}

pub fn client() -> Result<reqwest::Client> {
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    Ok(reqwest::Client::builder()
        .user_agent("Sonda")
        .connect_timeout(std::time::Duration::from_secs(20))
        .read_timeout(std::time::Duration::from_secs(60))
        .build()?)
}

/// Saves `address` as `target`. The file only gets its name after its
/// SHA-256 matched, so a file with that name is always whole.
pub async fn fetch(address: &str, target: &Path, sha256: &str, running: &Running) -> Result<()> {
    let dir = target.parent().context("folder")?;
    std::fs::create_dir_all(dir)?;
    let failed = || {
        crate::trf!(
            "Não consegui baixar {address}. Confira a internet ou o proxy",
            "Couldn't download {address}. Check the internet or the proxy"
        )
    };
    let mut response = client()?
        .get(address)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .with_context(failed)?;
    let part = dir.join(format!(".{}.part", uuid::Uuid::new_v4()));
    let _cleanup = Cleanup(&part);
    let mut file = std::fs::File::create(&part)?;
    let mut hash = Sha256::new();
    while let Some(chunk) = response.chunk().await.with_context(failed)? {
        hash.update(&chunk);
        file.write_all(&chunk).with_context(|| {
            crate::trf!(
                "Não consegui gravar em {}",
                "Couldn't write to {}",
                dir.display()
            )
        })?;
        running.add(chunk.len() as u64);
    }
    file.sync_all()?;
    drop(file);
    if !hex::encode(hash.finalize()).eq_ignore_ascii_case(sha256) {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "O arquivo de {address} veio diferente do esperado e foi descartado.",
                "The file from {address} was not the expected one and was discarded."
            )
        ));
    }
    std::fs::rename(&part, target)?;
    Ok(())
}

struct Cleanup<'a>(&'a Path);

impl Drop for Cleanup<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0);
    }
}
