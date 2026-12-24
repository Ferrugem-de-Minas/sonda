//! Backups that prove they can be restored: what one is, what stands in the
//! way of restoring it, and what the errors of the programs mean.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::domain::native_backup::major;
use crate::domain::sql::split::Dialect;

/// What made the file, which decides how it goes back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum BackupKind {
    /// `pg_dump`'s compressed file.
    Archive,
    /// An SQL script, compressed or not.
    Script,
    /// A whole SQLite database.
    Sqlite,
}

/// How the test of a backup ended.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct BackupTest {
    pub ok: bool,
    /// Where it was restored for the test.
    pub place: String,
    /// Why it failed.
    #[serde(default)]
    pub problem: Option<Trouble>,
}

/// One backup made by this computer.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct BackupRecord {
    pub id: String,
    pub conn_id: String,
    pub conn_name: String,
    pub driver: Dialect,
    pub database: String,
    pub server: String,
    pub path: String,
    pub kind: BackupKind,
    #[ts(type = "number")]
    pub bytes: u64,
    /// Milliseconds since 1970.
    #[ts(type = "number")]
    pub at: u64,
    /// Rows of each table when it was made.
    #[ts(type = "Record<string, number>")]
    pub rows: BTreeMap<String, u64>,
    /// None when nobody tested it.
    pub test: Option<BackupTest>,
    /// What stayed out of it.
    pub notes: Vec<String>,
}

/// Something that went wrong, in plain words, with what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Trouble {
    pub title: String,
    pub advice: String,
    /// The words of the database.
    pub raw: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum FindingKind {
    /// It can't be restored like this.
    Blocks,
    /// Already dealt with; good to know.
    Handled,
    /// May go wrong.
    Warns,
}

/// What an exam before restoring found.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub kind: FindingKind,
    pub title: String,
    pub advice: String,
}

impl Finding {
    pub fn new(kind: FindingKind, title: String, advice: String) -> Self {
        Self {
            kind,
            title,
            advice,
        }
    }
}

/// What the table of contents of a `pg_dump` file says.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Contents {
    pub database: String,
    /// Version of the server it came from, and of the program that made it.
    pub server: String,
    pub program: String,
    pub tables: usize,
    pub owners: Vec<String>,
    pub extensions: Vec<String>,
}

/// Reads what `pg_restore --list` prints.
pub fn contents(list: &str) -> Contents {
    let mut out = Contents::default();
    for line in list.lines() {
        if let Some(head) = line.strip_prefix(';') {
            let head = head.trim();
            for (name, field) in [
                ("dbname: ", &mut out.database),
                ("Dumped from database version: ", &mut out.server),
                ("Dumped by pg_dump version: ", &mut out.program),
            ] {
                if let Some(v) = head.strip_prefix(name) {
                    *field = v.trim().to_string();
                }
            }
            continue;
        }
        // `215; 1259 16386 TABLE loja clientes dono`
        let mut words = line.split_whitespace().skip(3);
        let kind = words.next().unwrap_or("");
        let rest: Vec<&str> = words.collect();
        match (kind, rest.as_slice()) {
            ("EXTENSION", ["-", name, ..]) => out.extensions.push(name.to_string()),
            // The extension of a comment has no owner.
            ("COMMENT" | "ACL" | "DEFAULT", _) => {}
            ("TABLE", [first, ..]) if *first != "DATA" && *first != "ATTACH" => {
                out.tables += 1;
                if let Some(owner) = rest.last().filter(|_| rest.len() == 3) {
                    out.owners.push(owner.to_string());
                }
            }
            ("SCHEMA", ["-", _, owner]) => out.owners.push(owner.to_string()),
            ("SEQUENCE" | "VIEW", [_, _, owner]) => out.owners.push(owner.to_string()),
            _ => {}
        }
    }
    out.owners.sort();
    out.owners.dedup();
    out
}

/// The list without some extensions, for `pg_restore --use-list`.
pub fn without_extensions(list: &str, skip: &[String]) -> String {
    list.lines()
        .filter(|l| {
            !skip.iter().any(|x| {
                l.contains(&format!(" EXTENSION - {x} "))
                    || l.trim_end().ends_with(&format!(" EXTENSION - {x}"))
                    || l.contains(&format!(" COMMENT - EXTENSION {x} "))
                    || l.trim_end().ends_with(&format!(" COMMENT - EXTENSION {x}"))
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The program to use among the versions there are: the same version of the
/// server when possible, because a newer one may write what the server
/// doesn't understand; and never older than `least`.
pub fn best_version(have: &[u32], server: u32, least: u32) -> Option<u32> {
    let fit = |v: &&u32| **v >= least;
    have.iter()
        .filter(fit)
        .filter(|v| **v >= server)
        .min()
        .or_else(|| have.iter().filter(fit).max())
        .copied()
}

/// What changes the database a script writes to: it would escape from the
/// new one.
pub fn chooses_database(statement: &str) -> bool {
    let mut words = statement
        .split(|c: char| c.is_whitespace() || c == '`' || c == ';')
        .filter(|w| !w.is_empty());
    let first = words.next().unwrap_or("").to_ascii_uppercase();
    let second = words.next().unwrap_or("").to_ascii_uppercase();
    match first.as_str() {
        "USE" => true,
        "CREATE" | "DROP" | "ALTER" => matches!(second.as_str(), "DATABASE"),
        _ => first == "\\CONNECT" || first == "\\C",
    }
}

fn quoted_after<'a>(text: &'a str, before: &str) -> Option<&'a str> {
    let rest = &text[text.find(before)? + before.len()..];
    let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    rest[1..].split(quote).next()
}

/// What an error means, for the ones people meet in backups.
pub fn explain(raw: &str) -> Trouble {
    let low = raw.to_lowercase();
    let has = |s: &str| low.contains(s);
    let (title, advice) = if let Some(role) =
        quoted_after(raw, "role ").filter(|_| has("does not exist"))
    {
        (
            crate::trf!("O usuário {role} não existe neste servidor.", "The user {role} doesn't exist on this server."),
            crate::trf!("Restaure sem os donos e permissões originais: tudo fica com o seu usuário.", "Restore without the original owners and permissions: everything will belong to your user."),
        )
    } else if let Some(ext) = quoted_after(raw, "extension ").filter(|_| has("is not available")) {
        (
            crate::trf!(
                "A extensão {ext} não está instalada neste servidor.",
                "The extension {ext} isn't installed on this server."
            ),
            crate::trf!(
                "Instale a extensão no servidor, ou restaure sem ela se nenhuma tabela a usa.",
                "Install the extension on the server, or restore without it if no table uses it."
            ),
        )
    } else if has("permission denied to create extension") {
        (
            crate::trf!("Seu usuário não pode instalar extensões neste servidor.", "Your user can't install extensions on this server."),
            crate::trf!("Peça a quem administra o servidor para instalá-las, ou use um usuário com mais permissão.", "Ask whoever manages the server to install them, or use a user with more permissions."),
        )
    } else if has("permission denied to create database")
        || has("access denied") && has("to database")
        || has("1044")
    {
        (
            crate::trf!(
                "Seu usuário não pode criar bancos neste servidor.",
                "Your user can't create databases on this server."
            ),
            crate::trf!(
                "Use um usuário que possa, ou escolha outra conexão.",
                "Use one that can, or choose another connection."
            ),
        )
    } else if has("server version mismatch") {
        (
            crate::trf!(
                "O servidor é mais novo que o pg_dump deste computador.",
                "The server is newer than the pg_dump of this computer."
            ),
            crate::trf!(
                "Instale os programas de cliente da mesma versão do servidor.",
                "Install the client programs of the same version as the server."
            ),
        )
    } else if has("in file header") && has("unsupported version") {
        (
            crate::trf!(
                "O backup foi feito por um pg_dump mais novo que o deste computador.",
                "The backup was made by a pg_dump newer than the one of this computer."
            ),
            crate::trf!(
                "Instale os programas de cliente do PostgreSQL dessa versão ou mais novos.",
                "Install the PostgreSQL client programs of that version or newer."
            ),
        )
    } else if has("unrecognized configuration parameter") {
        (
            crate::trf!(
                "O backup usa algo que este servidor, mais antigo, não conhece.",
                "The backup uses something that this older server doesn't know."
            ),
            crate::trf!(
                "Restaure num servidor da mesma versão do original ou mais novo.",
                "Restore on a server of the same version as the original or newer."
            ),
        )
    } else if [
        "end of file",
        "corrupt",
        "malformed",
        "not a database",
        "invalid gzip",
        "input file is too short",
        "integrity",
    ]
    .iter()
    .any(|w| has(w))
        && !has("connection")
    {
        (
            crate::trf!(
                "O arquivo está incompleto ou estragado.",
                "The file is incomplete or damaged."
            ),
            crate::trf!(
                "Copie-o de novo da origem, ou use outro backup.",
                "Copy it again from where it came from, or use another backup."
            ),
        )
    } else if has("already exists") && has("database") || has("database exists") {
        (
            crate::trf!(
                "Já existe um banco com esse nome.",
                "There is already a database with this name."
            ),
            crate::trf!(
                "Escolha outro nome: o Sonda nunca restaura por cima.",
                "Choose another name: Sonda never restores over one."
            ),
        )
    } else if has("no space left") || has("disk full") || has("is full") {
        (
            crate::trf!("Acabou o espaço em disco.", "The disk is full."),
            crate::trf!("Libere espaço e tente de novo. Se foi no teste, o servidor precisa de espaço para uma cópia do banco.", "Free some space and try again. If it was in the test, the server needs room for a copy of the database."),
        )
    } else if has("log_bin_trust_function_creators") {
        (
            crate::trf!(
                "O MySQL não deixa seu usuário criar triggers e funções.",
                "MySQL doesn't let your user create triggers and functions."
            ),
            crate::trf!(
                "Quem administra o servidor precisa ligar log_bin_trust_function_creators.",
                "Whoever manages the server has to turn on log_bin_trust_function_creators."
            ),
        )
    } else if has("permission denied") || has("access denied") || has("row-level security") {
        (
            crate::trf!(
                "Seu usuário não tem permissão para ler ou gravar tudo.",
                "Your user doesn't have permission to read or write everything."
            ),
            crate::trf!(
                "Use o dono do banco ou um administrador.",
                "Use the owner of the database or an administrator."
            ),
        )
    } else if [
        "connection refused",
        "server closed",
        "could not connect",
        "lost connection",
        "gone away",
        "terminating connection",
        "broken pipe",
    ]
    .iter()
    .any(|w| has(w))
    {
        (
            crate::trf!(
                "A conexão com o servidor caiu.",
                "The connection to the server was lost."
            ),
            crate::trf!(
                "Confira a rede e tente de novo.",
                "Check the network and try again."
            ),
        )
    } else {
        (
            crate::trf!(
                "O banco recusou um dos comandos.",
                "The database refused one of the commands."
            ),
            String::new(),
        )
    };
    Trouble {
        title,
        advice,
        raw: raw.trim().to_string(),
    }
}

/// Tables that didn't come back as they were, in words; none if all did.
pub fn differences(
    before: &BTreeMap<String, u64>,
    after: &BTreeMap<String, u64>,
) -> Option<Trouble> {
    let wrong: Vec<String> = before
        .iter()
        .filter(|(t, n)| after.get(*t) != Some(n))
        .map(|(t, n)| match after.get(t) {
            Some(got) => crate::trf!(
                "{t}: {n} linhas, voltaram {got}",
                "{t}: {n} rows, {got} came back"
            ),
            None => crate::trf!("{t}: não voltou", "{t}: didn't come back"),
        })
        .collect();
    if wrong.is_empty() {
        return None;
    }
    Some(Trouble {
        title: crate::trf!(
            "{} tabela(s) não voltaram iguais.",
            "{} table(s) didn't come back the same.",
            wrong.len()
        ),
        advice: crate::trf!(
            "Não conte com este backup. Faça outro.",
            "Don't rely on this backup. Make another one."
        ),
        raw: wrong.into_iter().take(20).collect::<Vec<_>>().join("\n"),
    })
}

/// The main version of a server, from how it presents itself.
pub fn server_major(version: &str) -> u32 {
    major(version).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_table_of_contents() {
        let list = ";\n; Archive created at 2026-12-23 20:00:00 -03\n;     dbname: loja\n;     TOC Entries: 9\n;     Dumped from database version: 16.14\n;     Dumped by pg_dump version: 17.2 (Ubuntu)\n;\n;\n; Selected TOC Entries:\n;\n6; 2615 16385 SCHEMA - loja ana\n2; 3079 16386 EXTENSION - pgcrypto \n3500; 0 0 COMMENT - EXTENSION pgcrypto \n217; 1259 16400 TABLE loja clientes app\n3493; 0 16400 TABLE DATA loja clientes app\n218; 1259 16410 SEQUENCE loja numero app\n3300; 2606 1 CONSTRAINT loja clientes clientes_pkey app\n";
        let c = contents(list);
        assert_eq!(c.database, "loja");
        assert_eq!(
            (server_major(&c.server), server_major(&c.program)),
            (16, 17)
        );
        assert_eq!(c.tables, 1);
        assert_eq!(c.owners, ["ana", "app"]);
        assert_eq!(c.extensions, ["pgcrypto"]);
        let less = without_extensions(list, &["pgcrypto".into()]);
        assert!(!less.contains("pgcrypto") && less.contains("TABLE DATA"));
        assert!(without_extensions(list, &["pgc".into()]).contains("pgcrypto"));
    }

    #[test]
    fn prefers_the_version_of_the_server() {
        assert_eq!(best_version(&[18, 16, 14], 16, 0), Some(16));
        assert_eq!(best_version(&[18, 17], 16, 0), Some(17));
        assert_eq!(best_version(&[14], 16, 0), Some(14));
        assert_eq!(best_version(&[18, 14], 14, 17), Some(18));
        assert_eq!(best_version(&[14], 14, 17), None);
    }

    #[test]
    fn a_script_can_not_leave_the_new_database() {
        for s in [
            "USE `loja`",
            "create database x",
            "DROP DATABASE IF EXISTS x",
            "\\connect loja",
        ] {
            assert!(chooses_database(s), "{s}");
        }
        for s in [
            "CREATE TABLE database_x (a int)",
            "INSERT INTO t VALUES ('USE x')",
            "SET NAMES utf8mb4",
        ] {
            assert!(!chooses_database(s), "{s}");
        }
    }

    #[test]
    fn errors_are_told_apart() {
        for (raw, word) in [
            ("ERROR:  role \"app\" does not exist", "app"),
            ("ERROR:  extension \"postgis\" is not available", "postgis"),
            (
                "ERROR:  permission denied to create database",
                "criar bancos|create databases",
            ),
            (
                "pg_restore: error: unsupported version (1.16) in file header",
                "pg_dump",
            ),
        ] {
            let t = explain(raw).title;
            assert!(word.split('|').any(|w| t.contains(w)), "{t}");
        }
    }

    #[test]
    fn a_missing_row_is_a_difference() {
        let a = BTreeMap::from([("t".to_string(), 3), ("u".to_string(), 1)]);
        assert!(differences(&a, &a).is_none());
        let b = BTreeMap::from([("t".to_string(), 2)]);
        let d = differences(&a, &b).unwrap();
        assert_eq!(d.raw.lines().count(), 2);
    }
}
