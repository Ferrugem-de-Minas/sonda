//! The extensions on this computer, one folder each, and which ones are on.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::git::Repo;
use crate::domain::extension::{read, valid_id, Extension};
use crate::domain::git::valid_remote;

const MAX_BYTES: u64 = 50 << 20;
const MAX_FILES: usize = 2000;

pub struct Extensions {
    root: PathBuf,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    enabled: bool,
    source: String,
}

impl Extensions {
    pub fn new(data: &Path) -> Self {
        Self {
            root: data.join("extensions"),
        }
    }

    fn known(&self) -> BTreeMap<String, Known> {
        std::fs::read_to_string(self.root.join("extensions.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default()
    }

    fn write(&self, known: &BTreeMap<String, Known>) -> Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let tmp = self.root.join("extensions.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(known)?)?;
        std::fs::rename(tmp, self.root.join("extensions.json"))?;
        Ok(())
    }

    fn folder(&self, id: &str) -> Result<PathBuf> {
        if !valid_id(id) || !self.root.join(id).is_dir() {
            bail!(
                "{}",
                crate::trf!("Não há a extensão {id}.", "There is no extension {id}.")
            );
        }
        Ok(self.root.join(id))
    }

    fn one(&self, id: &str, known: &BTreeMap<String, Known>) -> Extension {
        let k = known.get(id).cloned().unwrap_or_default();
        let at = self.root.join(id);
        let manifest = std::fs::read_to_string(at.join("extension.json"))
            .map_err(|e| format!("extension.json: {e}"))
            .and_then(|t| read(&t))
            .map(|mut m| {
                // From here on, the files of a driver are where they really are.
                for f in m.drivers.iter_mut().flat_map(|d| d.files.iter_mut()) {
                    if let Some(p) = &f.path {
                        f.path = Some(at.join(p).display().to_string());
                    }
                }
                m
            });
        Extension {
            id: id.into(),
            enabled: k.enabled && manifest.is_ok(),
            source: k.source,
            problem: manifest.as_ref().err().cloned(),
            manifest: manifest.ok(),
        }
    }

    pub fn list(&self) -> Vec<Extension> {
        let known = self.known();
        let mut ids: Vec<String> = std::fs::read_dir(&self.root)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|f| f.path().is_dir())
            .map(|f| f.file_name().to_string_lossy().into_owned())
            .filter(|n| valid_id(n))
            .collect();
        ids.sort();
        ids.iter().map(|id| self.one(id, &known)).collect()
    }

    /// Copies an extension from a folder, or from a Git repository. It arrives turned off,
    /// also when it replaces an older version: the new one may ask for more.
    pub async fn install(&self, source: &str) -> Result<Extension> {
        let source = source.trim();
        std::fs::create_dir_all(&self.root)?;
        let new = self.root.join(format!(".new-{}", uuid::Uuid::new_v4()));
        let done = self.bring(source, &new).await;
        let result = done.and_then(|()| {
            let text = std::fs::read_to_string(new.join("extension.json")).with_context(|| {
                crate::trf!(
                    "Não há um extension.json em {source}",
                    "There is no extension.json in {source}"
                )
            })?;
            let m = read(&text).map_err(|e| anyhow!(e))?;
            if let Some(main) = &m.main {
                if !new.join(main).is_file() {
                    bail!(
                        "{}",
                        crate::trf!("Falta o arquivo {main}.", "The file {main} is missing.")
                    );
                }
            }
            let at = self.root.join(&m.id);
            let old = self.root.join(format!(".old-{}", uuid::Uuid::new_v4()));
            if at.exists() {
                std::fs::rename(&at, &old)?;
            }
            if let Err(e) = std::fs::rename(&new, &at) {
                let _ = std::fs::rename(&old, &at);
                return Err(e.into());
            }
            let _ = std::fs::remove_dir_all(&old);
            let mut known = self.known();
            known.insert(
                m.id.clone(),
                Known {
                    enabled: false,
                    source: source.into(),
                },
            );
            self.write(&known)?;
            Ok(self.one(&m.id, &known))
        });
        let _ = std::fs::remove_dir_all(&new);
        result
    }

    async fn bring(&self, source: &str, to: &Path) -> Result<()> {
        let from = super::expand_home(source);
        if from.is_dir() {
            let (mut files, mut bytes) = (0, 0);
            return copy(&from, to, &mut files, &mut bytes);
        }
        if !valid_remote(source) || !(source.contains("://") || source.contains('@')) {
            bail!(
                "{}",
                crate::trf!(
                    "Não achei {source}. Use uma pasta com o arquivo extension.json ou o endereço de um repositório Git.",
                    "Couldn't find {source}. Use a folder with the file extension.json or the address of a Git repository."
                )
            );
        }
        let cloned = to.with_extension("git");
        let result = match (Repo { at: cloned.clone() }).clone(source).await {
            Ok(()) => copy(&cloned, to, &mut 0, &mut 0),
            Err(e) => Err(e),
        };
        let _ = std::fs::remove_dir_all(&cloned);
        result
    }

    pub fn enable(&self, id: &str, on: bool) -> Result<Extension> {
        self.folder(id)?;
        let mut known = self.known();
        known.entry(id.into()).or_default().enabled = on;
        self.write(&known)?;
        Ok(self.one(id, &known))
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        std::fs::remove_dir_all(self.folder(id)?)?;
        let mut known = self.known();
        known.remove(id);
        self.write(&known)
    }

    /// The JavaScript of an extension that is on.
    pub fn code(&self, id: &str) -> Result<String> {
        let at = self.folder(id)?;
        let e = self.one(id, &self.known());
        let main = e.manifest.filter(|_| e.enabled).and_then(|m| m.main);
        let main = main.ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!(
                    "A extensão {id} está desligada.",
                    "The extension {id} is off."
                )
            )
        })?;
        Ok(std::fs::read_to_string(at.join(main))?)
    }
}

/// Only plain files: a link could bring any file of the computer along.
fn copy(from: &Path, to: &Path, files: &mut usize, bytes: &mut u64) -> Result<()> {
    std::fs::create_dir_all(to)?;
    for f in std::fs::read_dir(from)? {
        let f = f?;
        let (name, kind) = (f.file_name(), f.file_type()?);
        if name.to_string_lossy().starts_with('.') || name == "node_modules" {
            continue;
        }
        if kind.is_dir() {
            copy(&f.path(), &to.join(name), files, bytes)?;
        } else if kind.is_file() {
            *files += 1;
            *bytes += f.metadata()?.len();
            if *files > MAX_FILES || *bytes > MAX_BYTES {
                bail!(
                    "{}",
                    crate::trf!(
                        "A extensão passa de 50 MB ou 2000 arquivos.",
                        "The extension is over 50 MB or 2000 files."
                    )
                );
            }
            std::fs::copy(f.path(), to.join(name))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn from_a_folder_to_the_list() {
        let dir = std::env::temp_dir().join(format!("sonda-ext-{}", uuid::Uuid::new_v4()));
        let from = dir.join("from");
        std::fs::create_dir_all(from.join(".git")).unwrap();
        let manifest = |v: &str| {
            format!(
                r#"{{ "id": "demo", "name": "Demo", "version": "{v}", "sonda": 1, "main": "main.js", "commands": [{{ "id": "go", "title": "Go", "on": "table" }}] }}"#
            )
        };
        std::fs::write(from.join("extension.json"), manifest("1")).unwrap();
        std::fs::write(from.join(".git/x"), "x").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink("/etc/hostname", from.join("link")).unwrap();
        let all = Extensions::new(&dir);
        let source = from.display().to_string();
        assert!(all
            .install(&source)
            .await
            .unwrap_err()
            .to_string()
            .contains("main.js"));
        assert!(all.list().is_empty());

        std::fs::write(from.join("main.js"), "1").unwrap();
        let e = all.install(&source).await.unwrap();
        assert!(!e.enabled && e.problem.is_none());
        let at = dir.join("extensions/demo");
        assert!(!at.join(".git").exists() && !at.join("link").exists());
        assert!(all.code("demo").is_err());
        assert!(all.enable("demo", true).unwrap().enabled);
        assert_eq!(all.code("demo").unwrap(), "1");

        // A new version waits for the person again.
        std::fs::write(from.join("extension.json"), manifest("2")).unwrap();
        let e = all.install(&source).await.unwrap();
        assert!(!e.enabled && e.manifest.unwrap().version == "2");
        assert!(all.install("not here").await.is_err());
        assert!(all.remove("../from").is_err());
        all.remove("demo").unwrap();
        assert!(all.list().is_empty() && from.join("main.js").exists());
        assert_eq!(
            std::fs::read_dir(dir.join("extensions")).unwrap().count(),
            1
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
