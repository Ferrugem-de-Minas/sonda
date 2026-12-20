//! SSH tunnel: a local port that forwards each connection through an SSH
//! server to the database, as DBeaver's "SSH" tab does.
//!
//! The server's key is checked against ~/.ssh/known_hosts and against the
//! fingerprint saved with the connection the first time it worked, so a
//! server that changes its key (or a machine in the middle) is refused.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use russh::client;
use russh::keys::{HashAlg, PrivateKeyWithHashAlg, PublicKeyOrCertificate};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::domain::model::{ConnectionConfig, SshConfig};
use crate::domain::sql::split::Dialect;

pub struct Tunnel {
    pub local_port: u16,
    /// SHA256 fingerprint of the server key that was accepted.
    pub host_key: String,
    task: JoinHandle<()>,
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.task.abort();
    }
}

struct Checker {
    host: String,
    port: u16,
    expected: Option<String>,
    seen: Arc<std::sync::Mutex<Option<String>>>,
    problem: Arc<std::sync::Mutex<Option<String>>>,
}

impl client::Handler for Checker {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        key: &PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        let PublicKeyOrCertificate::PublicKey { key, .. } = key else {
            *self.problem.lock().unwrap() = Some(
                crate::i18n::tr(
                    "O servidor SSH apresentou um certificado; só chaves comuns são aceitas.",
                    "The SSH server presented a certificate; only regular keys are accepted.",
                )
                .into(),
            );
            return Ok(false);
        };
        let fp = key.fingerprint(HashAlg::Sha256).to_string();
        *self.seen.lock().unwrap() = Some(fp.clone());
        if let Some(expected) = &self.expected {
            if *expected != fp {
                *self.problem.lock().unwrap() = Some(crate::trf!(
                    "A chave do servidor SSH mudou (era {expected}, agora é {fp}). Pode ser uma troca legítima ou alguém no meio do caminho. Se a troca for esperada, apague a chave salva em Editar conexão.", "The SSH server key has changed (it was {expected}, now it is {fp}). It could be a legitimate change or someone in the middle. If the change is expected, delete the saved key in Edit connection."
                ));
                return Ok(false);
            }
        }
        match russh::keys::check_known_hosts(&self.host, self.port, key) {
            Err(russh::keys::Error::KeyChanged { .. }) => {
                *self.problem.lock().unwrap() = Some(crate::trf!(
                    "A chave do servidor SSH não confere com a do seu arquivo known_hosts ({fp}).",
                    "The SSH server key doesn't match the one in your known_hosts file ({fp})."
                ));
                Ok(false)
            }
            _ => Ok(true),
        }
    }
}

/// Where the database is, seen from the SSH server.
pub fn target(cfg: &ConnectionConfig) -> (String, u16) {
    let mut host = cfg.host.trim().to_string();
    let mut port = cfg.port;
    if let Some(rest) = host
        .strip_prefix("http://")
        .or_else(|| host.strip_prefix("https://"))
    {
        let hostport = rest.split('/').next().unwrap_or("").to_string();
        match hostport.rsplit_once(':') {
            Some((h, p)) if !h.ends_with(']') || hostport.starts_with('[') => {
                port = p.parse().ok().or(port);
                host = h.to_string();
            }
            _ => host = hostport,
        }
    }
    let https = cfg.host.starts_with("https://")
        || matches!(
            cfg.ssl_mode.as_deref(),
            Some("require" | "verify-ca" | "verify-full")
        );
    let default = match cfg.driver {
        Dialect::Postgres => 5432,
        Dialect::Mysql => 3306,
        Dialect::Clickhouse if https => 8443,
        Dialect::Clickhouse => 8123,
        Dialect::Sqlite => 0,
    };
    let host = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    (
        if host.is_empty() {
            "localhost".into()
        } else {
            host
        },
        port.unwrap_or(default),
    )
}

/// The same connection, pointed at the tunnel's local port.
pub fn through(cfg: &ConnectionConfig, local_port: u16) -> ConnectionConfig {
    let mut c = cfg.clone();
    if let Some(rest) = cfg.host.strip_prefix("https://") {
        let path = rest.find('/').map(|i| &rest[i..]).unwrap_or("");
        c.host = format!("https://127.0.0.1:{local_port}{path}");
    } else if let Some(rest) = cfg.host.strip_prefix("http://") {
        let path = rest.find('/').map(|i| &rest[i..]).unwrap_or("");
        c.host = format!("http://127.0.0.1:{local_port}{path}");
    } else {
        c.host = "127.0.0.1".into();
    }
    c.port = Some(local_port);
    c
}

pub async fn open(ssh: &SshConfig, cfg: &ConnectionConfig) -> Result<Tunnel> {
    let (db_host, db_port) = target(cfg);
    let ssh_port = ssh.port.unwrap_or(22);
    let config = Arc::new(client::Config {
        keepalive_interval: Some(Duration::from_secs(30)),
        keepalive_max: 4,
        ..Default::default()
    });
    let seen = Arc::new(std::sync::Mutex::new(None));
    let problem = Arc::new(std::sync::Mutex::new(None));
    let checker = Checker {
        host: ssh.host.clone(),
        port: ssh_port,
        expected: ssh.host_key.clone().filter(|k| !k.is_empty()),
        seen: seen.clone(),
        problem: problem.clone(),
    };
    let connect = client::connect(config, (ssh.host.as_str(), ssh_port), checker);
    let mut handle = match tokio::time::timeout(Duration::from_secs(15), connect).await {
        Err(_) => {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "O servidor SSH {}:{ssh_port} não respondeu em 15 segundos.",
                    "The SSH server {}:{ssh_port} didn't respond within 15 seconds.",
                    ssh.host
                )
            ))
        }
        Ok(Err(e)) => {
            if let Some(p) = problem.lock().unwrap().take() {
                return Err(anyhow!(p));
            }
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Não consegui conectar ao SSH {}:{ssh_port}: {e}",
                    "Couldn't connect to SSH {}:{ssh_port}: {e}",
                    ssh.host
                )
            ));
        }
        Ok(Ok(h)) => h,
    };

    let user = if ssh.user.is_empty() {
        cfg.user.clone()
    } else {
        ssh.user.clone()
    };
    let key_file = ssh
        .key_file
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    let ok = if let Some(path) = key_file {
        let path = expand_home(path);
        let key = russh::keys::load_secret_key(
            &path,
            ssh.passphrase.as_deref().filter(|p| !p.is_empty()),
        )
        .map_err(|e| match e {
            russh::keys::Error::KeyIsEncrypted => {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "A chave SSH tem senha; preencha a senha da chave.",
                        "The SSH key has a password; fill in the key password."
                    )
                )
            }
            e => anyhow!(
                "{}",
                crate::trf!(
                    "Não consegui ler a chave SSH {}: {e}",
                    "Couldn't read the SSH key {}: {e}",
                    path.display()
                )
            ),
        })?;
        let hash = handle
            .best_supported_rsa_hash()
            .await
            .ok()
            .flatten()
            .flatten();
        handle
            .authenticate_publickey(&user, PrivateKeyWithHashAlg::new(Arc::new(key), hash))
            .await
            .context(crate::i18n::tr("autenticação SSH", "SSH authentication"))?
            .success()
    } else {
        handle
            .authenticate_password(&user, ssh.password.clone().unwrap_or_default())
            .await
            .context(crate::i18n::tr("autenticação SSH", "SSH authentication"))?
            .success()
    };
    if !ok {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "O servidor SSH recusou o usuário {user} com {}.",
                "The SSH server refused the user {user} with {}.",
                if key_file.is_some() {
                    crate::i18n::tr("essa chave", "this key")
                } else {
                    crate::i18n::tr("essa senha", "this password")
                }
            )
        ));
    }

    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let local_port = listener.local_addr()?.port();
    let handle = Arc::new(handle);
    let task = tokio::spawn(async move {
        while let Ok((mut tcp, peer)) = listener.accept().await {
            let handle = handle.clone();
            let host = db_host.clone();
            tokio::spawn(async move {
                let Ok(ch) = handle
                    .channel_open_direct_tcpip(
                        host,
                        db_port as u32,
                        "127.0.0.1",
                        peer.port() as u32,
                    )
                    .await
                else {
                    return;
                };
                let mut stream = ch.into_stream();
                let _ = tokio::io::copy_bidirectional(&mut tcp, &mut stream).await;
            });
        }
    });
    let host_key = seen.lock().unwrap().clone().unwrap_or_default();
    Ok(Tunnel {
        local_port,
        host_key,
        task,
    })
}

fn expand_home(path: &str) -> std::path::PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => dirs::home_dir()
            .map(|h| h.join(rest))
            .unwrap_or_else(|| rest.into()),
        None => path.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(driver: Dialect, host: &str, port: Option<u16>) -> ConnectionConfig {
        ConnectionConfig {
            driver,
            host: host.into(),
            port,
            ..Default::default()
        }
    }

    #[test]
    fn targets_and_rewrites() {
        assert_eq!(
            target(&cfg(Dialect::Postgres, "db.interno", None)),
            ("db.interno".into(), 5432)
        );
        assert_eq!(
            target(&cfg(Dialect::Mysql, "", Some(3307))),
            ("localhost".into(), 3307)
        );
        assert_eq!(
            target(&cfg(Dialect::Clickhouse, "https://ch.x:9443/", None)),
            ("ch.x".into(), 9443)
        );
        assert_eq!(
            target(&cfg(Dialect::Clickhouse, "https://ch.x", None)),
            ("ch.x".into(), 8443)
        );
        assert_eq!(
            target(&cfg(Dialect::Postgres, "[::1]", Some(1))),
            ("::1".into(), 1)
        );
        let t = through(
            &cfg(Dialect::Clickhouse, "https://ch.x:9443/base", None),
            4000,
        );
        assert_eq!(t.host, "https://127.0.0.1:4000/base");
        let t = through(&cfg(Dialect::Postgres, "db", Some(5432)), 4000);
        assert_eq!((t.host.as_str(), t.port), ("127.0.0.1", Some(4000)));
    }
}
