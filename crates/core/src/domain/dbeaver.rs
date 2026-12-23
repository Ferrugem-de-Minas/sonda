//! Reading the connections that DBeaver saved, to bring them to Sonda.

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use super::jdbc::JdbcDriver;
use super::model::{
    ConnectionConfig, Environment, JdbcConfig, ProxyConfig, ProxyKind, SshConfig, SshJump, SslFiles,
};
use super::sql::split::Dialect;

/// One connection of DBeaver.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct FoundConnection {
    /// Its id in DBeaver.
    pub id: String,
    pub name: String,
    /// The database, as DBeaver calls it.
    pub database: String,
    pub address: String,
    /// The project it is in, except DBeaver's first one.
    pub project: String,
    pub folder: String,
    pub has_password: bool,
    /// Why it can't be brought.
    pub problem: Option<String>,
    #[serde(skip)]
    pub config: Option<ConnectionConfig>,
}

fn text(v: &Value, key: &str) -> String {
    match &v[key] {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

/// The driver of Sonda for one of DBeaver's: a native dialect or a JDBC id.
fn driver_of(provider: &str, driver: &str, url: &str) -> Option<(Option<Dialect>, &'static str)> {
    let native = |d| Some((Some(d), ""));
    let jdbc = |id| Some((None, id));
    let all = format!("{provider} {driver}").to_lowercase();
    let has = |w: &str| all.contains(w);
    // The most specific first: many of DBeaver's drivers are "generic".
    match () {
        _ if has("redshift") => jdbc("redshift"),
        _ if has("yugabyte") => jdbc("yugabyte"),
        _ if has("opengauss") => jdbc("opengauss"),
        _ if has("kingbase") => jdbc("kingbase"),
        _ if has("postgres") || has("timescale") || has("cockroach") || has("greenplum") => {
            native(Dialect::Postgres)
        }
        _ if has("mysql") || has("maria") || has("singlestore") || has("tidb") => {
            native(Dialect::Mysql)
        }
        _ if has("clickhouse") => native(Dialect::Clickhouse),
        _ if has("sqlite") => native(Dialect::Sqlite),
        _ if has("oracle") => jdbc("oracle"),
        _ if has("sybase") => jdbc("sybase"),
        _ if has("sqlserver") || has("mssql") || has("azure") => jdbc("sqlserver"),
        _ if has("db2") => jdbc("db2"),
        _ if has("snowflake") => jdbc("snowflake"),
        _ if has("bigquery") => jdbc("bigquery"),
        _ if has("databricks") => jdbc("databricks"),
        _ if has("duckdb") => jdbc("duckdb"),
        _ if has("h2") && url.contains(":tcp:") => jdbc("h2-server"),
        _ if has("h2") => jdbc("h2"),
        _ if has("hsql") => jdbc("hsqldb"),
        _ if has("derby") && url.contains("://") => jdbc("derby-server"),
        _ if has("derby") => jdbc("derby"),
        _ if has("firebird") || has("jaybird") => jdbc("firebird"),
        _ if has("informix") => jdbc("informix"),
        _ if has("hana") => jdbc("hana"),
        _ if has("teradata") => jdbc("teradata"),
        _ if has("trino") => jdbc("trino"),
        _ if has("presto") => jdbc("presto"),
        _ if has("spark") || has("kyuubi") => jdbc("spark"),
        _ if has("hive") => jdbc("hive"),
        _ if has("drill") => jdbc("drill"),
        _ if has("vertica") => jdbc("vertica"),
        _ if has("exasol") => jdbc("exasol"),
        _ if has("cubrid") => jdbc("cubrid"),
        _ if has("elastic") => jdbc("elasticsearch"),
        _ if has("opensearch") => jdbc("opensearch"),
        _ if has("spanner") => jdbc("spanner"),
        _ if has("ydb") => jdbc("ydb"),
        _ if has("neo4j") => jdbc("neo4j"),
        _ if has("mongo") => jdbc("mongodb"),
        _ if has("iris") || has("intersystems") => jdbc("iris"),
        _ if has("ucanaccess") || has("access") => jdbc("access"),
        _ if has("csv") => jdbc("csv"),
        _ => None,
    }
}

/// Reads `data-sources.json`, and the passwords when they could be opened.
pub fn read(
    sources: &str,
    credentials: Option<&Value>,
    drivers: &[JdbcDriver],
) -> anyhow::Result<Vec<FoundConnection>> {
    let sources: Value = serde_json::from_str(sources)?;
    let mut out = vec![];
    for (id, c) in sources["connections"].as_object().into_iter().flatten() {
        let conf = &c["configuration"];
        let url = text(conf, "url");
        let (provider, driver) = (text(c, "provider"), text(c, "driver"));
        let host = text(conf, "host");
        let database = text(conf, "database");
        let folder = text(c, "folder").trim_matches('/').to_string();
        let account = credentials.map(|k| &k[id.as_str()]["#connection"]);
        // Older versions keep the user beside the address.
        let user = account
            .map(|a| text(a, "user"))
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| text(conf, "user"));
        let password = account
            .map(|a| text(a, "password"))
            .filter(|p| !p.is_empty());
        let mut found = FoundConnection {
            id: id.clone(),
            name: text(c, "name"),
            database: if provider == "generic" || provider.is_empty() {
                driver.clone()
            } else {
                provider.clone()
            },
            address: if host.is_empty() {
                if database.is_empty() {
                    without_secrets(&url)
                } else {
                    database.clone()
                }
            } else {
                format!("{host}/{database}")
            },
            project: String::new(),
            folder: folder.clone(),
            has_password: password.is_some(),
            problem: None,
            config: None,
        };
        let known = driver_of(&provider, &driver, &url)
            .filter(|(_, id)| id.is_empty() || drivers.iter().any(|d| d.id == *id));
        let Some((native, jdbc_id)) = known else {
            found.problem = Some(crate::trf!(
                "O Sonda ainda não tem o driver {driver}. Adicione o driver e crie a conexão com o mesmo endereço.",
                "Sonda doesn't have the driver {driver} yet. Add the driver and create the connection with the same address."
            ));
            out.push(found);
            continue;
        };
        let jdbc_driver = drivers.iter().find(|d| d.id == jdbc_id);
        let environment = match text(conf, "type").as_str() {
            "prod" => Environment::Production,
            "test" | "qa" | "uat" | "stage" | "staging" => Environment::Test,
            "dev" => Environment::Development,
            _ => Environment::None,
        };
        let mut cfg = ConnectionConfig {
            name: found.name.clone(),
            driver: native
                .or(jdbc_driver.map(|d| d.dialect))
                .unwrap_or(Dialect::Ansi),
            port: text(conf, "port").parse().ok(),
            no_password: false,
            save_password: password.is_some(),
            password,
            ssl_mode: Some("prefer".into()),
            read_only: c["read-only"].as_bool().unwrap_or(false),
            folder,
            environment,
            init_sql: conf["bootstrap"]["initQueries"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(|q| format!("{};", q.trim().trim_end_matches(';')))
                .collect::<Vec<_>>()
                .join("\n"),
            host,
            user,
            ..Default::default()
        };
        let file = match native {
            Some(d) => d == Dialect::Sqlite,
            None => jdbc_driver.is_some_and(|d| d.kind == super::jdbc::DriverKind::File),
        };
        if file {
            cfg.host.clear();
            cfg.port = None;
            cfg.file = Some(database);
        } else {
            cfg.database = database;
        }
        if native == Some(Dialect::Clickhouse) {
            let https = cfg.port == Some(8443) || url.contains("ssl=true");
            cfg.ssl_mode = Some(if https { "verify-full" } else { "disable" }.into());
        }
        cfg.ssh = ssh(&conf["handlers"], credentials.map(|k| &k[id.as_str()]));
        cfg.proxy = proxy(&conf["handlers"], credentials.map(|k| &k[id.as_str()]));
        if native.is_some() {
            cfg.ssl = ssl(&conf["handlers"]);
            // The driver's own word for how much to check, when it was chosen.
            for h in conf["handlers"].as_object().into_iter().flatten() {
                let mode = text(&h.1["properties"], "sslMode");
                if matches!(
                    mode.as_str(),
                    "disable" | "prefer" | "require" | "verify-ca" | "verify-full"
                ) {
                    cfg.ssl_mode = Some(mode);
                }
            }
        }
        if native.is_none() {
            // An address that doesn't come from the fields has to be kept whole.
            let typed = cfg.host.is_empty() && !file && !url.is_empty();
            cfg.jdbc = Some(JdbcConfig {
                driver: jdbc_id.into(),
                url: typed.then(|| url.clone()),
                properties: conf["properties"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    // DBeaver keeps notes of its own among them.
                    .filter(|(k, _)| !k.starts_with('@') && !k.starts_with('#'))
                    .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                    .collect::<BTreeMap<_, _>>(),
                sources: vec![],
                kerberos: None,
            });
        } else if cfg.host.is_empty() && !file {
            if let Some((host, port, database)) = from_url(&url) {
                cfg.host = host;
                cfg.port = port.or(cfg.port);
                cfg.database = database;
            }
        }
        found.config = Some(cfg);
        out.push(found);
    }
    out.sort_by_key(|f| (f.folder.to_lowercase(), f.name.to_lowercase()));
    Ok(out)
}

fn ssh(handlers: &Value, credentials: Option<&Value>) -> Option<SshConfig> {
    let h = &handlers["ssh_tunnel"];
    if !h["enabled"].as_bool().unwrap_or(false) {
        return None;
    }
    let p = &h["properties"];
    let secret = credentials.map(|c| &c["network/ssh_tunnel"]);
    let from = |key: &str| {
        secret
            .map(|s| text(s, key))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| text(p, key))
    };
    let auth = text(p, "authType");
    let password = Some(from("password")).filter(|t| !t.is_empty());
    let key = auth == "PUBLIC_KEY";
    let jump = text(p, "jumpServer0.host");
    let on = p["jumpServer0.enabled"].as_bool().unwrap_or(false)
        || text(p, "jumpServer0.enabled") == "true";
    Some(SshConfig {
        host: text(p, "host"),
        port: text(p, "port").parse().ok(),
        user: from("user"),
        key_file: Some(text(p, "keyPath")).filter(|k| key && !k.is_empty()),
        passphrase: password.clone().filter(|_| key),
        password: password.filter(|_| !key),
        agent: auth == "AGENT",
        host_key: None,
        jump: (on && !jump.is_empty()).then(|| SshJump {
            host: jump,
            port: text(p, "jumpServer0.port").parse().ok(),
            user: text(p, "jumpServer0.name"),
            host_key: None,
        }),
    })
}

fn proxy(handlers: &Value, credentials: Option<&Value>) -> Option<ProxyConfig> {
    let h = &handlers["socks_proxy"];
    if !h["enabled"].as_bool().unwrap_or(false) {
        return None;
    }
    let p = &h["properties"];
    let secret = credentials.map(|c| &c["network/socks_proxy"]);
    let from = |key: &str| secret.map(|s| text(s, key)).filter(|t| !t.is_empty());
    let host = text(p, "socks-host");
    (!host.is_empty()).then(|| ProxyConfig {
        kind: ProxyKind::Socks5,
        host,
        port: text(p, "socks-port").parse().ok(),
        user: from("user").unwrap_or_else(|| text(p, "socks-username")),
        password: from("password"),
    })
}

/// The certificate files, whatever the handler is called in each database.
fn ssl(handlers: &Value) -> Option<SslFiles> {
    let on = handlers
        .as_object()?
        .iter()
        .find(|(name, h)| name.contains("ssl") && h["enabled"].as_bool().unwrap_or(false))?;
    let p = &on.1["properties"];
    let files = SslFiles {
        ca: text(p, "ssl.ca.cert"),
        cert: text(p, "ssl.client.cert"),
        key: text(p, "ssl.client.key"),
    };
    (files != SslFiles::default()).then_some(files)
}

/// Host, port and database of `jdbc:x://host:port/database?…`.
fn from_url(url: &str) -> Option<(String, Option<u16>, String)> {
    let rest = url.split_once("://")?.1;
    let rest = rest.split(['?', ';']).next()?;
    let (server, database) = rest.split_once('/').unwrap_or((rest, ""));
    let server = server.rsplit('@').next()?;
    let (host, port) = match server.rsplit_once(':') {
        Some((h, p)) if p.parse::<u16>().is_ok() => (h, p.parse().ok()),
        _ => (server, None),
    };
    (!host.is_empty()).then(|| (host.to_string(), port, database.to_string()))
}

/// An address without what comes after the server, where a password may be.
fn without_secrets(url: &str) -> String {
    let end = url.find(['?', ';']).unwrap_or(url.len());
    let url = &url[..end];
    match (url.find("//"), url.rfind('@')) {
        (Some(a), Some(b)) if b > a => format!("{}{}", &url[..a + 2], &url[b + 1..]),
        _ => url.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_what_dbeaver_saved() {
        let sources = json!({
            "folders": { "Loja": {} },
            "connections": {
                "a": { "provider": "postgresql", "driver": "postgres-jdbc", "name": "Vendas", "folder": "Loja", "read-only": true,
                    "configuration": { "host": "db.local", "port": "5433", "database": "vendas", "url": "jdbc:postgresql://db.local:5433/vendas", "type": "prod",
                        "bootstrap": { "initQueries": ["set role leitor"] },
                        "handlers": { "ssh_tunnel": { "type": "TUNNEL", "enabled": true, "properties": {
                            "host": "bastion", "port": 2222, "authType": "PUBLIC_KEY", "keyPath": "/k/id",
                            "jumpServer0.enabled": true, "jumpServer0.host": "porta", "jumpServer0.port": 22, "jumpServer0.name": "eu" } },
                            "socks_proxy": { "type": "PROXY", "enabled": true, "properties": { "socks-host": "saida", "socks-port": 1080 } },
                            "postgre_ssl": { "type": "CONFIG", "enabled": true, "properties": { "ssl.ca.cert": "/c/ca.pem", "sslMode": "verify-ca" } } } } },
                "b": { "provider": "sqlserver", "driver": "mssql_jdbc_ms_new", "name": "ERP",
                    "configuration": { "host": "erp", "port": "1433", "database": "erp", "url": "x", "type": "dev",
                        "properties": { "loginTimeout": "5", "@dbeaver-x": "1" } } },
                "c": { "provider": "sqlite", "driver": "sqlite_jdbc", "name": "Arquivo", "configuration": { "database": "/tmp/a.db", "url": "jdbc:sqlite:/tmp/a.db" } },
                "d": { "provider": "generic", "driver": "algum_banco", "name": "Outro", "configuration": { "url": "jdbc:x://u:segredo@h/b?password=segredo" } },
                "e": { "provider": "oracle", "driver": "oracle_thin", "name": "Url", "configuration": { "url": "jdbc:oracle:thin:@//o:1521/X", "configurationType": "URL" } }
            }
        });
        let secrets = json!({ "a": { "#connection": { "user": "ana", "password": "s1" }, "network/ssh_tunnel": { "user": "tunel", "password": "frase" }, "network/socks_proxy": { "user": "p", "password": "s2" } } });
        let list = read(
            &sources.to_string(),
            Some(&secrets),
            &crate::domain::jdbc::catalogue(),
        )
        .unwrap();
        let get = |id: &str| list.iter().find(|f| f.id == id).unwrap();
        let a = get("a").config.as_ref().unwrap();
        assert_eq!(
            (a.driver, a.port, a.user.as_str()),
            (Dialect::Postgres, Some(5433), "ana")
        );
        assert_eq!(a.password.as_deref(), Some("s1"));
        assert!(a.read_only && a.save_password);
        assert_eq!(
            (a.environment, a.folder.as_str()),
            (Environment::Production, "Loja")
        );
        assert_eq!(a.init_sql, "set role leitor;");
        let ssh = a.ssh.as_ref().unwrap();
        assert_eq!(
            (ssh.user.as_str(), ssh.passphrase.as_deref()),
            ("tunel", Some("frase"))
        );
        assert_eq!(ssh.jump.as_ref().unwrap().host, "porta");
        let proxy = a.proxy.as_ref().unwrap();
        assert_eq!(
            (proxy.host.as_str(), proxy.port, proxy.password.as_deref()),
            ("saida", Some(1080), Some("s2"))
        );
        assert_eq!(a.ssl.as_ref().unwrap().ca, "/c/ca.pem");
        assert_eq!(a.ssl_mode.as_deref(), Some("verify-ca"));
        let b = get("b").config.as_ref().unwrap();
        assert_eq!(b.driver, Dialect::Sqlserver);
        let j = b.jdbc.as_ref().unwrap();
        assert_eq!(
            (j.driver.as_str(), j.properties.len(), &j.url),
            ("sqlserver", 1, &None)
        );
        assert_eq!(
            get("c").config.as_ref().unwrap().file.as_deref(),
            Some("/tmp/a.db")
        );
        let d = get("d");
        assert!(d.problem.is_some() && d.config.is_none());
        assert_eq!(d.address, "jdbc:x://h/b");
        let e = get("e").config.as_ref().unwrap();
        assert_eq!(
            e.jdbc.as_ref().unwrap().url.as_deref(),
            Some("jdbc:oracle:thin:@//o:1521/X")
        );
    }
}
