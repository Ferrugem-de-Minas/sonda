//! Backups made by the database's own programs (`pg_dump`, `mysqldump`): the
//! arguments of each one, from what the person chose.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::domain::model::ConnectionConfig;
use crate::domain::sql::split::Dialect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum NativeFormat {
    /// PostgreSQL's compressed file, that can be restored in part.
    #[default]
    Custom,
    /// One file per table, written in parallel.
    Directory,
    /// An SQL script.
    Sql,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum NativeContent {
    #[default]
    All,
    Structure,
    Data,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NativeBackupArg {
    /// The connection.
    pub id: String,
    /// Where it goes, in the computer where Sonda runs.
    pub path: String,
    #[serde(default)]
    #[ts(as = "Option<NativeFormat>", optional)]
    pub format: NativeFormat,
    #[serde(default)]
    #[ts(as = "Option<NativeContent>", optional)]
    pub content: NativeContent,
    /// Schemas in PostgreSQL, databases in MySQL. None means all: of the
    /// open database in PostgreSQL, of the server in MySQL.
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub schemas: Vec<String>,
    /// Only these tables, of the one schema chosen.
    #[serde(default)]
    #[ts(as = "Option<Vec<String>>", optional)]
    pub tables: Vec<String>,
    /// Start by dropping what will be created.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub clean: bool,
    /// Leave owners and permissions out, to load it with another user.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub no_owner: bool,
    /// How many tables at the same time.
    #[serde(default)]
    #[ts(as = "Option<u8>", optional)]
    pub jobs: u8,
    /// Folder of the programs, when they aren't in the usual places.
    #[serde(default)]
    pub tools: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NativeRestoreArg {
    pub id: String,
    pub path: String,
    /// The database in MySQL, for files that don't say it.
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub clean: bool,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub no_owner: bool,
    /// All or nothing. PostgreSQL only.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub one_transaction: bool,
    #[serde(default)]
    #[ts(as = "Option<u8>", optional)]
    pub jobs: u8,
    #[serde(default)]
    pub tools: Option<String>,
}

/// What a backup file is, by its beginning.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupFile {
    /// Read by `pg_restore`.
    Archive,
    Script,
}

pub fn dump_program(d: Dialect) -> Option<&'static str> {
    match d {
        Dialect::Postgres => Some("pg_dump"),
        Dialect::Mysql => Some("mysqldump"),
        _ => None,
    }
}

pub fn restore_program(d: Dialect, file: BackupFile) -> Option<&'static str> {
    match (d, file) {
        (Dialect::Postgres, BackupFile::Archive) => Some("pg_restore"),
        (Dialect::Postgres, BackupFile::Script) => Some("psql"),
        (Dialect::Mysql, BackupFile::Script) => Some("mysql"),
        _ => None,
    }
}

/// `pg_dump (PostgreSQL) 16.14 (Ubuntu…)` → 16; `Ver 8.4.13 for Linux` → 8.
pub fn major(version: &str) -> Option<u32> {
    version
        .split(|c: char| c.is_whitespace() || c == '-')
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()) && w.contains('.'))
        .or_else(|| {
            version
                .split_whitespace()
                .find(|w| w.chars().all(|c| c.is_ascii_digit()))
        })?
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// A name as `pg_dump` takes it: unquoted it would be a pattern.
fn exact(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Where the server is, without the password.
fn server(cfg: &ConnectionConfig) -> Vec<String> {
    let port = cfg.port.unwrap_or(match cfg.driver {
        Dialect::Mysql => 3306,
        _ => 5432,
    });
    let mut out = vec![
        format!("--host={}", cfg.host.trim()),
        format!("--port={port}"),
    ];
    if !cfg.user.is_empty() {
        out.push(match cfg.driver {
            Dialect::Mysql => format!("--user={}", cfg.user),
            _ => format!("--username={}", cfg.user),
        });
    }
    out
}

/// The database as libpq reads it: a name with `=` or a URL would be taken
/// for a whole connection string.
fn pg_database(cfg: &ConnectionConfig) -> String {
    let name = match cfg.database.trim() {
        "" => "postgres",
        name => name,
    };
    let quoted = name.replace('\\', "\\\\").replace('\'', "\\'");
    format!("--dbname=dbname='{quoted}'")
}

pub fn dump_arguments(cfg: &ConnectionConfig, a: &NativeBackupArg, mariadb: bool) -> Vec<String> {
    let mut out = server(cfg);
    let mut add = |s: &str| out.push(s.to_string());
    if cfg.driver == Dialect::Mysql {
        // A consistent copy without locking, one row at a time.
        for x in [
            "--single-transaction",
            "--quick",
            "--hex-blob",
            "--routines",
            "--events",
            "--triggers",
            "--verbose",
            "--default-character-set=utf8mb4",
        ] {
            add(x);
        }
        if !mariadb {
            add("--set-gtid-purged=OFF");
            // Would ask for a permission that few users have.
            add("--no-tablespaces");
        }
        match a.content {
            NativeContent::All => {}
            NativeContent::Structure => add("--no-data"),
            NativeContent::Data => add("--no-create-info"),
        }
        if !a.clean {
            add("--skip-add-drop-table");
        }
        add(&format!("--result-file={}", a.path));
        match (a.schemas.as_slice(), a.tables.is_empty()) {
            ([], _) => add("--all-databases"),
            ([one], false) => {
                add("--");
                add(one);
                a.tables.iter().for_each(|t| add(t));
            }
            (many, _) => {
                add("--databases");
                add("--");
                many.iter().for_each(|s| add(s));
            }
        }
        return out;
    }
    add("--no-password");
    add("--verbose");
    add(match a.format {
        NativeFormat::Custom => "--format=custom",
        NativeFormat::Directory => "--format=directory",
        NativeFormat::Sql => "--format=plain",
    });
    if a.format == NativeFormat::Directory && a.jobs > 1 {
        add(&format!("--jobs={}", a.jobs));
    }
    match a.content {
        NativeContent::All => {}
        NativeContent::Structure => add("--schema-only"),
        NativeContent::Data => add("--data-only"),
    }
    // The other formats decide it when they are restored.
    if a.format == NativeFormat::Sql && a.clean && a.content != NativeContent::Data {
        add("--clean");
        add("--if-exists");
    }
    if a.no_owner {
        add("--no-owner");
        add("--no-privileges");
    }
    match (a.schemas.as_slice(), a.tables.is_empty()) {
        ([one], false) => a
            .tables
            .iter()
            .for_each(|t| add(&format!("--table={}.{}", exact(one), exact(t)))),
        (many, _) => many
            .iter()
            .for_each(|s| add(&format!("--schema={}", exact(s)))),
    }
    add(&format!("--file={}", a.path));
    add(&pg_database(cfg));
    out
}

pub fn restore_arguments(
    cfg: &ConnectionConfig,
    a: &NativeRestoreArg,
    file: BackupFile,
) -> Vec<String> {
    let mut out = server(cfg);
    let mut add = |s: &str| out.push(s.to_string());
    if cfg.driver == Dialect::Mysql {
        // The script comes by the input. It can't run programs, where the
        // client is new enough to be told so.
        add("--loose-system-command=OFF");
        add("--default-character-set=utf8mb4");
        let database = a.database.as_deref().unwrap_or("").trim();
        if !database.is_empty() {
            add(&format!("--database={database}"));
        }
        return out;
    }
    add("--no-password");
    match file {
        BackupFile::Archive => {
            add("--verbose");
            add("--exit-on-error");
            if a.clean {
                add("--clean");
                add("--if-exists");
            }
            if a.no_owner {
                add("--no-owner");
                add("--no-privileges");
            }
            if a.one_transaction {
                add("--single-transaction");
            } else if a.jobs > 1 {
                add(&format!("--jobs={}", a.jobs));
            }
            add(&pg_database(cfg));
            add("--");
            add(&a.path);
        }
        BackupFile::Script => {
            add("--no-psqlrc");
            add("--quiet");
            add("--set=ON_ERROR_STOP=1");
            if a.one_transaction {
                add("--single-transaction");
            }
            add(&format!("--file={}", a.path));
            add(&pg_database(cfg));
        }
    }
    out
}

/// What the programs read from the environment.
pub fn environment(cfg: &ConnectionConfig) -> Vec<(&'static str, String)> {
    if cfg.driver != Dialect::Postgres {
        return vec![];
    }
    let mut out = vec![("PGCONNECT_TIMEOUT", "20".to_string())];
    if let Some(p) = cfg.password.as_ref().filter(|p| !p.is_empty()) {
        out.push(("PGPASSWORD", p.clone()));
    }
    out.push(("PGSSLMODE", cfg.ssl_mode.clone().unwrap_or("prefer".into())));
    if let Some(ssl) = &cfg.ssl {
        for (name, file) in [
            ("PGSSLROOTCERT", &ssl.ca),
            ("PGSSLCERT", &ssl.cert),
            ("PGSSLKEY", &ssl.key),
        ] {
            if !file.trim().is_empty() {
                out.push((name, file.trim().to_string()));
            }
        }
    }
    out
}

/// The options file of the MySQL programs, which keeps the password out of
/// the list of processes.
pub fn mysql_options(cfg: &ConnectionConfig, mariadb: bool) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""));
    let mut out = String::from("[client]\n");
    out.push_str(&format!(
        "password={}\n",
        quote(cfg.password.as_deref().unwrap_or(""))
    ));
    let mode = cfg.ssl_mode.as_deref().unwrap_or("prefer");
    if mariadb {
        match mode {
            "disable" => out.push_str("skip-ssl\n"),
            "verify-ca" | "verify-full" => out.push_str("ssl\nssl-verify-server-cert\n"),
            "require" => out.push_str("ssl\n"),
            _ => {}
        }
    } else {
        let mode = match mode {
            "disable" => "DISABLED",
            "require" => "REQUIRED",
            "verify-ca" => "VERIFY_CA",
            "verify-full" => "VERIFY_IDENTITY",
            _ => "PREFERRED",
        };
        out.push_str(&format!("ssl-mode={mode}\n"));
    }
    if let Some(ssl) = &cfg.ssl {
        for (name, file) in [
            ("ssl-ca", &ssl.ca),
            ("ssl-cert", &ssl.cert),
            ("ssl-key", &ssl.key),
        ] {
            if !file.trim().is_empty() {
                out.push_str(&format!("{name}={}\n", quote(file.trim())));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn cfg(driver: &str) -> ConnectionConfig {
        serde_json::from_value(json!({ "id": "x", "name": "x", "driver": driver, "host": "db", "port": null, "database": "o'x", "user": "ana", "password": "p\"w", "savePassword": false, "sslMode": "verify-ca", "readOnly": false, "ssl": { "ca": "/ca.pem", "cert": "", "key": "" } })).unwrap()
    }

    #[test]
    fn names_are_exact_and_the_password_is_not_an_argument() {
        let a: NativeBackupArg = serde_json::from_value(json!({ "id": "x", "path": "/b.dump", "schemas": ["Va*"], "tables": ["-x"], "clean": true })).unwrap();
        let args = dump_arguments(&cfg("postgres"), &a, false);
        assert!(
            args.contains(&"--table=\"Va*\".\"-x\"".to_string()),
            "{args:?}"
        );
        assert!(
            args.contains(&"--dbname=dbname='o\\'x'".to_string()),
            "{args:?}"
        );
        assert!(!args.contains(&"--clean".to_string()));
        let my = dump_arguments(&cfg("mysql"), &a, false);
        assert_eq!(my[my.len() - 3..], ["--", "Va*", "-x"]);
        assert!(!args.iter().chain(&my).any(|x| x.contains("p\"w")));
        assert!(mysql_options(&cfg("mysql"), false)
            .contains("password=\"p\\\"w\"\nssl-mode=VERIFY_CA\nssl-ca=\"/ca.pem\""));
        assert!(environment(&cfg("postgres")).contains(&("PGSSLROOTCERT", "/ca.pem".into())));
    }

    #[test]
    fn versions() {
        assert_eq!(
            major("pg_dump (PostgreSQL) 16.14 (Ubuntu 16.14-0ubuntu0.24.04.1)"),
            Some(16)
        );
        assert_eq!(major("pg_dump (PostgreSQL) 9.6.24"), Some(9));
        assert_eq!(major("mysqldump  Ver 8.4.13 for Linux on x86_64"), Some(8));
        assert_eq!(major("PostgreSQL 17.2 on x86_64-pc-linux"), Some(17));
        assert_eq!(
            major("mysqldump from 11.4.2-MariaDB, client 10.19"),
            Some(11)
        );
    }
}
