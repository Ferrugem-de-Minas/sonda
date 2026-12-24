//! Loads an SQL script of any size, reading it in pieces, and counts what is
//! in a database.

use std::collections::BTreeMap;
use std::io::Read;

use anyhow::{anyhow, Result};

use crate::application::ports::Session;
use crate::application::rows::text;
use crate::domain::safe_backup::chooses_database;
use crate::domain::sql::quote::{qualified, quote_ident};
use crate::domain::sql::split::{split_with, Dialect, SplitOptions};

const PIECE: usize = 512 * 1024;

/// Byte of a UTF-16 offset.
fn byte_at(s: &str, offset: usize) -> usize {
    let mut units = 0;
    for (i, c) in s.char_indices() {
        if units >= offset {
            return i;
        }
        units += c.len_utf16();
    }
    s.len()
}

/// The `DELIMITER` in force after this piece of a MySQL script.
fn delimiter(piece: &str, before: Option<String>) -> Option<String> {
    piece
        .lines()
        .rev()
        .find_map(|l| {
            let l = l.trim();
            let head = l.get(..10)?;
            head.eq_ignore_ascii_case("delimiter ")
                .then(|| l[10..].trim().to_string())
        })
        .or(before)
        .filter(|d| d != ";")
}

/// Runs the script on `conn`, which only sees the new database. Stops at the
/// first error, naming the command. Returns how many commands ran.
pub async fn load_script(
    conn: &mut Session,
    mut from: impl Read + Send,
    read: impl Fn(u64) + Send,
) -> Result<u64> {
    let d = conn.dialect();
    let mut bytes: Vec<u8> = vec![];
    let mut held = String::new();
    let mut mark: Option<String> = None;
    let mut size = PIECE;
    let mut done = 0;
    let options = SplitOptions {
        blank_line_delimiter: false,
    };
    loop {
        let mut piece = vec![0; size];
        let mut n = 0;
        while n < piece.len() {
            match from.read(&mut piece[n..])? {
                0 => break,
                k => n += k,
            }
        }
        let last = n < piece.len();
        bytes.extend_from_slice(&piece[..n]);
        read(n as u64);
        // A character may be cut in the middle.
        let good = match std::str::from_utf8(&bytes) {
            Ok(s) => s.len(),
            Err(e) if e.error_len().is_none() && !last => e.valid_up_to(),
            Err(_) => {
                return Err(anyhow!(
                    "{}",
                    crate::trf!("O arquivo não está em UTF-8.", "The file is not in UTF-8.")
                ))
            }
        };
        held.push_str(std::str::from_utf8(&bytes[..good]).unwrap_or_default());
        bytes.drain(..good);
        // The splitter forgets the delimiter between pieces.
        let head = mark.as_ref().map(|m| format!("DELIMITER {m}\n"));
        let script = format!("{}{held}", head.as_deref().unwrap_or(""));
        let mut list = split_with(&script, d, &options);
        // The last one may go on in the next piece.
        let rest = match list.last() {
            Some(s) if !last => {
                let at = byte_at(&script, s.start);
                list.pop();
                at
            }
            _ => script.len(),
        };
        if list.is_empty() && !last {
            // One command bigger than the piece.
            size = (size * 2).min(64 * 1024 * 1024);
            continue;
        }
        size = PIECE;
        for s in &list {
            if chooses_database(&s.text) {
                continue;
            }
            if d == Dialect::Postgres && s.text.contains(" FROM stdin") {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "Este script usa COPY e só o psql sabe carregar.",
                        "This script uses COPY and only psql can load it."
                    )
                ));
            }
            if let Err(e) = conn.run_simple(&s.text).await {
                let why = conn.plain_error(&e);
                let what: String = s.text.chars().take(200).collect();
                return Err(anyhow!("{why}\n{what}"));
            }
            done += 1;
        }
        mark = delimiter(&script[..rest], mark);
        held = script[rest..].to_string();
        if last {
            return Ok(done);
        }
    }
}

/// Rows of every table: of the open database in PostgreSQL and SQLite, of
/// `database` in MySQL.
pub async fn count_rows(conn: &mut Session, database: &str) -> Result<BTreeMap<String, u64>> {
    let d = conn.dialect();
    let list = match d {
        Dialect::Postgres => {
            "SELECT n.nspname::text, c.relname::text FROM pg_catalog.pg_class c
             JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
             WHERE c.relkind = 'r' AND n.nspname <> 'information_schema' AND n.nspname !~ '^pg_'
               AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend x WHERE x.classid = 'pg_catalog.pg_class'::regclass AND x.objid = c.oid AND x.deptype = 'e')"
                .to_string()
        }
        Dialect::Mysql => format!(
            "SELECT TABLE_SCHEMA, TABLE_NAME FROM information_schema.TABLES WHERE TABLE_TYPE = 'BASE TABLE' AND TABLE_SCHEMA = {}",
            crate::domain::sql::literal::string_literal(database, d)
        ),
        _ => "SELECT 'main', name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\'".to_string(),
    };
    let mut out = BTreeMap::new();
    let tables = conn
        .fetch(&list, 1_000_000)
        .await
        .map_err(|e| anyhow!("{}", e.message))?;
    for t in tables {
        let (schema, name) = (text(t.first()), text(t.get(1)));
        let from = match d {
            Dialect::Postgres => format!("ONLY {}", qualified(&schema, &name, d)),
            Dialect::Mysql => qualified(&schema, &name, d),
            _ => quote_ident(&name, d),
        };
        let r = conn
            .fetch(&format!("SELECT count(*) FROM {from}"), 1)
            .await
            .map_err(|e| anyhow!("{name}: {}", e.message))?;
        let n = r.first().map(|r| text(r.first())).unwrap_or_default();
        let key = match d {
            Dialect::Postgres => format!("{schema}.{name}"),
            _ => name,
        };
        out.insert(key, n.parse().unwrap_or(0));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_delimiter() {
        assert_eq!(
            delimiter("a;\nDELIMITER ;;\nx", None).as_deref(),
            Some(";;")
        );
        assert_eq!(delimiter("DELIMITER ;;\nx;;\ndelimiter ;\n", None), None);
        assert_eq!(delimiter("nada", Some("//".into())).as_deref(), Some("//"));
        assert_eq!(byte_at("é😀a", 3), 6);
    }
}
