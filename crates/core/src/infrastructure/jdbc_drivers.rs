//! The JDBC drivers on this computer: the catalogue's, downloaded when first
//! used, and those the user adds, listed in `drivers.json`.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};

use super::download::{fetch, Progress};
use crate::domain::jdbc::{catalogue, check, JdbcDriver, TREVO};

/// Trevo as it comes in Sonda's installer.
struct Bundled {
    jar: PathBuf,
    engine: PathBuf,
}

pub struct JdbcDrivers {
    /// The list of drivers the user added.
    list: PathBuf,
    /// The downloaded JARs.
    folder: PathBuf,
    progress: Progress,
    bundled: Option<Bundled>,
    /// One download at a time, so two tabs don't fetch the same file.
    busy: tokio::sync::Mutex<()>,
}

impl JdbcDrivers {
    pub fn new(config: &Path, data: &Path, progress: Progress) -> Self {
        Self {
            list: config.join("drivers.json"),
            folder: data.join("drivers"),
            progress,
            bundled: None,
            busy: Default::default(),
        }
    }

    /// Uses the Trevo in `folder` when it is whole; otherwise it is downloaded
    /// like the other drivers.
    pub fn with_bundled(&mut self, folder: &Path) {
        let bundled = Bundled {
            jar: folder.join("trevo.jar"),
            engine: folder.join(if cfg!(windows) { "trevo.exe" } else { "trevo" }),
        };
        // A relative folder would run a program of wherever Sonda was opened.
        let whole = bundled.jar.is_file() && bundled.engine.is_file();
        if !folder.is_absolute() || !whole {
            return;
        }
        self.bundled = Some(bundled);
        // What older versions of Sonda downloaded is no longer used.
        for old in std::fs::read_dir(&self.folder)
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = old.file_name();
            let name = name.to_string_lossy();
            if name.starts_with("trevo-jdbc-") && name.ends_with(".jar") {
                let _ = std::fs::remove_file(old.path());
            }
        }
    }

    fn bundled(&self, d: &JdbcDriver) -> Option<&Bundled> {
        self.bundled.as_ref().filter(|_| d.id == TREVO)
    }

    /// It came with Sonda: there is nothing to download or remove.
    pub fn comes_with_sonda(&self, d: &JdbcDriver) -> bool {
        self.bundled(d).is_some()
    }

    /// The engine that is already out of the driver's JAR.
    pub fn engine(&self, d: &JdbcDriver) -> Option<&Path> {
        self.bundled(d).map(|b| b.engine.as_path())
    }

    fn added(&self) -> Result<Vec<JdbcDriver>> {
        match std::fs::read_to_string(&self.list) {
            Ok(text) => serde_json::from_str(&text).with_context(|| {
                crate::trf!(
                    "Não consegui ler {}",
                    "Couldn't read {}",
                    self.list.display()
                )
            }),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
            Err(e) => Err(e.into()),
        }
    }

    fn write(&self, list: &[JdbcDriver]) -> Result<()> {
        if let Some(d) = self.list.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = self.list.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(list)?)?;
        std::fs::rename(tmp, &self.list)?;
        Ok(())
    }

    pub fn all(&self) -> Result<Vec<JdbcDriver>> {
        let mut list = catalogue();
        list.extend(self.added()?);
        Ok(list)
    }

    pub fn get(&self, id: &str) -> Result<JdbcDriver> {
        self.all()?.into_iter().find(|d| d.id == id).ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!(
                    "O driver JDBC desta conexão ({id}) não está mais no Sonda. Edite a conexão e escolha outro.",
                    "This connection's JDBC driver ({id}) is no longer in Sonda. Edit the connection and choose another."
                )
            )
        })
    }

    pub fn save(&self, mut d: JdbcDriver) -> Result<JdbcDriver> {
        check(&d).map_err(|e| anyhow!(e))?;
        d.custom = true;
        d.name = d.name.trim().to_string();
        for f in &d.files {
            if let Some(p) = &f.path {
                if !Path::new(p).is_file() {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("Não achei o arquivo {p}.", "The file {p} was not found.")
                    ));
                }
            }
        }
        if catalogue().iter().any(|c| c.id == d.id) {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Os drivers do catálogo não mudam; adicione um seu.",
                    "The catalogue's drivers don't change; add one of your own."
                )
            ));
        }
        let mut list = self.added()?;
        if d.id.is_empty() {
            d.id = uuid::Uuid::new_v4().to_string();
        }
        match list.iter_mut().find(|x| x.id == d.id) {
            Some(old) => *old = d.clone(),
            None => list.push(d.clone()),
        }
        self.write(&list)?;
        Ok(d)
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let mut list = self.added()?;
        // Its own downloads go too; those of the catalogue may serve another.
        for d in list.iter().filter(|d| d.id == id) {
            for (f, p) in d.files.iter().zip(self.paths(d)) {
                if f.path.is_none() && f.sha256.is_empty() && p.is_file() {
                    std::fs::remove_file(p)?;
                }
            }
        }
        list.retain(|d| d.id != id);
        self.write(&list)
    }

    fn paths(&self, d: &JdbcDriver) -> Vec<PathBuf> {
        if let Some(b) = self.bundled(d) {
            return vec![b.jar.clone()];
        }
        d.files
            .iter()
            .map(|f| match &f.path {
                Some(p) => PathBuf::from(p),
                None => self.folder.join(f.name()),
            })
            .collect()
    }

    pub fn installed(&self, d: &JdbcDriver) -> bool {
        self.paths(d).iter().all(|p| p.is_file())
    }

    /// The driver's JARs, downloading those that aren't here yet.
    pub async fn jars(&self, d: &JdbcDriver) -> Result<Vec<PathBuf>> {
        let paths = self.paths(d);
        if self.installed(d) {
            return Ok(paths);
        }
        let _one = self.busy.lock().await;
        let missing: Vec<_> = d
            .files
            .iter()
            .zip(&paths)
            .filter(|(_, p)| !p.is_file())
            .collect();
        let running = self
            .progress
            .start(&d.id, missing.iter().map(|(f, _)| f.size).sum());
        for (f, path) in missing {
            let Some(address) = f.address() else {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "Não achei o arquivo {} do driver {}.",
                        "The file {} of the driver {} was not found.",
                        path.display(),
                        d.name
                    )
                ));
            };
            fetch(&address, path, &f.sha256, &running).await?;
        }
        Ok(paths)
    }

    /// Removes the downloaded JARs of a driver.
    pub fn remove_files(&self, d: &JdbcDriver) -> Result<()> {
        if self.comes_with_sonda(d) {
            return Ok(());
        }
        for (f, p) in d.files.iter().zip(self.paths(d)) {
            if f.path.is_none() && p.is_file() {
                std::fs::remove_file(p)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::jdbc::DriverFile;

    #[test]
    fn the_trevo_of_the_installer_is_used_as_it_is() {
        let dir = std::env::temp_dir().join(format!("sonda-bundled-{}", uuid::Uuid::new_v4()));
        let (data, bundled) = (dir.join("data"), dir.join("bundled"));
        std::fs::create_dir_all(data.join("drivers")).unwrap();
        std::fs::create_dir_all(&bundled).unwrap();
        let old = data.join("drivers/trevo-jdbc-0.4.0.jar");
        let other = data.join("drivers/h2.jar");
        std::fs::write(&old, "x").unwrap();
        std::fs::write(&other, "x").unwrap();
        let mut store = JdbcDrivers::new(&dir, &data, Progress::default());
        let trevo = store.get(TREVO).unwrap();
        // Without the engine it isn't whole, and the download stays the way.
        std::fs::write(bundled.join("trevo.jar"), "x").unwrap();
        store.with_bundled(&bundled);
        assert!(!store.comes_with_sonda(&trevo) && !store.installed(&trevo) && old.is_file());

        let engine = bundled.join(if cfg!(windows) { "trevo.exe" } else { "trevo" });
        std::fs::write(&engine, "x").unwrap();
        store.with_bundled(&bundled);
        assert!(store.comes_with_sonda(&trevo) && store.installed(&trevo));
        assert_eq!(store.engine(&trevo), Some(engine.as_path()));
        assert!(!old.exists() && other.is_file());
        store.remove_files(&trevo).unwrap();
        assert!(store.installed(&trevo));
        assert!(!store.comes_with_sonda(&store.get("oracle").unwrap()));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn added_drivers_are_kept_and_the_catalogue_is_not_touched() {
        let dir = std::env::temp_dir().join(format!("sonda-drivers-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let store = JdbcDrivers::new(&dir, &dir, Progress::default());
        let mut d = JdbcDriver {
            name: "Meu banco".into(),
            url: "jdbc:meu://{host}".into(),
            files: vec![DriverFile {
                path: Some(dir.join("x.jar").display().to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(store.save(d.clone()).is_err(), "the file doesn't exist");
        std::fs::write(dir.join("x.jar"), "x").unwrap();
        let saved = store.save(d.clone()).unwrap();
        assert!(saved.custom && store.installed(&saved));
        assert_eq!(store.get(&saved.id).unwrap().name, "Meu banco");
        d.id = "oracle".into();
        assert!(store.save(d).is_err());
        store.delete(&saved.id).unwrap();
        assert!(store.get(&saved.id).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
