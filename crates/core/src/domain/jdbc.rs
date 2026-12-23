//! JDBC drivers: the catalogue Sonda knows, those the user adds, and the
//! address each one receives.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use ts_rs::TS;

use crate::domain::model::ConnectionConfig;
use crate::domain::sql::split::Dialect;

/// Id of the driver that puts several connections together.
pub const TREVO: &str = "trevo";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum DriverKind {
    /// Host, port and database.
    Server,
    /// A file or folder of this computer.
    File,
    /// Only a whole address says where it is.
    #[default]
    Url,
    /// Other saved connections.
    Joined,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct DriverFile {
    /// `group:artifact:version[:classifier]` in Maven Central.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub maven: Option<String>,
    /// Another address to download it from.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub link: Option<String>,
    /// A file of this computer, in drivers the user added.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub path: Option<String>,
    /// Empty in the files the user points to.
    pub sha256: String,
    pub size: u64,
}

impl DriverFile {
    pub fn address(&self) -> Option<String> {
        if let Some(link) = &self.link {
            return Some(link.clone());
        }
        let maven = self.maven.as_deref()?;
        let p: Vec<&str> = maven.split(':').collect();
        let [group, artifact, version, rest @ ..] = p.as_slice() else {
            return None;
        };
        Some(format!(
            "https://repo1.maven.org/maven2/{}/{artifact}/{version}/{}",
            group.replace('.', "/"),
            jar_name(artifact, version, rest.first().copied())
        ))
    }

    /// Name of the file on this computer.
    pub fn name(&self) -> String {
        let address = self.address().unwrap_or_default();
        let name = address.split(['?', '#']).next().unwrap_or_default();
        let name = name.rsplit('/').next().unwrap_or_default();
        if !self.sha256.is_empty() {
            return name.to_string();
        }
        // Two addresses typed by the user may end in the same file name.
        let sum = hex::encode(Sha256::digest(address.as_bytes()));
        format!("{}-{name}", &sum[..12])
    }
}

fn jar_name(artifact: &str, version: &str, classifier: Option<&str>) -> String {
    match classifier {
        Some(c) => format!("{artifact}-{version}-{c}.jar"),
        None => format!("{artifact}-{version}.jar"),
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct JdbcDriver {
    pub id: String,
    pub name: String,
    pub dialect: Dialect,
    pub kind: DriverKind,
    /// Empty when the JAR itself says which one it is.
    pub class: String,
    /// `{host}`, `{port}`, `{database}` and `{file}` are filled in; what is
    /// between `[` and `]` disappears when its field is empty.
    pub url: String,
    #[ts(optional = nullable)]
    pub port: Option<u16>,
    /// Example of a database name.
    #[ts(optional = nullable)]
    pub database: Option<String>,
    pub files: Vec<DriverFile>,
    /// Added by the user.
    pub custom: bool,
}

/// The version of Trevo that Sonda uses. The installer's build reads the same file.
#[derive(Deserialize)]
struct TrevoRelease {
    version: String,
    sha256: String,
    size: u64,
}

/// The drivers Sonda brings or downloads by itself.
pub fn catalogue() -> Vec<JdbcDriver> {
    let mut list: Vec<JdbcDriver> =
        serde_json::from_str(include_str!("jdbc_drivers.json")).expect("jdbc_drivers.json");
    let trevo: TrevoRelease = serde_json::from_str(include_str!("trevo.json")).expect("trevo.json");
    list.push(JdbcDriver {
        id: TREVO.into(),
        name: "Trevo".into(),
        dialect: Dialect::Ansi,
        kind: DriverKind::Joined,
        class: "io.github.ferrugemdeminas.trevo.TrevoDriver".into(),
        url: "jdbc:trevo:".into(),
        files: vec![DriverFile {
            link: Some(format!(
                "https://github.com/Ferrugem-de-Minas/trevo/releases/download/v{0}/trevo-jdbc-{0}.jar",
                trevo.version
            )),
            sha256: trevo.sha256,
            size: trevo.size,
            ..Default::default()
        }],
        ..Default::default()
    });
    list
}

/// What is wrong with a driver the user is adding.
pub fn check(d: &JdbcDriver) -> Result<(), String> {
    if d.name.trim().is_empty() {
        return Err(crate::i18n::tr("Dê um nome ao driver.", "Give the driver a name.").into());
    }
    if d.files
        .iter()
        .all(|f| f.path.as_deref().unwrap_or("").trim().is_empty() && f.address().is_none())
    {
        return Err(crate::i18n::tr(
            "Escolha o arquivo JAR do driver.",
            "Choose the driver's JAR file.",
        )
        .into());
    }
    if !d.url.trim().starts_with("jdbc:") {
        return Err(crate::i18n::tr(
            "O endereço precisa começar com jdbc:, como jdbc:banco://{host}:{port}/{database}.",
            "The address must start with jdbc:, such as jdbc:database://{host}:{port}/{database}.",
        )
        .into());
    }
    if d.dialect != Dialect::default() && !d.dialect.over_jdbc() {
        return Err(crate::i18n::tr("Dialeto inválido.", "Invalid dialect.").into());
    }
    Ok(())
}

/// Fills in the address format with the fields of the connection.
pub fn fill_url(format: &str, cfg: &ConnectionConfig) -> String {
    let value = |name: &str| -> Option<String> {
        Some(match name {
            "host" => cfg.host.trim().to_string(),
            "port" => cfg.port.map(|p| p.to_string()).unwrap_or_default(),
            "database" => cfg.database.trim().to_string(),
            "file" => cfg.file.clone().unwrap_or_default().trim().to_string(),
            "user" => cfg.user.trim().to_string(),
            _ => return None,
        })
    };
    // Gives the text and whether a field in it was empty.
    let fill = |text: &str| -> (String, bool) {
        let (mut out, mut empty, mut rest) = (String::new(), false, text);
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            rest = &rest[i..];
            let known = rest
                .find('}')
                .and_then(|e| value(&rest[1..e]).map(|v| (e, v)));
            match known {
                Some((e, v)) => {
                    empty |= v.is_empty();
                    out.push_str(&v);
                    rest = &rest[e + 1..];
                }
                None => {
                    out.push('{');
                    rest = &rest[1..];
                }
            }
        }
        out.push_str(rest);
        (out, empty)
    };
    let (mut out, mut rest) = (String::new(), format);
    while let Some(i) = rest.find('[') {
        // `[::1]` is an address, not an optional part.
        let end = rest[i..].find(']').map(|e| i + e);
        match end {
            Some(e) if rest[i..e].contains('{') => {
                out.push_str(&fill(&rest[..i]).0);
                let (part, empty) = fill(&rest[i + 1..e]);
                if !empty {
                    out.push_str(&part);
                }
                rest = &rest[e + 1..];
            }
            _ => {
                out.push_str(&fill(&rest[..=i]).0);
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(&fill(rest).0);
    out
}

/// What each driver needs to hear to log in with Kerberos. PostgreSQL and
/// those that came from it find out from the server.
pub fn kerberos_properties(class: &str) -> &'static [(&'static str, &'static str)] {
    match class {
        "com.microsoft.sqlserver.jdbc.SQLServerDriver" => &[
            ("integratedSecurity", "true"),
            ("authenticationScheme", "JavaKerberos"),
        ],
        "oracle.jdbc.OracleDriver" => &[
            ("oracle.net.authentication_services", "(KERBEROS5)"),
            ("oracle.net.kerberos5_mutual_authentication", "true"),
        ],
        "com.ibm.db2.jcc.DB2Driver" => &[("securityMechanism", "11")],
        "org.apache.hive.jdbc.HiveDriver" | "org.apache.kyuubi.jdbc.KyuubiHiveDriver" => {
            &[("auth", "KERBEROS")]
        }
        "io.trino.jdbc.TrinoDriver" | "com.facebook.presto.jdbc.PrestoDriver" => {
            &[("SSL", "true"), ("KerberosRemoteServiceName", "HTTP")]
        }
        _ => &[],
    }
}

/// Whether a property's value should be kept with the passwords.
pub fn secret_property(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    // `keyStore` and `trustStore` are paths, `keepAlive` isn't a key.
    [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "apikey",
        "api_key",
        "accesskey",
        "privatekey",
        "credential",
        "passphrase",
    ]
    .iter()
    .any(|w| n.contains(w))
}

/// Names Trevo accepts for its databases.
pub fn valid_alias(alias: &str) -> bool {
    let mut chars = alias.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        && !matches!(alias, "trevo" | "information_schema")
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The address Trevo uses for a connection of one of the native databases.
/// Its account goes along; `None` for those reached through JDBC.
pub fn trevo_url(cfg: &ConnectionConfig) -> Option<String> {
    let host = cfg.host.trim();
    let mode = cfg.ssl_mode.as_deref().unwrap_or("prefer");
    let account = match (cfg.user.trim(), cfg.password.as_deref().unwrap_or("")) {
        ("", "") => String::new(),
        (u, "") => format!("{}@", escape(u)),
        (u, p) => format!("{}:{}@", escape(u), escape(p)),
    };
    let port = |d: u16| cfg.port.unwrap_or(d);
    let host = if host.contains(':') && !host.starts_with('[') && !host.contains("//") {
        format!("[{host}]")
    } else if host.is_empty() {
        "localhost".into()
    } else {
        host.to_string()
    };
    let database = cfg.database.trim();
    let certificates = |names: [&str; 3]| -> String {
        let f = cfg.ssl.clone().unwrap_or_default();
        names
            .iter()
            .zip([f.ca, f.cert, f.key])
            .filter(|(_, path)| !path.trim().is_empty())
            .map(|(name, path)| format!("&{name}={}", escape(path.trim())))
            .collect()
    };
    Some(match cfg.driver {
        Dialect::Postgres => format!(
            "postgres://{account}{host}:{}/{}?sslmode={mode}{}",
            port(5432),
            escape(if database.is_empty() {
                "postgres"
            } else {
                database
            }),
            certificates(["sslrootcert", "sslcert", "sslkey"])
        ),
        Dialect::Mysql => {
            let mode = match mode {
                "disable" => "DISABLED",
                "require" => "REQUIRED",
                "verify-ca" => "VERIFY_CA",
                "verify-full" => "VERIFY_IDENTITY",
                _ => "PREFERRED",
            };
            format!(
                "mysql://{account}{host}:{}/{}?ssl-mode={mode}{}",
                port(3306),
                escape(database),
                certificates(["ssl-ca", "ssl-cert", "ssl-key"])
            )
        }
        Dialect::Clickhouse => {
            let (scheme, rest) = match host.split_once("://") {
                Some((s, r)) => (s.to_string(), r.trim_end_matches('/').to_string()),
                None if matches!(mode, "require" | "verify-ca" | "verify-full") => {
                    ("https".into(), host.clone())
                }
                None => ("http".into(), host.clone()),
            };
            let default = if scheme == "https" { 8443 } else { 8123 };
            let place = if rest.contains(':') && !rest.ends_with(']') {
                rest
            } else {
                format!("{rest}:{}", port(default))
            };
            let database = if database.is_empty() {
                "default"
            } else {
                database
            };
            let scheme = if scheme == "https" {
                "https"
            } else {
                "clickhouse"
            };
            format!("{scheme}://{account}{place}/{}", escape(database))
        }
        Dialect::Sqlite => {
            let file = cfg
                .file
                .clone()
                .filter(|f| !f.is_empty())
                .unwrap_or(cfg.database.clone());
            format!("sqlite:{file}")
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> ConnectionConfig {
        ConnectionConfig {
            host: "db.example.com".into(),
            port: Some(1521),
            database: "XE".into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_catalogue_is_complete() {
        let list = catalogue();
        let mut ids: Vec<&str> = list.iter().map(|d| d.id.as_str()).collect();
        ids.sort();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count);
        for d in &list {
            assert!(d.dialect.over_jdbc() || d.id == "postgresql", "{}", d.id);
            assert!(d.url.starts_with("jdbc:"), "{}", d.id);
            assert!(!d.class.is_empty() && !d.files.is_empty(), "{}", d.id);
            for f in &d.files {
                assert!(f.sha256.len() == 64 && f.size > 0, "{}", d.id);
                assert!(f.name().ends_with(".jar"), "{}", f.name());
                assert!(f.address().unwrap().starts_with("https://"));
            }
        }
    }

    #[test]
    fn addresses_are_filled_in() {
        let oracle = "jdbc:oracle:thin:@//{host}[:{port}]/{database}";
        assert_eq!(
            fill_url(oracle, &cfg()),
            "jdbc:oracle:thin:@//db.example.com:1521/XE"
        );
        let mut c = cfg();
        c.port = None;
        assert_eq!(
            fill_url(oracle, &c),
            "jdbc:oracle:thin:@//db.example.com/XE"
        );
        c.database = String::new();
        assert_eq!(
            fill_url(
                "jdbc:sqlserver://{host}[:{port}][;databaseName={database}];encrypt=true",
                &c
            ),
            "jdbc:sqlserver://db.example.com;encrypt=true"
        );
        // What isn't a field stays as it is.
        assert_eq!(
            fill_url("jdbc:x://[::1]:{port}/{other}", &cfg()),
            "jdbc:x://[::1]:1521/{other}"
        );
    }

    #[test]
    fn connections_become_trevo_sources() {
        let mut c = cfg();
        c.user = "ana".into();
        c.password = Some("p@s/${X}".into());
        c.port = Some(5433);
        c.database = "loja".into();
        assert_eq!(
            trevo_url(&c).unwrap(),
            "postgres://ana:p%40s%2F%24%7BX%7D@db.example.com:5433/loja?sslmode=prefer"
        );
        c.driver = Dialect::Mysql;
        c.password = None;
        c.ssl_mode = Some("verify-full".into());
        assert_eq!(
            trevo_url(&c).unwrap(),
            "mysql://ana@db.example.com:5433/loja?ssl-mode=VERIFY_IDENTITY"
        );
        c.driver = Dialect::Clickhouse;
        c.port = None;
        assert_eq!(
            trevo_url(&c).unwrap(),
            "https://ana@db.example.com:8443/loja"
        );
        c.ssl_mode = Some("disable".into());
        assert_eq!(
            trevo_url(&c).unwrap(),
            "clickhouse://ana@db.example.com:8123/loja"
        );
        c.host = "http://10.0.0.1:9000/".into();
        assert_eq!(
            trevo_url(&c).unwrap(),
            "clickhouse://ana@10.0.0.1:9000/loja"
        );
        c.driver = Dialect::Sqlite;
        c.file = Some("/tmp/a b.db".into());
        assert_eq!(trevo_url(&c).unwrap(), "sqlite:/tmp/a b.db");
        c.driver = Dialect::Oracle;
        assert!(trevo_url(&c).is_none());
        assert!(
            valid_alias("vendas_2")
                && !valid_alias("Vendas")
                && !valid_alias("2x")
                && !valid_alias("trevo")
        );
    }

    #[test]
    fn secret_properties_are_recognised() {
        assert!(secret_property("OAuthClientSecret") && secret_property("trustStorePassword"));
        assert!(!secret_property("ApplicationName") && !secret_property("keepAlive"));
    }
}
