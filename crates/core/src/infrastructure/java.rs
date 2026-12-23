//! The Java that runs the JDBC drivers: one already installed, or one that
//! Sonda downloads from Eclipse Temurin when there is none.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use ts_rs::TS;

use super::download::{self, Progress};

/// The bridge is compiled for this version.
const OLDEST: u32 = 11;
/// The version Sonda downloads; the newest drivers ask for it.
const DOWNLOADED: u32 = 21;

/// Name of the download in [`Progress`].
pub const DOWNLOAD: &str = "java";

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct JavaRuntime {
    /// The program that starts it.
    pub path: String,
    pub version: u32,
}

pub struct Java {
    /// Where the downloaded one goes.
    folder: PathBuf,
    found: tokio::sync::Mutex<Option<JavaRuntime>>,
    progress: Progress,
}

fn program(home: &Path) -> PathBuf {
    let name = if cfg!(windows) { "java.exe" } else { "java" };
    // On macOS the archive has the home inside the bundle.
    let bundle = home.join("Contents/Home");
    let home = if bundle.is_dir() {
        bundle
    } else {
        home.to_path_buf()
    };
    home.join("bin").join(name)
}

async fn version(program: &Path) -> Option<u32> {
    let mut command = tokio::process::Command::new(program);
    command
        .args(["-XshowSettings:properties", "-version"])
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(super::NO_WINDOW);
    let run = command.output();
    let out = tokio::time::timeout(std::time::Duration::from_secs(15), run)
        .await
        .ok()?
        .ok()?;
    let text = String::from_utf8_lossy(&out.stderr);
    let line = text
        .lines()
        .find(|l| l.trim().starts_with("java.specification.version"))?;
    // `1.8` is Java 8.
    let v = line.split('=').nth(1)?.trim();
    v.strip_prefix("1.").unwrap_or(v).parse().ok()
}

impl Java {
    pub fn new(folder: PathBuf, progress: Progress) -> Self {
        Self {
            folder,
            found: Default::default(),
            progress,
        }
    }

    /// Every place where Java usually is, best first.
    fn candidates(&self) -> Vec<PathBuf> {
        let mut out = vec![];
        let mut inside = |dir: &Path| {
            let mut homes: Vec<PathBuf> = std::fs::read_dir(dir)
                .map(|d| d.flatten().map(|e| e.path()).collect())
                .unwrap_or_default();
            homes.sort();
            homes.reverse();
            out.extend(homes.iter().map(|h| program(h)));
        };
        inside(&self.folder);
        let home = std::env::var_os("JAVA_HOME").map(PathBuf::from);
        let mut dirs: Vec<PathBuf> = vec![];
        if cfg!(windows) {
            for base in ["ProgramFiles", "ProgramW6432", "LOCALAPPDATA"] {
                let Some(base) = std::env::var_os(base).map(PathBuf::from) else {
                    continue;
                };
                for vendor in [
                    "Java",
                    "Eclipse Adoptium",
                    "Microsoft",
                    "Amazon Corretto",
                    "Zulu",
                    "BellSoft",
                ] {
                    dirs.push(base.join(vendor));
                    dirs.push(base.join("Programs").join(vendor));
                }
            }
        } else if cfg!(target_os = "macos") {
            dirs.push("/Library/Java/JavaVirtualMachines".into());
            dirs.push("/opt/homebrew/opt".into());
        } else {
            dirs.push("/usr/lib/jvm".into());
        }
        for d in &dirs {
            inside(d);
        }
        if let Some(user) = dirs::home_dir() {
            inside(&user.join(".sdkman/candidates/java"));
            inside(&user.join(".jdks"));
        }
        // What the user chose comes before what is just installed.
        let mut first: Vec<PathBuf> = home.iter().map(|h| program(h)).collect();
        first.push(if cfg!(windows) { "java.exe" } else { "java" }.into());
        first.extend(out);
        first
    }

    pub async fn find(&self) -> Option<JavaRuntime> {
        let mut found = self.found.lock().await;
        if let Some(j) = found.as_ref() {
            if !Path::new(&j.path).is_absolute() || Path::new(&j.path).exists() {
                return found.clone();
            }
        }
        *found = None;
        for p in self.candidates() {
            if p.is_absolute() && !p.exists() {
                continue;
            }
            if let Some(v) = version(&p).await.filter(|v| *v >= OLDEST) {
                *found = Some(JavaRuntime {
                    path: p.display().to_string(),
                    version: v,
                });
                break;
            }
        }
        found.clone()
    }

    /// Downloads Temurin's runtime into Sonda's own folder.
    pub async fn install(&self) -> Result<JavaRuntime> {
        let os = match std::env::consts::OS {
            "macos" => "mac",
            other => other,
        };
        let arch = match std::env::consts::ARCH {
            "x86_64" => "x64",
            other => other,
        };
        let list = format!(
            "https://api.adoptium.net/v3/assets/latest/{DOWNLOADED}/hotspot?os={os}&architecture={arch}&image_type=jre&vendor=eclipse"
        );
        let body = download::client()?
            .get(&list)
            .send()
            .await
            .and_then(|r| r.error_for_status())
            .with_context(|| {
                crate::trf!(
                    "Não consegui falar com adoptium.net",
                    "Couldn't reach adoptium.net"
                )
            })?
            .text()
            .await?;
        let body: serde_json::Value = serde_json::from_str(&body)?;
        let package = &body[0]["binary"]["package"];
        let (Some(link), Some(sum), Some(name)) = (
            package["link"].as_str(),
            package["checksum"].as_str(),
            package["name"].as_str(),
        ) else {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "O Temurin não tem Java {DOWNLOADED} para {os} {arch}. Instale um Java {OLDEST} ou mais novo.",
                    "Temurin has no Java {DOWNLOADED} for {os} {arch}. Install Java {OLDEST} or newer."
                )
            ));
        };
        let running = self
            .progress
            .start(DOWNLOAD, package["size"].as_u64().unwrap_or(0));
        let staging = self.folder.join(format!(".{}", uuid::Uuid::new_v4()));
        let result = self.unpack(link, sum, name, &staging, &running).await;
        let _ = std::fs::remove_dir_all(&staging);
        result?;
        *self.found.lock().await = None;
        self.find().await.ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!(
                    "O Java baixado não funcionou neste computador.",
                    "The downloaded Java didn't work on this computer."
                )
            )
        })
    }

    async fn unpack(
        &self,
        link: &str,
        sum: &str,
        name: &str,
        staging: &Path,
        running: &download::Running,
    ) -> Result<()> {
        // The name comes from the network; only its extension matters.
        let zipped = name.ends_with(".zip");
        let archive = staging.join(if zipped { "java.zip" } else { "java.tar.gz" });
        download::fetch(link, &archive, sum, running).await?;
        let out = staging.join("out");
        let (from, to) = (archive.clone(), out.clone());
        tokio::task::spawn_blocking(move || -> Result<()> {
            std::fs::create_dir_all(&to)?;
            let file = std::fs::File::open(&from)?;
            if zipped {
                zip::ZipArchive::new(file)?.extract(&to)?;
            } else {
                tar::Archive::new(flate2::read::GzDecoder::new(file)).unpack(&to)?;
            }
            Ok(())
        })
        .await??;
        let home = std::fs::read_dir(&out)?
            .flatten()
            .map(|e| e.path())
            .find(|p| p.is_dir())
            .context("empty archive")?;
        let target = self.folder.join(home.file_name().context("name")?);
        if target.exists() {
            std::fs::remove_dir_all(&target)?;
        }
        std::fs::rename(home, target)?;
        Ok(())
    }
}
