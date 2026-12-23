//! Opening connections through JDBC drivers, and the list of drivers.

use super::*;
use crate::domain::jdbc::{
    fill_url, kerberos_properties, trevo_url, valid_alias, DriverKind, JdbcDriver,
};
use crate::infrastructure::db::jdbc::{self, Launch};
use crate::infrastructure::java::{JavaRuntime, DOWNLOAD};

/// What the connection window needs to know about JDBC on this computer.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct JdbcStatus {
    /// The Java that would run the drivers; none means it has to be downloaded.
    pub java: Option<JavaRuntime>,
    pub drivers: Vec<DriverStatus>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DriverStatus {
    #[serde(flatten)]
    pub driver: JdbcDriver,
    /// Its files are on this computer.
    pub installed: bool,
    /// It came with Sonda: there is nothing to download or remove.
    pub bundled: bool,
}

/// How much of a download arrived, in bytes.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub done: u64,
    pub total: u64,
}

/// A setting a driver accepts.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DriverProperty {
    pub name: String,
    pub value: Option<String>,
    pub description: Option<String>,
    pub required: bool,
    pub choices: Option<Vec<String>>,
}

impl Service {
    pub(super) async fn jdbc_status(&self) -> Result<JdbcStatus> {
        let drivers = self
            .drivers
            .all()?
            .into_iter()
            .map(|driver| DriverStatus {
                installed: self.drivers.installed(&driver),
                bundled: self.drivers.comes_with_sonda(&driver),
                driver,
            })
            .collect();
        Ok(JdbcStatus {
            java: self.java.find().await,
            drivers,
        })
    }

    /// The Java to use, downloading one when the computer has none.
    async fn java(&self) -> Result<JavaRuntime> {
        match self.java.find().await {
            Some(j) => Ok(j),
            None => self.java.install().await,
        }
    }

    /// Downloads what a driver needs, Java included.
    pub(super) async fn install_driver(&self, id: &str) -> Result<()> {
        let driver = self.drivers.get(id)?;
        self.java().await?;
        self.drivers.jars(&driver).await?;
        Ok(())
    }

    pub(super) fn download_progress(&self, id: &str) -> Option<DownloadProgress> {
        self.progress
            .get(id)
            .or_else(|| self.progress.get(DOWNLOAD))
            .map(|(done, total)| DownloadProgress { done, total })
    }

    pub(super) async fn driver_classes(&self, jars: &[String]) -> Result<Vec<String>> {
        let java = self.java().await?;
        jdbc::classes(&java.path, &self.data, jars).await
    }

    pub(super) async fn driver_properties(&self, id: &str) -> Result<Vec<DriverProperty>> {
        let driver = self.drivers.get(id)?;
        let java = self.java().await?;
        let jars = self.drivers.jars(&driver).await?;
        let example = ConnectionConfig {
            host: "localhost".into(),
            port: driver.port,
            database: driver.database.clone().unwrap_or_default(),
            ..Default::default()
        };
        let url = fill_url(&driver.url, &example);
        let found = jdbc::properties(&java.path, &self.data, &jars, &driver.class, &url).await?;
        let mut list: Vec<DriverProperty> = serde_json::from_value(found)?;
        // The account has fields of its own.
        list.retain(|p| {
            !matches!(
                p.name.to_lowercase().as_str(),
                "user" | "username" | "password"
            )
        });
        list.sort_by_key(|p| p.name.to_lowercase());
        Ok(list)
    }

    pub(super) async fn connect_jdbc(&self, cfg: &ConnectionConfig) -> Result<(Pool, Vec<Tunnel>)> {
        let config = cfg.jdbc.clone().unwrap_or_default();
        let driver = self.drivers.get(&config.driver)?;
        let mut tunnels = vec![];
        let mut properties = config.properties.clone();
        properties.retain(|_, v| !v.is_empty());
        let url = if driver.kind == DriverKind::Joined {
            for (name, value) in self
                .joined(&config.sources, cfg.read_only, &mut tunnels)
                .await?
            {
                properties.insert(name, value);
            }
            if let Some(engine) = self.drivers.engine(&driver) {
                properties
                    .entry("engine".into())
                    .or_insert(engine.display().to_string());
            }
            driver.url.clone()
        } else {
            let at = self.reach(cfg, &driver, &mut tunnels).await?;
            for (name, value) in [
                ("user", &at.user),
                ("password", at.password.as_ref().unwrap_or(&String::new())),
            ] {
                if !value.is_empty() {
                    properties.insert(name.into(), value.clone());
                }
            }
            address(&at, &driver)
        };
        if driver.class == "org.postgresql.Driver" {
            // The values come as the server writes them.
            properties
                .entry("binaryTransfer".into())
                .or_insert("false".into());
        }
        if let Some(kerberos) = &config.kerberos {
            // PostgreSQL's driver would send the name of the computer's user.
            if let Some(user) = kerberos
                .user()
                .filter(|_| driver.dialect == Dialect::Postgres)
            {
                properties.entry("user".into()).or_insert(user.into());
            }
            for (name, value) in kerberos_properties(&driver.class) {
                properties
                    .entry(name.to_string())
                    .or_insert(value.to_string());
            }
        }
        let launch = Launch {
            java: self.java().await?.path,
            folder: self.data.clone(),
            jars: self.drivers.jars(&driver).await?,
            class: driver.class.clone(),
            url,
            properties,
            kerberos: config.kerberos.clone().map(|k| KerberosConfig {
                keytab: full_path(&k.keytab),
                conf: full_path(&k.conf),
                ..k
            }),
            dialect: driver.dialect,
            product: driver.id.clone(),
            read_only: cfg.read_only,
        };
        // The dialect follows the driver, even if the driver was edited later.
        let cfg = ConnectionConfig {
            driver: driver.dialect,
            ..cfg.clone()
        };
        Ok((db::connect_jdbc(&cfg, launch).await?, tunnels))
    }

    /// The connection as seen from this computer, through its SSH tunnel.
    async fn reach(
        &self,
        cfg: &ConnectionConfig,
        driver: &JdbcDriver,
        tunnels: &mut Vec<Tunnel>,
    ) -> Result<ConnectionConfig> {
        let mut cfg = cfg.clone();
        if driver.kind == DriverKind::File {
            cfg.ssh = None;
            cfg.proxy = None;
        }
        cfg.port = cfg.port.or(driver.port);
        let Some(tunnel) = self.tunnel(&cfg).await? else {
            return Ok(cfg);
        };
        let mut through = tunnel::through(&cfg, tunnel.local_port);
        // An address typed by hand has the server inside it.
        if let Some(url) = through
            .jdbc
            .as_mut()
            .and_then(|j| j.url.as_mut())
            .filter(|u| !u.trim().is_empty())
        {
            let fields = url.contains("{host}") && url.contains("{port}");
            let port = cfg.port.unwrap_or(0);
            let server = format!("{}:{port}", cfg.host.trim());
            if !fields && !cfg.host.trim().is_empty() && url.contains(&server) {
                *url = url.replacen(&server, &format!("127.0.0.1:{}", tunnel.local_port), 1);
            } else if !fields {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "Para usar o túnel SSH ou o proxy com um endereço próprio, preencha o servidor e a porta e escreva {{host}}:{{port}} no endereço.",
                        "To use the SSH tunnel or the proxy with an address of your own, fill in the server and the port and write {{host}}:{{port}} in the address."
                    )
                ));
            }
        }
        tunnels.push(tunnel);
        Ok(through)
    }

    /// The databases of a joined connection, as Trevo's properties.
    async fn joined(
        &self,
        sources: &[JoinedConnection],
        read_only: bool,
        tunnels: &mut Vec<Tunnel>,
    ) -> Result<Vec<(String, String)>> {
        if sources.is_empty() {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Escolha as conexões que quer juntar.",
                    "Choose the connections you want to join."
                )
            ));
        }
        let mut out: Vec<(String, String)> = vec![];
        let mut seen = std::collections::HashSet::new();
        for s in sources {
            if !valid_alias(&s.alias) {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "O apelido \"{}\" não serve: use letras minúsculas, números e _, começando com letra.",
                        "The alias \"{}\" can't be used: use lower case letters, numbers and _, starting with a letter.",
                        s.alias
                    )
                ));
            }
            if !seen.insert(s.alias.as_str()) {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "Há dois bancos com o apelido {}.",
                        "Two databases have the alias {}.",
                        s.alias
                    )
                ));
            }
            let mut cfg = self.find(&s.connection_id).map_err(|_| {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "A conexão de {} foi excluída.",
                        "The connection of {} was deleted.",
                        s.alias
                    )
                )
            })?;
            if cfg.no_password {
                cfg.password = None;
            } else if cfg.password.as_deref().unwrap_or("").is_empty() {
                cfg.password = self.typed_passwords.lock().unwrap().get(&cfg.id).cloned();
            }
            self.fill_ssh_secrets(&mut cfg, None);
            self.fill_jdbc_secrets(&mut cfg, None);
            let missing = cfg.password.is_none()
                && !cfg.no_password
                && !cfg.user.is_empty()
                && cfg.driver != Dialect::Sqlite;
            if missing {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "A senha de {} não está salva. Conecte nela uma vez, ou marque para lembrar a senha.",
                        "The password of {} is not saved. Connect to it once, or choose to remember its password.",
                        cfg.name
                    )
                ));
            }
            let key = |name: &str| format!("source.{}{name}", s.alias);
            // A read-only connection stays that way inside the joined one.
            if s.writable && !read_only && !cfg.read_only {
                out.push((key(".writable"), "true".into()));
            }
            let Some(config) = cfg.jdbc.clone() else {
                let tunnel = self.tunnel(&cfg).await?;
                if let Some(t) = &tunnel {
                    cfg = tunnel::through(&cfg, t.local_port);
                }
                tunnels.extend(tunnel);
                out.push((key(""), trevo_url(&cfg).unwrap_or_default()));
                continue;
            };
            let driver = self.drivers.get(&config.driver)?;
            if driver.kind == DriverKind::Joined {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "{} já junta outras conexões; escolha as conexões dela.",
                        "{} already joins other connections; choose those instead.",
                        cfg.name
                    )
                ));
            }
            let at = self.reach(&cfg, &driver, tunnels).await?;
            let jars = self.drivers.jars(&driver).await?;
            let jars: Vec<String> = jars.iter().map(|p| p.display().to_string()).collect();
            out.push((key(""), address(&at, &driver)));
            out.push((key(".driver"), jars.join(",")));
            if !driver.class.is_empty() {
                out.push((key(".class"), driver.class.clone()));
            }
            if !at.user.is_empty() {
                out.push((key(".user"), at.user.clone()));
            }
            if let Some(p) = at.password.filter(|p| !p.is_empty()) {
                out.push((key(".password"), p));
            }
            for (name, value) in config.properties.iter().filter(|(_, v)| !v.is_empty()) {
                out.push((key(&format!(".properties.{name}")), value.clone()));
            }
        }
        Ok(out)
    }
}

/// The address the driver receives: the one typed, or the driver's format.
fn address(cfg: &ConnectionConfig, driver: &JdbcDriver) -> String {
    let own = cfg
        .jdbc
        .as_ref()
        .and_then(|j| j.url.as_deref())
        .map(str::trim)
        .filter(|u| !u.is_empty());
    fill_url(own.unwrap_or(&driver.url), cfg)
}

fn full_path(path: &str) -> String {
    let path = path.trim();
    if path.is_empty() {
        return String::new();
    }
    let path = crate::infrastructure::expand_home(path);
    path.display().to_string()
}
