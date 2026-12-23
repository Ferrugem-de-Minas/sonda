//! The Java process that runs the drivers of one connection.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{mpsc, oneshot};

use super::codec;
use crate::domain::model::DbError;

const JAR: &[u8] = include_bytes!("bridge.jar");
const MAIN: &str = "io.github.ferrugemdeminas.sonda.Bridge";

type Reply = Result<Value, DbError>;

#[derive(Default)]
struct Shared {
    waiting: Mutex<HashMap<i64, oneshot::Sender<Reply>>>,
    /// Set when the process ended; new requests fail with it.
    ended: Mutex<Option<String>>,
    /// The last lines the process printed, which explain why it ended.
    printed: Mutex<VecDeque<String>>,
}

pub struct Bridge {
    out: mpsc::UnboundedSender<Vec<u8>>,
    shared: Arc<Shared>,
    next: AtomicI64,
    /// Killed when the bridge is dropped.
    _child: Child,
}

/// Writes the JAR that travels inside Sonda where Java can read it.
fn unpack(folder: &Path) -> Result<PathBuf> {
    use sha2::{Digest, Sha256};
    let name = format!("bridge-{}.jar", &hex::encode(Sha256::digest(JAR))[..16]);
    let path = folder.join(name);
    if std::fs::metadata(&path).is_ok_and(|m| m.len() == JAR.len() as u64) {
        return Ok(path);
    }
    std::fs::create_dir_all(folder)?;
    let part = folder.join(format!(".{}.part", uuid::Uuid::new_v4()));
    std::fs::write(&part, JAR)?;
    if let Err(e) = std::fs::rename(&part, &path) {
        let _ = std::fs::remove_file(&part);
        // Another window may have put it there first.
        if !path.is_file() {
            return Err(e.into());
        }
    }
    Ok(path)
}

impl Bridge {
    pub fn start(java: &str, folder: &Path) -> Result<Self> {
        let jar = unpack(folder)?;
        let mut command = Command::new(java);
        command
            .args([
                "-XX:+UseSerialGC",
                "-Xshare:auto",
                "-Dfile.encoding=UTF-8",
                "-Djava.awt.headless=true",
                // The drivers based on Arrow (Snowflake, Databricks) need it.
                "--add-opens=java.base/java.nio=ALL-UNNAMED",
                "-cp",
            ])
            .arg(&jar)
            .arg(MAIN)
            // Some drivers write logs in the current folder.
            .current_dir(folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        #[cfg(windows)]
        command.creation_flags(crate::infrastructure::NO_WINDOW);
        let mut child = command.spawn().with_context(|| {
            crate::trf!(
                "Não consegui iniciar o Java em {java}",
                "Couldn't start Java at {java}"
            )
        })?;
        let mut stdin = child.stdin.take().context("stdin")?;
        let mut stdout = BufReader::new(child.stdout.take().context("stdout")?);
        let stderr = child.stderr.take().context("stderr")?;
        let shared = Arc::new(Shared::default());

        let (out, mut requests) = mpsc::unbounded_channel::<Vec<u8>>();
        tokio::spawn(async move {
            while let Some(frame) = requests.recv().await {
                if stdin.write_all(&frame).await.is_err() || stdin.flush().await.is_err() {
                    break;
                }
            }
        });
        let log = shared.clone();
        let printing = tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let mut printed = log.printed.lock().unwrap();
                printed.push_back(line);
                if printed.len() > 20 {
                    printed.pop_front();
                }
            }
        });
        let replies = shared.clone();
        tokio::spawn(async move {
            while let Ok(size) = stdout.read_u32().await {
                let mut body = vec![0; size as usize];
                if stdout.read_exact(&mut body).await.is_err() {
                    break;
                }
                let Ok(mut message) = codec::decode(&body) else {
                    break;
                };
                let id = message["id"].as_i64().unwrap_or(0);
                let reply = match message.get("error") {
                    Some(e) => Err(error(e)),
                    None => Ok(message["ok"].take()),
                };
                if let Some(to) = replies.waiting.lock().unwrap().remove(&id) {
                    let _ = to.send(reply);
                }
            }
            let _ = tokio::time::timeout(std::time::Duration::from_secs(1), printing).await;
            let printed: Vec<String> = replies.printed.lock().unwrap().iter().cloned().collect();
            let why = crate::trf!(
                "O processo Java desta conexão terminou. Conecte de novo.\n{}",
                "This connection's Java process ended. Connect again.\n{}",
                printed.join("\n")
            );
            let why = why.trim_end().to_string();
            *replies.ended.lock().unwrap() = Some(why.clone());
            for (_, to) in replies.waiting.lock().unwrap().drain() {
                let _ = to.send(Err(plain(&why)));
            }
        });
        Ok(Self {
            out,
            shared,
            next: AtomicI64::new(1),
            _child: child,
        })
    }

    fn send(&self, op: &str, session: i64, mut args: Value) -> i64 {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        args["id"] = json!(id);
        args["op"] = json!(op);
        args["session"] = json!(session);
        let _ = self.out.send(codec::frame(&args));
        id
    }

    /// Asks and waits for the answer.
    pub async fn call(&self, op: &str, session: i64, args: Value) -> Reply {
        let (to, answer) = oneshot::channel();
        {
            // Both locks, so the process can't end between the check and the
            // registration and leave this waiting forever.
            let ended = self.shared.ended.lock().unwrap();
            if let Some(why) = ended.as_ref() {
                return Err(plain(why));
            }
            let mut waiting = self.shared.waiting.lock().unwrap();
            waiting.insert(self.next.load(Ordering::Relaxed), to);
            self.send(op, session, args);
        }
        answer
            .await
            .unwrap_or_else(|_| Err(plain("the bridge stopped")))
    }

    /// Asks without waiting; what fails doesn't matter.
    pub fn tell(&self, op: &str, session: i64) {
        self.send(op, session, json!({}));
    }
}

fn plain(message: &str) -> DbError {
    DbError {
        message: message.into(),
        ..Default::default()
    }
}

fn error(e: &Value) -> DbError {
    let code = match (e["state"].as_str(), e["code"].as_i64()) {
        (Some(s), _) if !s.is_empty() => Some(s.to_string()),
        (_, Some(n)) if n != 0 => Some(n.to_string()),
        _ => None,
    };
    DbError {
        message: e["message"].as_str().unwrap_or("?").to_string(),
        code,
        ..Default::default()
    }
}
