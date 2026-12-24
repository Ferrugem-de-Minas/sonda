//! Finds and runs the backup programs of PostgreSQL and MySQL.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{anyhow, Result};
use serde::Serialize;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use ts_rs::TS;

use super::persistence::private_file::write_private;
use crate::domain::native_backup::{major, BackupFile};

/// A program found in this computer.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NativeTool {
    pub path: String,
    /// As the program itself tells.
    pub version: String,
    pub major: u32,
    pub mariadb: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum NativeState {
    Running,
    Done,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NativeProgress {
    pub state: NativeState,
    /// What the program is doing now, in its words.
    pub step: String,
    /// The last lines, to find out what went wrong.
    pub log: Vec<String>,
    /// Written to the backup, or read from it.
    #[ts(type = "number")]
    pub bytes: u64,
    /// The whole file, when it is being read.
    #[ts(type = "number | null")]
    pub total: Option<u64>,
    #[ts(type = "number")]
    pub elapsed_ms: u64,
}

struct Shared {
    state: NativeState,
    log: VecDeque<String>,
    read: u64,
    ended: Option<u64>,
}

pub struct NativeJob {
    shared: Arc<Mutex<Shared>>,
    stop: tokio::sync::watch::Sender<bool>,
    started: Instant,
    /// What to measure: the backup being written.
    output: Option<PathBuf>,
    total: Option<u64>,
}

/// Where the programs are installed when they aren't in the PATH.
fn folders(own: Option<&str>) -> Vec<PathBuf> {
    if let Some(own) = own.map(str::trim).filter(|o| !o.is_empty()) {
        return vec![super::expand_home(own)];
    }
    let mut out: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    // Folders with one folder per version: the programs are in `bin`.
    let mut versions: Vec<PathBuf> = [
        "/usr/lib/postgresql",
        "/usr/local/lib/postgresql",
        "/Library/PostgreSQL",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    for base in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Some(base) = std::env::var_os(base).map(PathBuf::from) {
            versions.push(base.join("PostgreSQL"));
            versions.push(base.join("MySQL"));
            versions.push(base);
        }
    }
    for brew in ["/opt/homebrew/opt", "/usr/local/opt"] {
        versions.push(brew.into());
    }
    for folder in versions {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let bin = entry.path().join("bin");
            if bin.is_dir() {
                out.push(bin);
            }
        }
    }
    out.extend(
        [
            "/usr/bin",
            "/usr/local/bin",
            "/usr/local/mysql/bin",
            "/usr/pgsql-18/bin",
            "/usr/pgsql-17/bin",
            "/usr/pgsql-16/bin",
        ]
        .map(PathBuf::from),
    );
    out
}

fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.kill_on_drop(true).stdin(Stdio::null());
    #[cfg(windows)]
    c.creation_flags(super::NO_WINDOW);
    c
}

/// Every version of a program in this computer, the newest first.
pub async fn find(program: &str, own: Option<&str>) -> Vec<NativeTool> {
    let mut seen = std::collections::HashSet::new();
    let mut out = vec![];
    // MariaDB gave its programs names of their own.
    let names: &[&str] = match program {
        "mysqldump" => &["mysqldump", "mariadb-dump"],
        "mysql" => &["mysql", "mariadb"],
        other => &[other],
    };
    for folder in folders(own) {
        for name in names {
            let file = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
            let Ok(real) = file.canonicalize() else {
                continue;
            };
            // Debian's wrapper picks a version by the name it is called by.
            if !real.is_file() || !seen.insert(file.clone()) {
                continue;
            }
            // Time for a slow disk or a program that runs in a container.
            let run = command(&file).arg("--version").output();
            let Ok(Ok(done)) = tokio::time::timeout(std::time::Duration::from_secs(30), run).await
            else {
                continue;
            };
            let version = String::from_utf8_lossy(&done.stdout).trim().to_string();
            let Some(major) = major(&version).filter(|_| done.status.success()) else {
                continue;
            };
            out.push(NativeTool {
                path: file.display().to_string(),
                mariadb: version.to_lowercase().contains("mariadb"),
                version,
                major,
            });
        }
    }
    out.sort_by_key(|t| std::cmp::Reverse(t.major));
    out
}

/// Whether `pg_restore` reads it, or it is an SQL script.
pub fn kind_of(path: &Path) -> Result<BackupFile> {
    if path.is_dir() {
        return match path.join("toc.dat").is_file() {
            true => Ok(BackupFile::Archive),
            false => Err(anyhow!(
                "{}",
                crate::trf!(
                    "Esta pasta não é um backup do pg_dump.",
                    "This folder isn't a pg_dump backup."
                )
            )),
        };
    }
    use std::io::Read;
    let mut head = vec![];
    std::fs::File::open(path)
        .map_err(|e| {
            anyhow!(
                "{}",
                crate::trf!(
                    "Não consegui abrir {}: {e}",
                    "Couldn't open {}: {e}",
                    path.display()
                )
            )
        })?
        .take(262)
        .read_to_end(&mut head)?;
    let tar = head.get(257..262) == Some(b"ustar");
    if head.starts_with(&[0x1f, 0x8b]) {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "O arquivo está comprimido com gzip. Descomprima antes de carregar.",
                "The file is compressed with gzip. Decompress it before loading."
            )
        ));
    }
    Ok(if head.starts_with(b"PGDMP") || tar {
        BackupFile::Archive
    } else {
        BackupFile::Script
    })
}

/// What a `pg_dump` file has, as `pg_restore --list` tells.
pub async fn list_archive(program: &Path, file: &Path) -> Result<String> {
    let done = command(program)
        .arg("--list")
        .arg(file)
        .env("LC_MESSAGES", "C")
        .output()
        .await?;
    match done.status.success() {
        true => Ok(String::from_utf8_lossy(&done.stdout).to_string()),
        false => Err(anyhow!("{}", String::from_utf8_lossy(&done.stderr).trim())),
    }
}

fn size(path: &Path) -> u64 {
    match std::fs::metadata(path) {
        Ok(m) if m.is_dir() => std::fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| Some(e.metadata().ok()?.len()))
            .sum(),
        Ok(m) => m.len(),
        Err(_) => 0,
    }
}

/// How to run a program, and what to follow while it does.
pub struct Run {
    pub program: PathBuf,
    pub arguments: Vec<String>,
    pub environment: Vec<(&'static str, String)>,
    /// Content of MySQL's options file.
    pub options: Option<String>,
    /// Given to the program by its input.
    pub input: Option<PathBuf>,
    /// Where it writes. It must not exist, and goes away if the program fails.
    pub output: Option<PathBuf>,
}

/// Deletes the options file, that has a password, whatever happens.
struct Private(PathBuf);
impl Drop for Private {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn discard(path: &Path) {
    let _ = match path.is_dir() {
        true => std::fs::remove_dir_all(path),
        false => std::fs::remove_file(path),
    };
}

/// Starts it. `guard` lives as long as the program: the tunnel it uses.
pub fn start<G: Send + 'static>(run: Run, guard: G) -> Result<NativeJob> {
    let mut c = command(&run.program);
    let options = match &run.options {
        Some(text) => {
            let file = std::env::temp_dir().join(format!("sonda-{}.cnf", uuid::Uuid::new_v4()));
            write_private(&file, text)?;
            // It has to be the first argument.
            c.arg(format!("--defaults-extra-file={}", file.display()));
            Some(Private(file))
        }
        None => None,
    };
    // Messages in a known language, and nothing from the person's own setup.
    c.args(&run.arguments)
        .env("LC_MESSAGES", "C")
        .env_remove("PGSERVICE")
        .env_remove("PGOPTIONS")
        .envs(run.environment)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if run.input.is_some() {
        c.stdin(Stdio::piped());
    }
    let mut child = c.spawn().map_err(|e| {
        anyhow!(
            "{}",
            crate::trf!(
                "Não consegui rodar {}: {e}",
                "Couldn't run {}: {e}",
                run.program.display()
            )
        )
    })?;
    let shared = Arc::new(Mutex::new(Shared {
        state: NativeState::Running,
        log: VecDeque::new(),
        read: 0,
        ended: None,
    }));
    let started = Instant::now();
    let (stop, mut stopped) = tokio::sync::watch::channel(false);
    let total = run.input.as_deref().map(size);
    let job = NativeJob {
        shared: shared.clone(),
        stop,
        started,
        output: run.output.clone(),
        total,
    };
    let say = |shared: &Arc<Mutex<Shared>>, line: String| {
        let mut s = shared.lock().unwrap();
        if s.log.len() == 200 {
            s.log.pop_front();
        }
        s.log.push_back(line);
    };
    let mut readers = vec![];
    let out = child
        .stdout
        .take()
        .map(|o| Box::new(o) as Box<dyn tokio::io::AsyncRead + Send + Unpin>);
    let err = child
        .stderr
        .take()
        .map(|o| Box::new(o) as Box<dyn tokio::io::AsyncRead + Send + Unpin>);
    for stream in [out, err].into_iter().flatten() {
        let shared = shared.clone();
        readers.push(tokio::spawn(async move {
            let mut lines = BufReader::new(stream).split(b'\n');
            while let Ok(Some(line)) = lines.next_segment().await {
                let line = String::from_utf8_lossy(&line).trim_end().to_string();
                if !line.is_empty() && !line.contains("password on the command line") {
                    say(&shared, line);
                }
            }
        }));
    }
    let feeder = child.stdin.take().zip(run.input).map(|(mut stdin, input)| {
        let shared = shared.clone();
        tokio::spawn(async move {
            let mut file = tokio::fs::File::open(input).await?;
            let mut piece = vec![0; 256 * 1024];
            loop {
                let n = file.read(&mut piece).await?;
                if n == 0 {
                    return stdin.shutdown().await;
                }
                stdin.write_all(&piece[..n]).await?;
                shared.lock().unwrap().read += n as u64;
            }
        })
    });
    let output = run.output;
    tokio::spawn(async move {
        let _guard = guard;
        let _options = options;
        let ended = tokio::select! {
            status = child.wait() => Some(status),
            _ = stopped.wait_for(|s| *s) => None,
        };
        let state = match ended {
            Some(Ok(status)) if status.success() => NativeState::Done,
            Some(_) => NativeState::Failed,
            None => {
                let _ = child.kill().await;
                NativeState::Cancelled
            }
        };
        if let Some(f) = feeder {
            f.abort();
        }
        for r in readers {
            let _ = r.await;
        }
        // Half a backup looks like a whole one.
        if let Some(file) = output.filter(|_| state != NativeState::Done) {
            discard(&file);
        }
        let mut s = shared.lock().unwrap();
        s.state = state;
        s.ended = Some(started.elapsed().as_millis() as u64);
    });
    Ok(job)
}

impl NativeJob {
    pub fn progress(&self) -> NativeProgress {
        let s = self.shared.lock().unwrap();
        NativeProgress {
            state: s.state,
            step: s.log.back().cloned().unwrap_or_default(),
            log: s.log.iter().cloned().collect(),
            bytes: match &self.output {
                Some(file) => size(file),
                None => s.read,
            },
            total: self.total,
            elapsed_ms: s
                .ended
                .unwrap_or_else(|| self.started.elapsed().as_millis() as u64),
        }
    }

    pub fn cancel(&self) {
        let _ = self.stop.send(true);
    }

    pub fn running(&self) -> bool {
        self.shared.lock().unwrap().state == NativeState::Running
    }
}
