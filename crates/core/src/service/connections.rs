//! Saved connections, open pools and editor sessions.

use super::*;

impl Service {
    // ------------------------------------------------------------ storage

    pub(super) fn read_file(&self) -> Vec<ConnectionConfig> {
        self.connections.read()
    }

    pub fn load(&self) -> Vec<ConnectionConfig> {
        let mut list = self.read_file();
        self.vault.fill(&mut list);
        list
    }

    pub(super) fn save_all(&self, list: &[ConnectionConfig]) -> Result<()> {
        let mut list = list.to_vec();
        self.vault.strip(&mut list);
        self.connections.write(&list)
    }

    pub(super) fn find(&self, id: &str) -> Result<ConnectionConfig> {
        self.load().into_iter().find(|c| c.id == id).ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!("Conexão não encontrada", "Connection not found")
            )
        })
    }

    pub(super) fn public(c: &ConnectionConfig) -> SavedConnection {
        let filled = |p: &Option<String>| p.as_deref().is_some_and(|p| !p.is_empty());
        let has_password = filled(&c.password);
        let has_ssh_secret = c
            .ssh
            .as_ref()
            .is_some_and(|s| filled(&s.password) || filled(&s.passphrase));
        SavedConnection {
            config: ConnectionConfig {
                password: None,
                ssh: c.ssh.clone().map(|s| SshConfig {
                    password: None,
                    passphrase: None,
                    ..s
                }),
                ..c.clone()
            },
            has_password,
            has_ssh_secret,
        }
    }

    /// Fills in the SSH secrets saved or typed earlier when these are empty.
    pub(super) fn fill_ssh_secrets(
        &self,
        cfg: &mut ConnectionConfig,
        saved: Option<&ConnectionConfig>,
    ) {
        let Some(ssh) = cfg.ssh.as_mut() else { return };
        let typed = self
            .typed_ssh
            .lock()
            .unwrap()
            .get(&cfg.id)
            .cloned()
            .unwrap_or_default();
        let saved = saved.and_then(|c| c.ssh.clone()).unwrap_or_default();
        let empty = |p: &Option<String>| p.as_deref().unwrap_or("").is_empty();
        if empty(&ssh.password) {
            ssh.password = saved.password.filter(|p| !p.is_empty()).or(typed.password);
        }
        if empty(&ssh.passphrase) {
            ssh.passphrase = saved
                .passphrase
                .filter(|p| !p.is_empty())
                .or(typed.passphrase);
        }
    }

    /// Connects, through the SSH tunnel when the connection has one. The
    /// server key seen the first time is saved with the connection, so a
    /// later change is refused.
    pub(super) async fn connect(
        &self,
        cfg: &ConnectionConfig,
    ) -> Result<(Pool, Option<tunnel::Tunnel>)> {
        let ssh = cfg
            .ssh
            .as_ref()
            .filter(|s| !s.host.trim().is_empty() && cfg.driver != Dialect::Sqlite);
        let Some(ssh) = ssh else {
            return Ok((db::connect(cfg).await?, None));
        };
        let tunnel = tunnel::open(ssh, cfg).await?;
        let pool = db::connect(&tunnel::through(cfg, tunnel.local_port)).await?;
        if ssh.host_key.as_deref().unwrap_or("").is_empty() && !tunnel.host_key.is_empty() {
            let mut list = self.load();
            if let Some(saved) = list.iter_mut().find(|c| c.id == cfg.id) {
                if let Some(s) = saved.ssh.as_mut().filter(|s| s.host == ssh.host) {
                    s.host_key = Some(tunnel.host_key.clone());
                    self.save_all(&list)?;
                }
            }
        }
        Ok((pool, Some(tunnel)))
    }

    // ------------------------------------------------------------ pools

    pub(super) async fn pool(&self, id: &str) -> Result<Arc<Open>> {
        if let Some(o) = self.open.lock().await.get(id) {
            return Ok(o.clone());
        }
        Err(anyhow!(
            "{}",
            crate::trf!("A conexão não está aberta", "The connection is not open")
        ))
    }

    pub(super) async fn open(&self, id: &str, password: Option<String>) -> Result<ServerInfo> {
        let mut cfg = self.find(id)?;
        if self.force_read_only {
            cfg.read_only = true;
        }
        if cfg.no_password {
            // Not even one typed earlier: a stale one would be refused.
            cfg.password = None;
        } else if let Some(p) = password.filter(|p| !p.is_empty()) {
            self.typed_passwords
                .lock()
                .unwrap()
                .insert(id.to_string(), p.clone());
            cfg.password = Some(p);
        } else if cfg.password.as_deref().unwrap_or("").is_empty() {
            cfg.password = self.typed_passwords.lock().unwrap().get(id).cloned();
        }
        self.fill_ssh_secrets(&mut cfg, None);
        self.close(id).await;
        let (pool, tunnel) = self.connect(&cfg).await?;
        let info = pool.server_info().await?;
        self.open.lock().await.insert(
            id.to_string(),
            Arc::new(Open {
                pool,
                config: cfg,
                _tunnel: tunnel,
            }),
        );
        Ok(info)
    }

    pub(super) async fn close(&self, id: &str) {
        let prefix = format!("{id}\u{1}");
        self.sessions
            .lock()
            .await
            .retain(|k, _| !k.starts_with(&prefix));
        self.backends
            .lock()
            .unwrap()
            .retain(|k, _| !k.starts_with(&prefix));
        self.session_schema
            .lock()
            .unwrap()
            .retain(|k, _| !k.starts_with(&prefix));
        self.in_transaction
            .lock()
            .unwrap()
            .retain(|k| !k.starts_with(&prefix));
        if let Some(o) = self.open.lock().await.remove(id) {
            // Closing waits for borrowed connections to come back; a query that
            // is still running must not hold up the caller.
            tokio::spawn(async move { o.pool.close().await });
        }
    }

    pub(super) async fn session(&self, id: &str, session: &str) -> Result<Arc<Mutex<Connection>>> {
        let key = format!("{id}\u{1}{session}");
        if let Some(s) = self.sessions.lock().await.get(&key) {
            return Ok(s.clone());
        }
        let open = self.pool(id).await?;
        let mut conn = open.pool.acquire().await?;
        if let Some(b) = conn.backend_id().await {
            self.backends.lock().unwrap().insert(key.clone(), b);
        }
        let s = Arc::new(Mutex::new(conn));
        self.sessions.lock().await.insert(key, s.clone());
        Ok(s)
    }

    // ------------------------------------------------------------ dispatch

    /// Takes care of saving a connection's password as asked.
    pub(super) fn save_connection(&self, mut cfg: ConnectionConfig) -> Result<SavedConnection> {
        let mut list = self.load();
        if cfg.id.is_empty() {
            cfg.id = uuid::Uuid::new_v4().to_string();
        }
        let previous = list.iter().find(|c| c.id == cfg.id).cloned();
        let typed = cfg.password.clone().filter(|p| !p.is_empty());
        if typed.is_some() {
            // A password typed now wins over "no password".
            cfg.no_password = false;
        } else if cfg.no_password {
            // No password at all: forget the saved one and any typed earlier.
            cfg.password = None;
            self.typed_passwords.lock().unwrap().remove(&cfg.id);
        } else {
            // An empty password field keeps the saved one; asking to save the
            // password keeps the one typed earlier in this run.
            cfg.password = previous
                .as_ref()
                .and_then(|p| p.password.clone())
                .filter(|p| !p.is_empty())
                .or_else(|| {
                    cfg.save_password
                        .then(|| self.typed_passwords.lock().unwrap().get(&cfg.id).cloned())
                        .flatten()
                });
        }
        self.fill_ssh_secrets(&mut cfg, previous.as_ref());
        // A key learned for one SSH server says nothing about another.
        let before = previous.as_ref().and_then(|p| p.ssh.as_ref());
        if let Some(ssh) = cfg.ssh.as_mut() {
            if before.is_none_or(|b| b.host != ssh.host || b.port != ssh.port) {
                ssh.host_key = None;
            }
        }
        if !cfg.save_password {
            if let Some(p) = cfg.password.take().filter(|p| !p.is_empty()) {
                self.typed_passwords
                    .lock()
                    .unwrap()
                    .insert(cfg.id.clone(), p);
            }
            if let Some(ssh) = cfg.ssh.as_mut() {
                let secrets = SshSecrets {
                    password: ssh.password.take(),
                    passphrase: ssh.passphrase.take(),
                };
                self.typed_ssh
                    .lock()
                    .unwrap()
                    .insert(cfg.id.clone(), secrets);
            }
        }
        if let Some(i) = list.iter().position(|c| c.id == cfg.id) {
            list[i] = cfg.clone();
        } else {
            list.push(cfg.clone());
        }
        self.save_all(&list)?;
        Ok(Self::public(&cfg))
    }

    pub(super) async fn test_connection(&self, mut cfg: ConnectionConfig) -> Result<ServerInfo> {
        if cfg.no_password {
            cfg.password = None;
        } else if cfg.password.as_deref().unwrap_or("").is_empty() && !cfg.id.is_empty() {
            cfg.password = self
                .find(&cfg.id)
                .ok()
                .and_then(|c| c.password)
                .or_else(|| self.typed_passwords.lock().unwrap().get(&cfg.id).cloned());
        }
        let saved = self.find(&cfg.id).ok();
        self.fill_ssh_secrets(&mut cfg, saved.as_ref());
        let (pool, _tunnel) = self.connect(&cfg).await?;
        let info = pool.server_info().await;
        pool.close().await;
        info
    }

    pub(super) fn forget_session(&self, a: &SessionArg) {
        let key = format!("{}\u{1}{}", a.id, a.session);
        self.backends.lock().unwrap().remove(&key);
        self.session_schema.lock().unwrap().remove(&key);
        self.in_transaction.lock().unwrap().remove(&key);
    }
}
