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
        let has_proxy_secret = c.proxy.as_ref().is_some_and(|p| filled(&p.password));
        SavedConnection {
            config: ConnectionConfig {
                password: None,
                proxy: c.proxy.clone().map(|p| ProxyConfig {
                    password: None,
                    ..p
                }),
                ssh: c.ssh.clone().map(|s| SshConfig {
                    password: None,
                    passphrase: None,
                    ..s
                }),
                jdbc: c.jdbc.clone().map(|mut j| {
                    // The names show which ones are set; the values don't leave.
                    for (name, value) in j.properties.iter_mut() {
                        if crate::domain::jdbc::secret_property(name) {
                            value.clear();
                        }
                    }
                    j
                }),
                ..c.clone()
            },
            has_password,
            has_ssh_secret,
            has_proxy_secret,
        }
    }

    /// Fills in the SSH and proxy secrets saved or typed earlier when these are empty.
    pub(super) fn fill_ssh_secrets(
        &self,
        cfg: &mut ConnectionConfig,
        saved: Option<&ConnectionConfig>,
    ) {
        let typed = self
            .typed_ssh
            .lock()
            .unwrap()
            .get(&cfg.id)
            .cloned()
            .unwrap_or_default();
        let empty = |p: &Option<String>| p.as_deref().unwrap_or("").is_empty();
        if let Some(proxy) = cfg.proxy.as_mut().filter(|p| empty(&p.password)) {
            let saved = saved.and_then(|c| c.proxy.as_ref()?.password.clone());
            proxy.password = saved.filter(|p| !p.is_empty()).or(typed.proxy);
        }
        let Some(ssh) = cfg.ssh.as_mut() else { return };
        let saved = saved.and_then(|c| c.ssh.clone()).unwrap_or_default();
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

    /// The same for the secrets among the settings of a JDBC driver.
    pub(super) fn fill_jdbc_secrets(
        &self,
        cfg: &mut ConnectionConfig,
        saved: Option<&ConnectionConfig>,
    ) {
        let Some(jdbc) = cfg.jdbc.as_mut() else {
            return;
        };
        let typed = self
            .typed_jdbc
            .lock()
            .unwrap()
            .get(&cfg.id)
            .cloned()
            .unwrap_or_default();
        let saved = saved.and_then(|c| c.jdbc.as_ref());
        for (name, value) in jdbc.properties.iter_mut() {
            if value.is_empty() && crate::domain::jdbc::secret_property(name) {
                *value = saved
                    .and_then(|s| s.properties.get(name))
                    .filter(|v| !v.is_empty())
                    .or_else(|| typed.get(name))
                    .cloned()
                    .unwrap_or_default();
            }
        }
    }

    /// Connects, through the SSH tunnel when the connection has one. The
    /// server key seen the first time is saved with the connection, so a
    /// later change is refused.
    pub(super) async fn connect(
        &self,
        cfg: &ConnectionConfig,
    ) -> Result<(Pool, Vec<tunnel::Tunnel>)> {
        if cfg.jdbc.is_some() {
            return self.connect_jdbc(cfg).await;
        }
        let tunnel = self.tunnel(cfg).await?;
        let pool = match &tunnel {
            Some(t) => {
                if cfg.ssl_mode.as_deref() == Some("verify-full") {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!(
                            "Por um túnel ou proxy, o nome no certificado não pode ser conferido. Escolha \"Exigir e verificar a autoridade\" no SSL.",
                            "Through a tunnel or proxy, the name in the certificate can't be checked. Choose \"Require and verify the authority\" under SSL."
                        )
                    ));
                }
                db::connect(&tunnel::through(cfg, t.local_port)).await?
            }
            None => db::connect(cfg).await?,
        };
        Ok((pool, tunnel.into_iter().collect()))
    }

    /// Opens the SSH tunnel or the proxy of a connection that has one.
    pub(super) async fn tunnel(&self, cfg: &ConnectionConfig) -> Result<Option<tunnel::Tunnel>> {
        let ssh = cfg
            .ssh
            .as_ref()
            .filter(|s| !s.host.trim().is_empty() && cfg.driver != Dialect::Sqlite);
        let Some(ssh) = ssh else {
            return match cfg.active_proxy() {
                Some(p) => Ok(Some(tunnel::open_proxy(p, cfg).await?)),
                None => Ok(None),
            };
        };
        let tunnel = tunnel::open(ssh, cfg).await?;
        let unknown = |k: &Option<String>| k.as_deref().unwrap_or("").is_empty();
        let new_jump = ssh.jump.as_ref().is_some_and(|j| unknown(&j.host_key));
        if unknown(&ssh.host_key) && !tunnel.host_key.is_empty() || new_jump {
            let mut list = self.load();
            if let Some(saved) = list.iter_mut().find(|c| c.id == cfg.id) {
                if let Some(s) = saved.ssh.as_mut().filter(|s| s.host == ssh.host) {
                    s.host_key = Some(tunnel.host_key.clone());
                    if let Some(j) = s.jump.as_mut() {
                        j.host_key = tunnel.jump_key.clone();
                    }
                    self.save_all(&list)?;
                }
            }
        }
        Ok(Some(tunnel))
    }

    // ------------------------------------------------------------ DBeaver

    /// The connections DBeaver has on this computer.
    pub(super) fn dbeaver_connections(&self, folder: Option<&str>) -> Result<Vec<FoundConnection>> {
        let drivers = self.drivers.all()?;
        let mut out: Vec<FoundConnection> = vec![];
        for w in crate::infrastructure::dbeaver::workspaces(folder)? {
            for mut f in crate::domain::dbeaver::read(&w.sources, w.credentials.as_ref(), &drivers)?
            {
                f.project = w.project.clone();
                if let Some(cfg) = f.config.as_mut() {
                    cfg.project = w.project.clone();
                }
                if !out.iter().any(|o| o.id == f.id) {
                    out.push(f);
                }
            }
        }
        Ok(out)
    }

    pub(super) fn import_dbeaver(&self, a: &ImportDbeaverArg) -> Result<Vec<SavedConnection>> {
        let found = self.dbeaver_connections(a.folder.as_deref())?;
        let mut out = vec![];
        for f in found.into_iter().filter(|f| a.ids.contains(&f.id)) {
            let Some(mut cfg) = f.config else { continue };
            if !a.passwords {
                cfg.password = None;
                cfg.save_password = false;
                if let Some(ssh) = cfg.ssh.as_mut() {
                    ssh.password = None;
                    ssh.passphrase = None;
                }
                if let Some(proxy) = cfg.proxy.as_mut() {
                    proxy.password = None;
                }
                if let Some(jdbc) = cfg.jdbc.as_mut() {
                    jdbc.properties
                        .retain(|name, _| !crate::domain::jdbc::secret_property(name));
                }
            }
            out.push(self.save_connection(cfg)?);
        }
        Ok(out)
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
        self.fill_jdbc_secrets(&mut cfg, None);
        self.close(id).await;
        let (pool, tunnels) = self.connect(&cfg).await?;
        let info = pool.server_info().await?;
        self.open.lock().await.insert(
            id.to_string(),
            Arc::new(Open {
                pool,
                config: cfg,
                _tunnels: tunnels,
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

    /// Where the connections and everything beside them are kept.
    pub(super) fn data_dir(&self) -> &std::path::Path {
        self.connections
            .path()
            .parent()
            .unwrap_or(std::path::Path::new("."))
    }

    /// The connection of the files kept as tables: a SQLite file only this user can read, made the
    /// first time.
    pub(super) fn sheets_connection(&self, project: &str) -> Result<SavedConnection> {
        let path = std::path::absolute(self.data_dir().join("files.sqlite"))?;
        if !path.exists() {
            write_private(&path, "")?;
        }
        let file = Some(path.display().to_string());
        if let Some(c) = self.load().iter().find(|c| c.file == file) {
            return Ok(Self::public(c));
        }
        self.save_connection(ConnectionConfig {
            name: crate::i18n::tr("Meus arquivos", "My files").into(),
            driver: Dialect::Sqlite,
            file,
            project: project.into(),
            ..Default::default()
        })
    }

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
        self.fill_jdbc_secrets(&mut cfg, previous.as_ref());
        // A key learned for one SSH server says nothing about another.
        let before = previous.as_ref().and_then(|p| p.ssh.as_ref());
        if let Some(ssh) = cfg.ssh.as_mut() {
            if before.is_none_or(|b| b.host != ssh.host || b.port != ssh.port) {
                ssh.host_key = None;
            }
            let old = before.and_then(|b| b.jump.as_ref());
            if let Some(j) = ssh.jump.as_mut() {
                if old.is_none_or(|b| b.host != j.host || b.port != j.port) {
                    j.host_key = None;
                }
            }
        }
        if !cfg.save_password {
            if let Some(p) = cfg.password.take().filter(|p| !p.is_empty()) {
                self.typed_passwords
                    .lock()
                    .unwrap()
                    .insert(cfg.id.clone(), p);
            }
            let mut copy = cfg.clone();
            let secrets = vault::Secrets::take(&mut copy).jdbc;
            if !secrets.is_empty() {
                cfg.jdbc = copy.jdbc;
                self.typed_jdbc
                    .lock()
                    .unwrap()
                    .insert(cfg.id.clone(), secrets);
            }
            if cfg.ssh.is_some() || cfg.proxy.is_some() {
                let ssh = cfg.ssh.as_mut();
                let (password, passphrase) =
                    ssh.map_or((None, None), |s| (s.password.take(), s.passphrase.take()));
                let secrets = SshSecrets {
                    password,
                    passphrase,
                    proxy: cfg.proxy.as_mut().and_then(|p| p.password.take()),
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
        self.fill_jdbc_secrets(&mut cfg, saved.as_ref());
        let (pool, _tunnels) = self.connect(&cfg).await?;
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
