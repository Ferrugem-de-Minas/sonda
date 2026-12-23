//! Saved SQL scripts and favourite objects, kept next to the connections
//! file (DBeaver: the project's Scripts folder and bookmarks).
//!
//! Scripts are plain `.sql` files under `scripts/`, one folder per
//! connection by default, so they can be opened by any editor or put under
//! version control. `scripts/.index.json` remembers which connection a
//! script runs on and which are favourites. Favourite tables, views and
//! routines are in `favorites.json`.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ScriptInfo {
    /// Relative to the scripts folder, with `/` between folders.
    pub path: String,
    /// File name without `.sql`.
    pub name: String,
    /// Folder part of `path`; empty at the top.
    pub folder: String,
    pub conn_id: Option<String>,
    pub favorite: bool,
    /// Milliseconds since 1970.
    #[ts(type = "number")]
    pub modified: u64,
    #[ts(type = "number")]
    pub size: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
struct Meta {
    #[serde(skip_serializing_if = "Option::is_none")]
    conn_id: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    favorite: bool,
}

/// A table, view or routine marked as favourite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Favorite {
    pub conn_id: String,
    pub schema: String,
    pub name: String,
    pub kind: String,
}

pub struct Scripts {
    root: PathBuf,
    favorites: PathBuf,
}

/// A folder or file name from a connection or script name: no slashes or
/// characters Windows refuses, no leading dots, at most 80 characters.
pub fn safe_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if "\\/:*?\"<>|".contains(c) || c.is_control() {
                '-'
            } else {
                c
            }
        })
        .collect();
    let t = cleaned.trim().trim_start_matches('.').trim();
    let t: String = t.chars().take(80).collect();
    if t.is_empty() {
        "Scripts".into()
    } else {
        t
    }
}

impl Scripts {
    /// `dir` is the folder of the connections file.
    pub fn new(dir: &Path) -> Self {
        Self {
            root: dir.join("scripts"),
            favorites: dir.join("favorites.json"),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Turns a relative path from the screen into a file under the scripts
    /// folder, refusing anything that would leave it.
    fn resolve(&self, rel: &str) -> Result<PathBuf> {
        let p = Path::new(rel);
        if rel.is_empty() || p.is_absolute() {
            bail!(
                "{}",
                crate::trf!("Caminho de script inválido", "Invalid script path")
            );
        }
        for c in p.components() {
            match c {
                Component::Normal(_) => {}
                _ => bail!(
                    "{}",
                    crate::trf!("Caminho de script inválido", "Invalid script path")
                ),
            }
        }
        if !rel.to_lowercase().ends_with(".sql") {
            bail!(
                "{}",
                crate::trf!("Scripts são arquivos .sql", "Scripts are .sql files")
            );
        }
        Ok(self.root.join(p))
    }

    fn index_path(&self) -> PathBuf {
        self.root.join(".index.json")
    }

    fn index(&self) -> BTreeMap<String, Meta> {
        std::fs::read_to_string(self.index_path())
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    fn write_index(&self, idx: &BTreeMap<String, Meta>) -> Result<()> {
        std::fs::create_dir_all(&self.root)?;
        let tmp = self.root.join(".index.json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(idx)?)?;
        std::fs::rename(tmp, self.index_path())?;
        Ok(())
    }

    fn info(&self, rel: &str, idx: &BTreeMap<String, Meta>) -> Option<ScriptInfo> {
        let full = self.root.join(rel);
        let md = std::fs::metadata(&full).ok()?;
        let meta = idx.get(rel).cloned().unwrap_or_default();
        let (folder, file) = match rel.rsplit_once('/') {
            Some((f, n)) => (f.to_string(), n),
            None => (String::new(), rel),
        };
        let name = file
            .strip_suffix(".sql")
            .or_else(|| file.strip_suffix(".SQL"))
            .unwrap_or(file)
            .to_string();
        Some(ScriptInfo {
            path: rel.to_string(),
            name,
            folder,
            conn_id: meta.conn_id,
            favorite: meta.favorite,
            modified: md
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as u64)
                .unwrap_or(0),
            size: md.len(),
        })
    }

    /// Every `.sql` file under the scripts folder, newest first.
    pub fn list(&self) -> Result<Vec<ScriptInfo>> {
        let idx = self.index();
        let mut out = Vec::new();
        let mut stack = vec![self.root.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for e in rd.flatten() {
                let p = e.path();
                let name = e.file_name().to_string_lossy().to_string();
                if name.starts_with('.') {
                    continue;
                }
                if p.is_dir() {
                    stack.push(p);
                } else if name.to_lowercase().ends_with(".sql") {
                    let rel = p
                        .strip_prefix(&self.root)
                        .unwrap()
                        .components()
                        .map(|c| c.as_os_str().to_string_lossy().to_string())
                        .collect::<Vec<_>>()
                        .join("/");
                    if let Some(i) = self.info(&rel, &idx) {
                        out.push(i);
                    }
                }
            }
        }
        out.sort_by(|a, b| b.modified.cmp(&a.modified).then(a.path.cmp(&b.path)));
        Ok(out)
    }

    pub fn read(&self, rel: &str) -> Result<String> {
        let p = self.resolve(rel)?;
        std::fs::read_to_string(&p)
            .with_context(|| crate::trf!("Não deu para ler {rel}", "Couldn't read {rel}"))
    }

    /// Writes the text; `conn_id` (when given) becomes the script's connection.
    pub fn save(&self, rel: &str, text: &str, conn_id: Option<&str>) -> Result<ScriptInfo> {
        let p = self.resolve(rel)?;
        if let Some(dir) = p.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = p.with_extension("sql.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &p)?;
        let mut idx = self.index();
        if let Some(c) = conn_id {
            let m = idx.entry(rel.to_string()).or_default();
            if m.conn_id.as_deref() != Some(c) {
                m.conn_id = Some(c.to_string());
                self.write_index(&idx)?;
            }
        }
        self.info(rel, &idx)
            .ok_or_else(|| anyhow!("{}", crate::trf!("Script sumiu", "The script is gone")))
    }

    /// A new empty script in the connection's folder: `Script.sql`, then
    /// `Script-2.sql` and so on.
    /// `project` is the folder that holds the one of the connection, when there is one.
    pub fn create(&self, conn_id: &str, project: &str, folder: &str) -> Result<ScriptInfo> {
        let folder = match project.trim() {
            "" => safe_name(folder),
            p => format!("{}/{}", safe_name(p), safe_name(folder)),
        };
        // Numbered across every folder, so two open tabs never share a name.
        let taken: std::collections::HashSet<String> = self
            .list()?
            .into_iter()
            .map(|s| s.name.to_lowercase())
            .collect();
        for n in 1.. {
            let name = if n == 1 {
                "Script".to_string()
            } else {
                format!("Script-{n}")
            };
            let rel = format!("{folder}/{name}.sql");
            if !taken.contains(&name.to_lowercase()) && !self.resolve(&rel)?.exists() {
                return self.save(&rel, "", Some(conn_id));
            }
        }
        unreachable!()
    }

    /// Renames or moves a script. `to` is a relative path; `.sql` is added.
    pub fn rename(&self, from: &str, to: &str) -> Result<ScriptInfo> {
        let to = if to.to_lowercase().ends_with(".sql") {
            to.to_string()
        } else {
            format!("{to}.sql")
        };
        let to = to.split('/').map(safe_name).collect::<Vec<_>>().join("/");
        let a = self.resolve(from)?;
        let b = self.resolve(&to)?;
        if a == b {
            let idx = self.index();
            return self.info(from, &idx).ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!("Script não encontrado", "Script not found")
                )
            });
        }
        if b.exists() {
            bail!(
                "{}",
                crate::trf!(
                    "Já existe um script com esse nome",
                    "A script with this name already exists"
                )
            );
        }
        if let Some(dir) = b.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::rename(&a, &b)?;
        let mut idx = self.index();
        if let Some(m) = idx.remove(from) {
            idx.insert(to.clone(), m);
            self.write_index(&idx)?;
        }
        self.remove_empty_dirs(&a);
        self.info(&to, &idx).ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!("Script não encontrado", "Script not found")
            )
        })
    }

    pub fn delete(&self, rel: &str) -> Result<()> {
        let p = self.resolve(rel)?;
        if p.exists() {
            std::fs::remove_file(&p)?;
        }
        let mut idx = self.index();
        if idx.remove(rel).is_some() {
            self.write_index(&idx)?;
        }
        self.remove_empty_dirs(&p);
        Ok(())
    }

    /// Removes the folders left empty above a moved or deleted script.
    fn remove_empty_dirs(&self, file: &Path) {
        let mut dir = file.parent();
        while let Some(d) = dir {
            if d == self.root || !d.starts_with(&self.root) {
                break;
            }
            if std::fs::remove_dir(d).is_err() {
                break;
            }
            dir = d.parent();
        }
    }

    pub fn set_meta(
        &self,
        rel: &str,
        favorite: Option<bool>,
        conn_id: Option<&str>,
    ) -> Result<ScriptInfo> {
        self.resolve(rel)?;
        let mut idx = self.index();
        let m = idx.entry(rel.to_string()).or_default();
        if let Some(f) = favorite {
            m.favorite = f;
        }
        if let Some(c) = conn_id {
            m.conn_id = Some(c.to_string());
        }
        self.write_index(&idx)?;
        self.info(rel, &idx).ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!("Script não encontrado", "Script not found")
            )
        })
    }

    // -------------------------------------------------------- favourites

    pub fn favorites(&self) -> Vec<Favorite> {
        std::fs::read_to_string(&self.favorites)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn set_favorite(&self, f: Favorite, on: bool) -> Result<Vec<Favorite>> {
        let mut list = self.favorites();
        list.retain(|x| x != &f);
        if on {
            list.push(f);
        }
        if let Some(dir) = self.favorites.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&self.favorites, serde_json::to_string_pretty(&list)?)?;
        Ok(list)
    }

    /// Drops what belonged to a removed connection: its favourites, and its
    /// link from the scripts (the files stay).
    pub fn forget_connection(&self, conn_id: &str) -> Result<()> {
        let mut favs = self.favorites();
        let before = favs.len();
        favs.retain(|f| f.conn_id != conn_id);
        if favs.len() != before {
            std::fs::write(&self.favorites, serde_json::to_string_pretty(&favs)?)?;
        }
        let mut idx = self.index();
        let mut changed = false;
        for m in idx.values_mut() {
            if m.conn_id.as_deref() == Some(conn_id) {
                m.conn_id = None;
                changed = true;
            }
        }
        if changed {
            self.write_index(&idx)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp() -> PathBuf {
        let d = std::env::temp_dir().join(format!("sonda-scripts-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn scripts_are_created_saved_renamed_and_deleted() {
        let dir = tmp();
        let s = Scripts::new(&dir);
        let a = s.create("c1", "", "Loja: PG/16").unwrap();
        assert_eq!(a.path, "Loja- PG-16/Script.sql");
        assert_eq!(a.conn_id.as_deref(), Some("c1"));
        let b = s.create("c1", "", "Loja: PG/16").unwrap();
        assert_eq!(b.name, "Script-2");
        let other = s.create("c2", "", "Outra").unwrap();
        assert_eq!(
            other.path, "Outra/Script-3.sql",
            "names are unique across folders"
        );
        s.delete(&other.path).unwrap();
        s.save(&a.path, "select 1;", None).unwrap();
        assert_eq!(s.read(&a.path).unwrap(), "select 1;");

        let r = s.rename(&a.path, "Relatórios/vendas do mês").unwrap();
        assert_eq!(r.path, "Relatórios/vendas do mês.sql");
        assert_eq!(
            r.conn_id.as_deref(),
            Some("c1"),
            "the link moves with the file"
        );
        assert!(
            s.rename(&b.path, "Relatórios/vendas do mês").is_err(),
            "no overwrite"
        );

        let f = s.set_meta(&r.path, Some(true), None).unwrap();
        assert!(f.favorite);
        let names: Vec<_> = s.list().unwrap().into_iter().map(|i| i.path).collect();
        assert_eq!(names.len(), 2);

        s.delete(&b.path).unwrap();
        assert!(
            !dir.join("scripts/Loja- PG-16").exists(),
            "empty folder goes"
        );
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn paths_cannot_leave_the_scripts_folder() {
        let s = Scripts::new(&tmp());
        for bad in ["../x.sql", "/etc/passwd.sql", "a/../../b.sql", "a.txt", ""] {
            assert!(s.read(bad).is_err(), "{bad}");
            assert!(s.save(bad, "x", None).is_err(), "{bad}");
        }
    }

    #[test]
    fn favorites_toggle_and_go_with_their_connection() {
        let dir = tmp();
        let s = Scripts::new(&dir);
        let f = |n: &str| Favorite {
            conn_id: "c1".into(),
            schema: "loja".into(),
            name: n.into(),
            kind: "table".into(),
        };
        s.set_favorite(f("clientes"), true).unwrap();
        s.set_favorite(f("pedidos"), true).unwrap();
        assert_eq!(
            s.set_favorite(f("clientes"), false).unwrap(),
            vec![f("pedidos")]
        );
        s.forget_connection("c1").unwrap();
        assert!(s.favorites().is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
