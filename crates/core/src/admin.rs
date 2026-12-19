//! Administration: an SQL copy of a schema that the app can load back
//! (backup and restore), the numbers the server panel shows, and the
//! users and what they may do.

use std::collections::{BTreeMap, HashSet};
use std::io::Write;

use anyhow::{anyhow, Result};
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::driver::{self, quote_ident, Pool, RowSink, Session};
use crate::export::string_literal;
use crate::model::{ColumnInfo, TableDetails};
use crate::split::Dialect;
use crate::transfer::{self, Family};

// ================================================================= backup

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DumpOptions {
    pub schema: String,
    /// Tables and views to copy; empty means every one.
    #[serde(default)]
    pub tables: Vec<String>,
    #[serde(default = "yes")]
    pub structure: bool,
    #[serde(default = "yes")]
    pub data: bool,
    /// Start with `DROP ... IF EXISTS`, so loading it replaces what is there.
    #[serde(default)]
    pub drop: bool,
    /// Views, functions, procedures and triggers too.
    #[serde(default = "yes")]
    pub code: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DumpSummary {
    pub tables: usize,
    pub rows: u64,
    pub other: usize,
    pub notes: Vec<String>,
}

/// Rows per `INSERT`: big enough to load fast, small enough for any server.
const BATCH: usize = 200;

struct Inserts<'a, W: Write> {
    w: &'a mut W,
    dialect: Dialect,
    head: String,
    fams: Vec<Family>,
    types: Vec<String>,
    keep: Vec<bool>,
    buf: Vec<String>,
    rows: u64,
}

impl<W: Write> Inserts<'_, W> {
    fn flush(&mut self) -> std::io::Result<()> {
        if self.buf.is_empty() {
            return Ok(());
        }
        writeln!(self.w, "{}\n{};", self.head, self.buf.join(",\n"))?;
        self.buf.clear();
        Ok(())
    }
}

impl<W: Write + Send> RowSink for Inserts<'_, W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        self.fams = transfer::families_from_info(columns);
        self.types = columns.iter().map(|c| c.type_name.clone()).collect();
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        let vals: Vec<String> = cells
            .iter()
            .enumerate()
            .filter(|(i, _)| self.keep.get(*i).copied().unwrap_or(true))
            .map(|(i, v)| {
                let t = self.types.get(i).map(String::as_str).unwrap_or("");
                let f = self.fams.get(i).cloned().unwrap_or(Family::Text);
                value_literal(v, &f, t, self.dialect)
            })
            .collect();
        self.buf.push(format!("({})", vals.join(", ")));
        self.rows += 1;
        if self.buf.len() >= BATCH {
            self.flush()?;
        }
        Ok(())
    }
}

/// A cell as a literal of its own column type, for the same kind of server.
pub fn value_literal(v: &Value, f: &Family, type_name: &str, d: Dialect) -> String {
    if d == Dialect::Clickhouse {
        if let Some(s) = ch_composite(v, type_name) {
            return s;
        }
    }
    if let Value::String(s) = v {
        // MySQL shows BIT values as b'101', which is already a literal.
        if d == Dialect::Mysql
            && s.len() > 3
            && s.starts_with("b'")
            && s.ends_with('\'')
            && s[2..s.len() - 1].bytes().all(|b| b == b'0' || b == b'1')
        {
            return s.clone();
        }
    }
    match v {
        Value::Array(_) | Value::Object(_) => string_literal(&v.to_string(), d),
        _ => transfer::literal_for(v, f, d),
    }
}

/// ClickHouse arrays, maps and tuples written the way `VALUES` reads them.
fn ch_composite(v: &Value, t: &str) -> Option<String> {
    let t = strip_wrapper(t.trim());
    let composite = ["Array(", "Map(", "Tuple("]
        .iter()
        .any(|h| t.starts_with(h));
    if let Value::String(s) = v {
        // ClickHouse already writes these in the form VALUES reads.
        let s = s.trim();
        let shaped = (s.starts_with('[') && s.ends_with(']'))
            || (s.starts_with('{') && s.ends_with('}'))
            || (s.starts_with('(') && s.ends_with(')'));
        if composite && shaped {
            return Some(s.to_string());
        }
    }
    let inner = |s: &str, head: &str| {
        s.strip_prefix(head)
            .and_then(|r| r.strip_suffix(')'))
            .map(str::to_string)
    };
    if let Some(elem) = inner(t, "Array(") {
        let items = match v {
            Value::Array(a) => a.clone(),
            _ => return None,
        };
        let parts: Vec<String> = items.iter().map(|x| ch_value(x, &elem)).collect();
        return Some(format!("[{}]", parts.join(", ")));
    }
    if let Some(args) = inner(t, "Map(") {
        let parts = split_top(&args);
        let kt = parts.first()?.clone();
        let vt = parts.get(1).cloned().unwrap_or_else(|| "String".into());
        let obj = match v {
            Value::Object(o) => o.clone(),
            _ => return None,
        };
        let parts: Vec<String> = obj
            .iter()
            .map(|(k, x)| {
                format!(
                    "{}: {}",
                    ch_value(&Value::String(k.clone()), &kt),
                    ch_value(x, &vt)
                )
            })
            .collect();
        return Some(format!("{{{}}}", parts.join(", ")));
    }
    if let Some(args) = inner(t, "Tuple(") {
        let types: Vec<String> = split_top(&args)
            .into_iter()
            .map(|a| {
                // `a Int32` names the element; the type is what follows.
                let a = a.trim().to_string();
                match a.split_once(' ') {
                    Some((name, rest)) if !name.contains('(') && !rest.trim().is_empty() => {
                        rest.trim().to_string()
                    }
                    _ => a,
                }
            })
            .collect();
        let items: Vec<Value> = match v {
            Value::Array(a) => a.clone(),
            Value::Object(o) => o.values().cloned().collect(),
            _ => return None,
        };
        let parts: Vec<String> = items
            .iter()
            .enumerate()
            .map(|(i, x)| ch_value(x, types.get(i).map(String::as_str).unwrap_or("String")))
            .collect();
        return Some(format!("({})", parts.join(", ")));
    }
    None
}

fn ch_value(v: &Value, t: &str) -> String {
    if let Some(s) = ch_composite(v, t) {
        return s;
    }
    match v {
        Value::Null => "NULL".into(),
        Value::Bool(b) => if *b { "true" } else { "false" }.into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            let f = transfer::family(t);
            transfer::literal_for(&Value::String(s.clone()), &f, Dialect::Clickhouse)
        }
        other => string_literal(&other.to_string(), Dialect::Clickhouse),
    }
}

fn strip_wrapper(t: &str) -> &str {
    for w in ["Nullable(", "LowCardinality("] {
        if let Some(r) = t.strip_prefix(w).and_then(|r| r.strip_suffix(')')) {
            return strip_wrapper(r);
        }
    }
    t
}

/// `String, Array(Int32), Tuple(a Int8, b String)` split at the top commas.
fn split_top(s: &str) -> Vec<String> {
    let mut out = vec![];
    let mut depth = 0i32;
    let mut cur = String::new();
    let mut quote = false;
    for c in s.chars() {
        match c {
            '\'' => quote = !quote,
            '(' if !quote => depth += 1,
            ')' if !quote => depth -= 1,
            ',' if !quote && depth == 0 => {
                out.push(cur.trim().to_string());
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

fn q(s: &str, d: Dialect) -> String {
    quote_ident(s, d)
}

/// How a table is named inside the copy. MySQL and SQLite copies load into
/// whatever database is open; the others keep their schema.
fn target(schema: &str, name: &str, d: Dialect) -> String {
    match d {
        Dialect::Postgres | Dialect::Clickhouse => format!("{}.{}", q(schema, d), q(name, d)),
        Dialect::Mysql | Dialect::Sqlite => q(name, d),
    }
}

fn source(schema: &str, name: &str, d: Dialect) -> String {
    if d == Dialect::Sqlite && (schema.is_empty() || schema == "main") {
        return q(name, d);
    }
    format!("{}.{}", q(schema, d), q(name, d))
}

async fn rows(conn: &mut Session, sql: &str) -> Vec<Vec<Value>> {
    conn.fetch(sql, 100_000).await.unwrap_or_default()
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(o) => o.to_string(),
    }
}

/// Orders tables so each one comes after the tables its keys point to.
/// Tables caught in a cycle keep their order at the end.
pub fn by_dependency(tables: &[TableDetails]) -> Vec<usize> {
    let names: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    let deps: Vec<HashSet<usize>> = tables
        .iter()
        .map(|t| {
            t.constraints
                .iter()
                .filter(|c| c.kind == "foreign")
                .filter(|c| {
                    c.ref_schema
                        .as_deref()
                        .is_none_or(|s| s == t.schema || s == "main")
                })
                .filter_map(|c| c.ref_table.as_deref())
                .filter_map(|r| names.iter().position(|n| *n == r))
                .filter(|&i| names[i] != t.name)
                .collect()
        })
        .collect();
    let mut done = vec![false; tables.len()];
    let mut order = vec![];
    loop {
        let next = (0..tables.len()).find(|&i| !done[i] && deps[i].iter().all(|&d| done[d]));
        match next {
            Some(i) => {
                done[i] = true;
                order.push(i);
            }
            None => break,
        }
    }
    order.extend((0..tables.len()).filter(|&i| !done[i]));
    order
}

/// Writes the copy. Errors from the server stop it; what it can't copy is
/// written down as comments and in [`DumpSummary::notes`].
pub async fn dump<W: Write + Send>(pool: &Pool, o: &DumpOptions, mut w: W) -> Result<DumpSummary> {
    let d = pool.dialect();
    let schema = o.schema.as_str();
    let objects = pool.objects(schema).await?;
    let wanted = |n: &str| o.tables.is_empty() || o.tables.iter().any(|t| t == n);
    let mut sum = DumpSummary::default();
    for t in &o.tables {
        if !objects.iter().any(|x| &x.name == t) {
            sum.notes.push(format!("{t} não existe mais em {schema}."));
        }
    }
    let table_names: Vec<String> = objects
        .iter()
        .filter(|x| matches!(x.kind.as_str(), "table" | "partitioned") && wanted(&x.name))
        .map(|x| x.name.clone())
        .collect();
    let code_objects: Vec<(String, String)> = if o.code && o.structure {
        objects
            .iter()
            .filter(|x| {
                matches!(
                    x.kind.as_str(),
                    "view" | "matview" | "function" | "procedure" | "trigger"
                )
            })
            // PostgreSQL's triggers are written with their tables below.
            .filter(|x| !(d == Dialect::Postgres && x.kind == "trigger"))
            .filter(|x| {
                // Picking tables keeps their views and triggers; functions
                // come along only when nothing was picked.
                o.tables.is_empty() || wanted(&x.name) || x.kind == "trigger"
            })
            .map(|x| (x.name.clone(), x.kind.clone()))
            .collect()
    } else {
        vec![]
    };
    let skipped: Vec<&str> = objects
        .iter()
        .filter(|x| matches!(x.kind.as_str(), "dictionary" | "foreign") && wanted(&x.name))
        .map(|x| x.name.as_str())
        .collect();
    if !skipped.is_empty() {
        sum.notes.push(format!(
            "Ficaram de fora porque dependem de outro servidor: {}.",
            skipped.join(", ")
        ));
    }
    let events: Vec<&str> = objects
        .iter()
        .filter(|x| x.kind == "event" && o.tables.is_empty())
        .map(|x| x.name.as_str())
        .collect();
    if o.code && !events.is_empty() {
        sum.notes.push(format!(
            "Os eventos agendados não entram no backup: {}.",
            events.join(", ")
        ));
    }

    let read: Vec<Result<TableDetails>> = stream::iter(table_names.iter().cloned())
        .map(|n| async move { pool.table_details(schema, &n).await })
        .buffered(6)
        .collect()
        .await;
    let mut tables = vec![];
    for (n, r) in table_names.iter().zip(read) {
        match r {
            Ok(t) => tables.push(t),
            Err(e) => sum.notes.push(format!("Não consegui ler {n}: {e:#}")),
        }
    }
    let order = by_dependency(&tables);
    let mut conn = pool.acquire().await?;

    // PostgreSQL partitions are loaded through their parent.
    let mut partitions: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut part_keys: BTreeMap<String, String> = BTreeMap::new();
    if d == Dialect::Postgres {
        let lit = string_literal(schema, d);
        for r in rows(
            &mut conn,
            &format!(
                "SELECT c.relname::text, p.relname::text, pg_catalog.pg_get_expr(c.relpartbound, c.oid)
                 FROM pg_catalog.pg_inherits i
                 JOIN pg_catalog.pg_class c ON c.oid = i.inhrelid
                 JOIN pg_catalog.pg_class p ON p.oid = i.inhparent
                 JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                 WHERE n.nspname = {lit} AND c.relispartition"
            ),
        )
        .await
        {
            partitions.insert(text(r.first()), (text(r.get(1)), text(r.get(2))));
        }
        for r in rows(
            &mut conn,
            &format!(
                "SELECT c.relname::text, pg_catalog.pg_get_partkeydef(c.oid)
                 FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                 WHERE n.nspname = {lit} AND c.relkind = 'p'"
            ),
        )
        .await
        {
            part_keys.insert(text(r.first()), text(r.get(1)));
        }
    }

    let now = utc_now();
    let server = match d {
        Dialect::Postgres => "PostgreSQL",
        Dialect::Mysql => "MySQL",
        Dialect::Sqlite => "SQLite",
        Dialect::Clickhouse => "ClickHouse",
    };
    writeln!(
        w,
        "-- Cópia de {schema} ({server}), feita pelo Sonda em {now}."
    )?;
    writeln!(
        w,
        "-- {} tabela(s){}{}.",
        tables.len(),
        if o.structure { ", com a estrutura" } else { "" },
        if o.data {
            " e os dados"
        } else {
            ", sem os dados"
        }
    )?;
    writeln!(w, "-- Para carregar: Administração > Backup > Carregar um backup, ou rode o arquivo no editor SQL.")?;
    if matches!(d, Dialect::Mysql | Dialect::Sqlite) {
        writeln!(
            w,
            "-- As tabelas vão para o banco que estiver aberto na hora de carregar."
        )?;
    }
    writeln!(w)?;

    match d {
        Dialect::Postgres => {
            writeln!(w, "SET client_encoding = 'UTF8';")?;
            writeln!(w, "SET standard_conforming_strings = on;")?;
            writeln!(w, "SET check_function_bodies = false;")?;
            if o.structure {
                writeln!(w, "CREATE SCHEMA IF NOT EXISTS {};", q(schema, d))?;
            }
        }
        Dialect::Mysql => {
            writeln!(w, "SET NAMES utf8mb4;")?;
            writeln!(w, "SET FOREIGN_KEY_CHECKS = 0;")?;
        }
        Dialect::Sqlite => writeln!(w, "PRAGMA foreign_keys = OFF;")?,
        Dialect::Clickhouse => {
            if o.structure {
                writeln!(w, "CREATE DATABASE IF NOT EXISTS {};", q(schema, d))?;
            }
        }
    }
    writeln!(w)?;

    // ---- what the tables need first (PostgreSQL)
    let mut sequences: Vec<(String, Option<i64>)> = vec![];
    if d == Dialect::Postgres && o.structure {
        let ext = rows(
            &mut conn,
            "SELECT extname::text FROM pg_catalog.pg_extension WHERE extname <> 'plpgsql' ORDER BY 1",
        )
        .await;
        if !ext.is_empty() {
            writeln!(w, "-- Extensões que o banco de origem usa.")?;
            for r in ext {
                writeln!(
                    w,
                    "CREATE EXTENSION IF NOT EXISTS {};",
                    q(&text(r.first()), d)
                )?;
            }
            writeln!(w)?;
        }
        let lit = string_literal(schema, d);
        let types = rows(
            &mut conn,
            &format!(
                "SELECT t.typname::text, t.typtype::text,
                   CASE t.typtype
                     WHEN 'e' THEN (SELECT string_agg(quote_literal(e.enumlabel), ', ' ORDER BY e.enumsortorder)
                                    FROM pg_catalog.pg_enum e WHERE e.enumtypid = t.oid)
                     ELSE pg_catalog.format_type(t.typbasetype, t.typtypmod)
                       || COALESCE(' DEFAULT ' || t.typdefault, '')
                       || CASE WHEN t.typnotnull THEN ' NOT NULL' ELSE '' END
                       || COALESCE((SELECT ' ' || string_agg(pg_catalog.pg_get_constraintdef(c.oid), ' ')
                                    FROM pg_catalog.pg_constraint c WHERE c.contypid = t.oid), '')
                   END
                 FROM pg_catalog.pg_type t JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace
                 WHERE n.nspname = {lit} AND t.typtype IN ('e', 'd')
                 ORDER BY t.typtype DESC, t.typname"
            ),
        )
        .await;
        if !types.is_empty() {
            writeln!(w, "-- Tipos do esquema.")?;
            for r in &types {
                let name = format!("{}.{}", q(schema, d), q(&text(r.first()), d));
                if o.drop {
                    writeln!(w, "DROP TYPE IF EXISTS {name} CASCADE;")?;
                }
                let body = if text(r.get(1)) == "e" {
                    format!("CREATE TYPE {name} AS ENUM ({})", text(r.get(2)))
                } else {
                    format!("CREATE DOMAIN {name} AS {}", text(r.get(2)))
                };
                // Loading twice must not stop at a type that is already there.
                writeln!(
                    w,
                    "DO $sonda$ BEGIN {body}; EXCEPTION WHEN duplicate_object THEN NULL; END $sonda$;"
                )?;
            }
            writeln!(w)?;
        }
        // Sequences the defaults call, and with the whole schema every other
        // one too, with the value they had. Identity columns make their own.
        let mut wanted_seqs: Vec<String> = vec![];
        for t in &tables {
            for c in &t.columns {
                let Some(def) = c.default.as_deref() else {
                    continue;
                };
                let Some(start) = def.find("nextval('") else {
                    continue;
                };
                let rest = &def[start + 9..];
                let Some(end) = rest.find("'::regclass") else {
                    continue;
                };
                wanted_seqs.push(rest[..end].replace("''", "'"));
            }
        }
        if o.tables.is_empty() {
            for r in rows(
                &mut conn,
                &format!(
                    "SELECT quote_ident(n.nspname) || '.' || quote_ident(c.relname)
                     FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                     WHERE n.nspname = {lit} AND c.relkind = 'S'
                       AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend d
                                       WHERE d.classid = 'pg_class'::regclass AND d.objid = c.oid AND d.deptype = 'i')
                     ORDER BY c.relname"
                ),
            )
            .await
            {
                wanted_seqs.push(text(r.first()));
            }
        }
        let mut seen = HashSet::new();
        for seq in wanted_seqs {
            let r = rows(
                &mut conn,
                &format!(
                    "SELECT format('CREATE SEQUENCE IF NOT EXISTS %s AS %s INCREMENT BY %s MINVALUE %s MAXVALUE %s START WITH %s CACHE %s%s;',
                            {l}::regclass, s.data_type, s.increment_by, s.min_value, s.max_value, s.start_value, s.cache_size,
                            CASE WHEN s.cycle THEN ' CYCLE' ELSE '' END),
                            s.last_value, ({l}::regclass)::text
                     FROM pg_catalog.pg_sequences s
                     WHERE (quote_ident(s.schemaname) || '.' || quote_ident(s.sequencename))::regclass = {l}::regclass",
                    l = string_literal(&seq, d)
                ),
            )
            .await;
            if let Some(r) = r.first() {
                if !seen.insert(text(r.get(2))) {
                    continue;
                }
                if sequences.is_empty() {
                    writeln!(w, "-- Sequências.")?;
                }
                writeln!(w, "{}", text(r.first()))?;
                let last = text(r.get(1)).parse::<i64>().ok();
                sequences.push((text(r.get(2)), last));
            }
        }
        if !sequences.is_empty() {
            writeln!(w)?;
        }
    }

    // ---- functions and procedures come before the tables that may call them
    let mut code_ddl: Vec<(String, String, String)> = vec![];
    for (name, kind) in &code_objects {
        match pool.table_details(schema, name).await {
            Ok(t) => {
                let Some(ddl) = t.ddl else { continue };
                if ddl.trim_start().starts_with("--") {
                    sum.notes.push(format!(
                        "O servidor não mostrou o código de {name}; ele ficou de fora."
                    ));
                    continue;
                }
                // With tables picked, a trigger comes only with its own table.
                if kind == "trigger" && !o.tables.is_empty() {
                    let up = ddl.to_uppercase();
                    let on_picked = table_names.iter().any(|tn| {
                        [q(tn, d), tn.clone()]
                            .iter()
                            .any(|n| up.contains(&format!(" ON {}", n.to_uppercase())))
                    });
                    if !on_picked {
                        continue;
                    }
                }
                code_ddl.push((name.clone(), kind.clone(), ddl));
            }
            Err(e) => sum.notes.push(format!("Não consegui ler {name}: {e:#}")),
        }
    }
    let routines: Vec<&(String, String, String)> = code_ddl
        .iter()
        .filter(|(_, k, _)| k == "function" || k == "procedure")
        .collect();
    if !routines.is_empty() {
        writeln!(w, "-- Funções e procedimentos.")?;
        for (name, kind, ddl) in &routines {
            if o.drop && d == Dialect::Mysql {
                let kw = if kind == "function" {
                    "FUNCTION"
                } else {
                    "PROCEDURE"
                };
                writeln!(w, "DROP {kw} IF EXISTS {};", q(name, d))?;
            }
            writeln!(w, "{}", clean_code(ddl, d))?;
            writeln!(w)?;
            sum.other += 1;
        }
    }

    // ---- drop, in reverse order
    if o.drop && o.structure {
        writeln!(w, "-- Apaga o que já existir com esses nomes.")?;
        for (name, kind, _) in code_ddl.iter().rev() {
            let kw = match kind.as_str() {
                "view" => "VIEW",
                "matview" if d == Dialect::Postgres => "MATERIALIZED VIEW",
                "matview" => "VIEW",
                _ => continue,
            };
            writeln!(
                w,
                "DROP {kw} IF EXISTS {}{};",
                target(schema, name, d),
                cascade(d)
            )?;
        }
        for &i in order.iter().rev() {
            if partitions.contains_key(&tables[i].name) {
                continue;
            }
            writeln!(
                w,
                "DROP TABLE IF EXISTS {}{};",
                target(schema, &tables[i].name, d),
                cascade(d)
            )?;
        }
        writeln!(w)?;
    }

    // ---- tables
    if o.structure {
        for &i in &order {
            let t = &tables[i];
            writeln!(w, "-- Tabela {}", t.name)?;
            writeln!(w, "{}", table_ddl(t, d, &partitions, &part_keys))?;
            writeln!(w)?;
            if part_keys.contains_key(&t.name) {
                write_partitions(
                    &mut w,
                    &t.schema,
                    &t.name,
                    &partitions,
                    &part_keys,
                    &tables,
                    0,
                )?;
            }
        }
    }

    // ---- data
    if o.data {
        for &i in &order {
            let t = &tables[i];
            if partitions.contains_key(&t.name) {
                continue;
            }
            // Generated columns are worked out by the server again.
            let keep: Vec<bool> = t
                .columns
                .iter()
                .map(|c| {
                    let e = c.extra.as_deref().unwrap_or("").to_ascii_uppercase();
                    // SQLite says GENERATED; MySQL's DEFAULT_GENERATED is a
                    // plain default and stays.
                    !(e.trim() == "GENERATED"
                        || e.contains("STORED")
                        || e.contains("VIRTUAL")
                        || e.contains("MATERIALIZED")
                        || e.contains("ALIAS")
                        || e.contains("EPHEMERAL"))
                })
                .collect();
            let cols: Vec<&str> = t
                .columns
                .iter()
                .zip(&keep)
                .filter(|(_, k)| **k)
                .map(|(c, _)| c.name.as_str())
                .collect();
            if cols.is_empty() {
                continue;
            }
            let names: Vec<String> = cols.iter().map(|c| q(c, d)).collect();
            let select = names.clone();
            let keep = vec![true; names.len()];
            let overriding = d == Dialect::Postgres
                && t.columns
                    .iter()
                    .any(|c| c.extra.as_deref() == Some("GENERATED ALWAYS AS IDENTITY"));
            let head = format!(
                "INSERT INTO {} ({}){} VALUES",
                target(schema, &t.name, d),
                names.join(", "),
                if overriding {
                    " OVERRIDING SYSTEM VALUE"
                } else {
                    ""
                }
            );
            let pk: Vec<String> = t
                .columns
                .iter()
                .filter(|c| c.primary_key)
                .map(|c| q(&c.name, d))
                .collect();
            let sql = format!(
                "SELECT {} FROM {}{}",
                select.join(", "),
                source(schema, &t.name, d),
                if pk.is_empty() || d == Dialect::Clickhouse {
                    String::new()
                } else {
                    format!(" ORDER BY {}", pk.join(", "))
                }
            );
            writeln!(w, "-- Dados de {}", t.name)?;
            let mut sink = Inserts {
                w: &mut w,
                dialect: d,
                head,
                fams: vec![],
                types: vec![],
                keep,
                buf: vec![],
                rows: 0,
            };
            conn.export(&sql, &mut sink)
                .await
                .map_err(|e| anyhow!("Não consegui ler os dados de {}: {e:#}", t.name))?;
            sink.flush()?;
            sum.rows += sink.rows;
            writeln!(w)?;
        }
    }
    sum.tables = tables.len();

    // ---- what goes after the data
    if d == Dialect::Postgres && o.structure {
        let mut wrote = false;
        for &i in &order {
            let t = &tables[i];
            for c in t.constraints.iter().filter(|c| c.kind == "foreign") {
                if let Some(def) = &c.definition {
                    if !wrote {
                        writeln!(w, "-- Chaves estrangeiras, depois dos dados.")?;
                        wrote = true;
                    }
                    writeln!(
                        w,
                        "ALTER TABLE {} ADD CONSTRAINT {} {def};",
                        target(schema, &t.name, d),
                        q(&c.name, d)
                    )?;
                }
            }
        }
        if wrote {
            writeln!(w)?;
        }
    }
    if d == Dialect::Postgres && o.data {
        let mut lines = vec![];
        for (seq, last) in &sequences {
            if let Some(v) = last {
                lines.push(format!(
                    "SELECT pg_catalog.setval({}, {v}, true);",
                    string_literal(seq, d)
                ));
            }
        }
        for t in &tables {
            for c in t.columns.iter().filter(|c| {
                c.extra
                    .as_deref()
                    .is_some_and(|e| e.ends_with("AS IDENTITY"))
            }) {
                let full = target(schema, &t.name, d);
                let r = rows(
                    &mut conn,
                    &format!(
                        "SELECT s.last_value FROM pg_catalog.pg_sequences s
                         WHERE (quote_ident(s.schemaname) || '.' || quote_ident(s.sequencename))::regclass
                             = pg_catalog.pg_get_serial_sequence({}, {})::regclass",
                        string_literal(&full, d),
                        string_literal(&c.name, d)
                    ),
                )
                .await;
                if let Some(v) = r.first().and_then(|r| text(r.first()).parse::<i64>().ok()) {
                    lines.push(format!(
                        "SELECT pg_catalog.setval(pg_catalog.pg_get_serial_sequence({}, {}), {v}, true);",
                        string_literal(&full, d),
                        string_literal(&c.name, d)
                    ));
                }
            }
        }
        if !lines.is_empty() {
            writeln!(w, "-- Os contadores voltam ao ponto em que estavam.")?;
            for l in lines {
                writeln!(w, "{l}")?;
            }
            writeln!(w)?;
        }
    }

    // ---- views, then triggers
    for (name, kind, ddl) in &code_ddl {
        if kind == "view" || kind == "matview" {
            writeln!(
                w,
                "-- {} {name}",
                if kind == "view" {
                    "Visão"
                } else {
                    "Visão materializada"
                }
            )?;
            let body = clean_code(ddl, d);
            writeln!(
                w,
                "{}{}",
                body,
                if body.trim_end().ends_with(';') {
                    ""
                } else {
                    ";"
                }
            )?;
            writeln!(w)?;
            sum.other += 1;
        }
    }
    let mut triggers: Vec<String> = code_ddl
        .iter()
        .filter(|(_, k, _)| k == "trigger")
        .map(|(_, _, ddl)| clean_code(ddl, d))
        .collect();
    if d == Dialect::Postgres && o.structure && o.code {
        let names: Vec<String> = tables.iter().map(|t| string_literal(&t.name, d)).collect();
        if !names.is_empty() {
            for r in rows(
                &mut conn,
                &format!(
                    "SELECT pg_catalog.pg_get_triggerdef(tg.oid, true)
                     FROM pg_catalog.pg_trigger tg
                     JOIN pg_catalog.pg_class c ON c.oid = tg.tgrelid
                     JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
                     WHERE NOT tg.tgisinternal AND n.nspname = {} AND c.relname IN ({})
                     ORDER BY c.relname, tg.tgname",
                    string_literal(schema, d),
                    names.join(", ")
                ),
            )
            .await
            {
                triggers.push(format!("{};", text(r.first())));
            }
        }
    }
    if !triggers.is_empty() {
        writeln!(
            w,
            "-- Gatilhos, por último, para não disparar enquanto os dados entram."
        )?;
        for t in &triggers {
            writeln!(w, "{t}")?;
            writeln!(w)?;
            sum.other += 1;
        }
    }

    match d {
        Dialect::Mysql => writeln!(w, "SET FOREIGN_KEY_CHECKS = 1;")?,
        Dialect::Sqlite => writeln!(w, "PRAGMA foreign_keys = ON;")?,
        _ => {}
    }
    if !sum.notes.is_empty() {
        writeln!(w)?;
        for n in &sum.notes {
            writeln!(w, "-- Atenção: {n}")?;
        }
    }
    w.flush()?;
    Ok(sum)
}

/// `2026-12-18 14:03 UTC`, without a date crate.
fn utc_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Howard Hinnant's days-to-civil.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        rest % 3600 / 60
    )
}

fn cascade(d: Dialect) -> &'static str {
    if d == Dialect::Postgres {
        " CASCADE"
    } else {
        ""
    }
}

/// MySQL writes the account that made a view or routine into its code
/// (`DEFINER=`); another server rarely has that account.
fn clean_code(ddl: &str, d: Dialect) -> String {
    if d != Dialect::Mysql {
        return ddl.trim_end().to_string();
    }
    let mut out = ddl.trim_end().to_string();
    while let Some(i) = out.find("DEFINER=") {
        let rest = &out[i + 8..];
        // `user`@`host` followed by a space.
        let end = rest.find(' ').map(|e| i + 8 + e + 1).unwrap_or(out.len());
        out.replace_range(i..end, "");
    }
    out
}

/// The partitions of `parent` that the object list leaves out, each right
/// after its parent so the parent exists when it is created.
fn write_partitions<W: Write>(
    w: &mut W,
    schema: &str,
    parent: &str,
    partitions: &BTreeMap<String, (String, String)>,
    part_keys: &BTreeMap<String, String>,
    tables: &[TableDetails],
    depth: usize,
) -> std::io::Result<()> {
    if depth > 8 {
        return Ok(());
    }
    for (child, (p, bound)) in partitions {
        if p != parent || tables.iter().any(|t| &t.name == child) {
            continue;
        }
        let d = Dialect::Postgres;
        let by = part_keys
            .get(child)
            .map(|k| format!(" PARTITION BY {k}"))
            .unwrap_or_default();
        writeln!(
            w,
            "CREATE TABLE {} PARTITION OF {} {bound}{by};",
            target(schema, child, d),
            target(schema, parent, d)
        )?;
        if part_keys.contains_key(child) {
            write_partitions(w, schema, child, partitions, part_keys, tables, depth + 1)?;
        }
    }
    writeln!(w)
}

fn table_ddl(
    t: &TableDetails,
    d: Dialect,
    partitions: &BTreeMap<String, (String, String)>,
    part_keys: &BTreeMap<String, String>,
) -> String {
    match d {
        Dialect::Postgres => {
            if let Some((parent, bound)) = partitions.get(&t.name) {
                return format!(
                    "CREATE TABLE {} PARTITION OF {} {bound};",
                    target(&t.schema, &t.name, d),
                    target(&t.schema, parent, d)
                );
            }
            let mut copy = t.clone();
            // Keys to other tables go in after the data.
            copy.constraints.retain(|c| c.kind != "foreign");
            let mut ddl = driver::postgres::pg_table_ddl(&copy);
            if let Some(key) = part_keys.get(&t.name) {
                if let Some(i) = ddl.find(");") {
                    ddl.replace_range(i..i + 2, &format!(") PARTITION BY {key};"));
                }
            }
            ddl
        }
        _ => {
            let ddl = t.ddl.clone().unwrap_or_default();
            let ddl = ddl.trim_end();
            if ddl.ends_with(';') {
                ddl.to_string()
            } else {
                format!("{ddl};")
            }
        }
    }
}

// ================================================================= server panel

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Metric {
    pub key: String,
    pub label: String,
    pub value: f64,
    /// count | bytes | seconds
    pub unit: String,
    /// The value only grows; the panel shows how fast.
    pub counter: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NamedSize {
    pub name: String,
    pub bytes: f64,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ServerStats {
    pub version: String,
    pub uptime_secs: Option<f64>,
    pub max_connections: Option<f64>,
    pub metrics: Vec<Metric>,
    pub sizes: Vec<NamedSize>,
    pub settings: Vec<(String, String)>,
    /// What this account could not read, in plain words.
    pub notes: Vec<String>,
}

fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

fn metric(key: &str, label: &str, value: f64, unit: &str, counter: bool) -> Metric {
    Metric {
        key: key.into(),
        label: label.into(),
        value,
        unit: unit.into(),
        counter,
    }
}

/// One reading; the panel calls it every few seconds and works out rates.
pub async fn server_stats(pool: &Pool) -> Result<ServerStats> {
    let d = pool.dialect();
    let mut conn = pool.acquire().await?;
    let mut st = ServerStats::default();
    match d {
        Dialect::Postgres => {
            let r = rows(
                &mut conn,
                "SELECT current_setting('server_version'),
                        EXTRACT(EPOCH FROM now() - pg_postmaster_start_time())::float8,
                        current_setting('max_connections')::float8,
                        (SELECT count(*) FROM pg_stat_activity WHERE backend_type = 'client backend')::float8,
                        (SELECT count(*) FROM pg_stat_activity WHERE backend_type = 'client backend' AND state = 'active')::float8,
                        (SELECT count(*) FROM pg_stat_activity WHERE state LIKE 'idle in transaction%')::float8,
                        (SELECT count(*) FROM pg_locks WHERE NOT granted)::float8",
            )
            .await;
            let r = r
                .first()
                .ok_or_else(|| anyhow!("O servidor não respondeu à leitura do painel."))?;
            st.version = format!("PostgreSQL {}", text(r.first()));
            st.uptime_secs = num(r.get(1));
            st.max_connections = num(r.get(2));
            st.metrics.push(metric(
                "connections",
                "Conexões",
                num(r.get(3)).unwrap_or(0.0),
                "count",
                false,
            ));
            st.metrics.push(metric(
                "active",
                "Executando agora",
                num(r.get(4)).unwrap_or(0.0),
                "count",
                false,
            ));
            st.metrics.push(metric(
                "idle_tx",
                "Paradas em transação",
                num(r.get(5)).unwrap_or(0.0),
                "count",
                false,
            ));
            st.metrics.push(metric(
                "waiting_locks",
                "Esperando trava",
                num(r.get(6)).unwrap_or(0.0),
                "count",
                false,
            ));
            let s = rows(
                &mut conn,
                "SELECT sum(xact_commit)::float8, sum(xact_rollback)::float8, sum(blks_hit)::float8, sum(blks_read)::float8,
                        sum(tup_returned + tup_fetched)::float8, sum(tup_inserted)::float8, sum(tup_updated)::float8,
                        sum(tup_deleted)::float8, sum(deadlocks)::float8, sum(temp_bytes)::float8
                 FROM pg_stat_database",
            )
            .await;
            if let Some(r) = s.first() {
                let names = [
                    ("commits", "Confirmações"),
                    ("rollbacks", "Desfeitas"),
                    ("cache_hit", "Leituras do cache"),
                    ("cache_miss", "Leituras do disco"),
                    ("rows_read", "Linhas lidas"),
                    ("rows_inserted", "Linhas inseridas"),
                    ("rows_updated", "Linhas alteradas"),
                    ("rows_deleted", "Linhas apagadas"),
                    ("deadlocks", "Impasses de trava"),
                    ("temp_bytes", "Arquivos temporários"),
                ];
                for (i, (k, l)) in names.iter().enumerate() {
                    let unit = if *k == "temp_bytes" { "bytes" } else { "count" };
                    st.metrics
                        .push(metric(k, l, num(r.get(i)).unwrap_or(0.0), unit, true));
                }
            }
            for r in rows(
                &mut conn,
                "SELECT datname::text, pg_database_size(oid)::float8 FROM pg_database
                 WHERE NOT datistemplate AND has_database_privilege(oid, 'CONNECT') ORDER BY 2 DESC LIMIT 12",
            )
            .await
            {
                st.sizes.push(NamedSize { name: text(r.first()), bytes: num(r.get(1)).unwrap_or(0.0) });
            }
            for r in rows(
                &mut conn,
                "SELECT name, setting || COALESCE(' ' || unit, '') FROM pg_settings
                 WHERE name IN ('shared_buffers', 'work_mem', 'maintenance_work_mem', 'effective_cache_size',
                                'max_connections', 'TimeZone', 'statement_timeout', 'wal_level', 'server_encoding')
                 ORDER BY name",
            )
            .await
            {
                st.settings.push((text(r.first()), pg_setting(&text(r.get(1)))));
            }
        }
        Dialect::Mysql => {
            let r = rows(&mut conn, "SELECT VERSION(), @@max_connections").await;
            if let Some(r) = r.first() {
                st.version = format!("MySQL {}", text(r.first()));
                st.max_connections = num(r.get(1));
            }
            let status = rows(&mut conn, "SHOW GLOBAL STATUS").await;
            let get = |k: &str| {
                status
                    .iter()
                    .find(|r| text(r.first()).eq_ignore_ascii_case(k))
                    .and_then(|r| num(r.get(1)))
            };
            st.uptime_secs = get("Uptime");
            let gauges = [
                ("connections", "Threads_connected", "Conexões"),
                ("active", "Threads_running", "Executando agora"),
                (
                    "waiting_locks",
                    "Innodb_row_lock_current_waits",
                    "Esperando trava",
                ),
            ];
            for (k, v, l) in gauges {
                if let Some(x) = get(v) {
                    st.metrics.push(metric(k, l, x, "count", false));
                }
            }
            let counters = [
                ("queries", "Questions", "Consultas", "count"),
                ("commits", "Com_commit", "Confirmações", "count"),
                ("rollbacks", "Com_rollback", "Desfeitas", "count"),
                ("rows_read", "Innodb_rows_read", "Linhas lidas", "count"),
                (
                    "rows_inserted",
                    "Innodb_rows_inserted",
                    "Linhas inseridas",
                    "count",
                ),
                (
                    "rows_updated",
                    "Innodb_rows_updated",
                    "Linhas alteradas",
                    "count",
                ),
                (
                    "rows_deleted",
                    "Innodb_rows_deleted",
                    "Linhas apagadas",
                    "count",
                ),
                (
                    "cache_hit",
                    "Innodb_buffer_pool_read_requests",
                    "Leituras do cache",
                    "count",
                ),
                (
                    "cache_miss",
                    "Innodb_buffer_pool_reads",
                    "Leituras do disco",
                    "count",
                ),
                ("net_in", "Bytes_received", "Rede recebida", "bytes"),
                ("net_out", "Bytes_sent", "Rede enviada", "bytes"),
                ("slow", "Slow_queries", "Consultas lentas", "count"),
                (
                    "deadlocks",
                    "Innodb_deadlocks",
                    "Impasses de trava",
                    "count",
                ),
            ];
            for (k, v, l, u) in counters {
                if let Some(x) = get(v) {
                    st.metrics.push(metric(k, l, x, u, true));
                }
            }
            if status.is_empty() {
                st.notes
                    .push("Esta conta não pode ler os contadores do servidor.".into());
            }
            for r in rows(
                &mut conn,
                "SELECT TABLE_SCHEMA, SUM(DATA_LENGTH + INDEX_LENGTH) FROM information_schema.TABLES
                 WHERE TABLE_SCHEMA NOT IN ('mysql', 'sys', 'performance_schema', 'information_schema')
                 GROUP BY TABLE_SCHEMA ORDER BY 2 DESC LIMIT 12",
            )
            .await
            {
                st.sizes.push(NamedSize { name: text(r.first()), bytes: num(r.get(1)).unwrap_or(0.0) });
            }
            for r in rows(
                &mut conn,
                "SELECT 'innodb_buffer_pool_size', @@innodb_buffer_pool_size UNION ALL
                 SELECT 'max_connections', @@max_connections UNION ALL
                 SELECT 'time_zone', @@time_zone UNION ALL
                 SELECT 'character_set_server', @@character_set_server UNION ALL
                 SELECT 'sql_mode', @@sql_mode UNION ALL
                 SELECT 'log_bin', @@log_bin UNION ALL
                 SELECT 'long_query_time', @@long_query_time",
            )
            .await
            {
                let k = text(r.first());
                let v = text(r.get(1));
                let v = if k == "innodb_buffer_pool_size" {
                    v.parse::<f64>().map(human_bytes).unwrap_or(v)
                } else {
                    v
                };
                st.settings.push((k, v));
            }
        }
        Dialect::Clickhouse => {
            let r = rows(&mut conn, "SELECT version(), uptime()").await;
            if let Some(r) = r.first() {
                st.version = format!("ClickHouse {}", text(r.first()));
                st.uptime_secs = num(r.get(1));
            }
            let gauges = rows(
                &mut conn,
                "SELECT metric, value FROM system.metrics
                 WHERE metric IN ('Query', 'TCPConnection', 'HTTPConnection', 'MemoryTracking', 'Merge', 'PartMutation')",
            )
            .await;
            let g = |k: &str| {
                gauges
                    .iter()
                    .find(|r| text(r.first()) == k)
                    .and_then(|r| num(r.get(1)))
            };
            let conns = g("TCPConnection").unwrap_or(0.0) + g("HTTPConnection").unwrap_or(0.0);
            st.metrics
                .push(metric("connections", "Conexões", conns, "count", false));
            st.metrics.push(metric(
                "active",
                "Consultas rodando",
                g("Query").unwrap_or(0.0),
                "count",
                false,
            ));
            if let Some(m) = g("MemoryTracking") {
                st.metrics
                    .push(metric("memory", "Memória em uso", m, "bytes", false));
            }
            st.metrics.push(metric(
                "merges",
                "Fusões de partes",
                g("Merge").unwrap_or(0.0),
                "count",
                false,
            ));
            st.metrics.push(metric(
                "mutations",
                "Alterações em andamento",
                g("PartMutation").unwrap_or(0.0),
                "count",
                false,
            ));
            let events = rows(
                &mut conn,
                "SELECT event, value FROM system.events
                 WHERE event IN ('Query', 'SelectQuery', 'InsertQuery', 'FailedQuery', 'InsertedRows',
                                 'SelectedRows', 'NetworkReceiveBytes', 'NetworkSendBytes',
                                 'MarkCacheHits', 'MarkCacheMisses', 'ReadCompressedBytes')",
            )
            .await;
            let e = |k: &str| {
                events
                    .iter()
                    .find(|r| text(r.first()) == k)
                    .and_then(|r| num(r.get(1)))
            };
            let counters = [
                ("queries", "Query", "Consultas", "count"),
                ("selects", "SelectQuery", "Leituras", "count"),
                ("inserts", "InsertQuery", "Inserções", "count"),
                ("failed", "FailedQuery", "Consultas com erro", "count"),
                ("rows_read", "SelectedRows", "Linhas lidas", "count"),
                ("rows_inserted", "InsertedRows", "Linhas inseridas", "count"),
                ("cache_hit", "MarkCacheHits", "Leituras do cache", "count"),
                (
                    "cache_miss",
                    "MarkCacheMisses",
                    "Leituras do disco",
                    "count",
                ),
                ("disk_read", "ReadCompressedBytes", "Lido do disco", "bytes"),
                ("net_in", "NetworkReceiveBytes", "Rede recebida", "bytes"),
                ("net_out", "NetworkSendBytes", "Rede enviada", "bytes"),
            ];
            for (k, v, l, u) in counters {
                // ClickHouse leaves out events that never happened.
                st.metrics.push(metric(k, l, e(v).unwrap_or(0.0), u, true));
            }
            for r in rows(
                &mut conn,
                "SELECT database, toFloat64(sum(bytes_on_disk)) FROM system.parts WHERE active
                 GROUP BY database ORDER BY 2 DESC LIMIT 12",
            )
            .await
            {
                st.sizes.push(NamedSize {
                    name: text(r.first()),
                    bytes: num(r.get(1)).unwrap_or(0.0),
                });
            }
            for r in rows(
                &mut conn,
                "SELECT name, value FROM system.settings
                 WHERE name IN ('max_memory_usage', 'max_threads', 'max_execution_time', 'readonly', 'session_timezone')
                 ORDER BY name",
            )
            .await
            {
                st.settings.push((text(r.first()), text(r.get(1))));
            }
        }
        Dialect::Sqlite => {
            let r = rows(
                &mut conn,
                "SELECT sqlite_version(), (SELECT page_count FROM pragma_page_count()), (SELECT page_size FROM pragma_page_size()),
                        (SELECT freelist_count FROM pragma_freelist_count()), (SELECT journal_mode FROM pragma_journal_mode()),
                        (SELECT foreign_keys FROM pragma_foreign_keys()), (SELECT auto_vacuum FROM pragma_auto_vacuum()),
                        (SELECT encoding FROM pragma_encoding())",
            )
            .await;
            if let Some(r) = r.first() {
                st.version = format!("SQLite {}", text(r.first()));
                let pages = num(r.get(1)).unwrap_or(0.0);
                let size = num(r.get(2)).unwrap_or(0.0);
                let free = num(r.get(3)).unwrap_or(0.0);
                st.metrics.push(metric(
                    "file_size",
                    "Tamanho do arquivo",
                    pages * size,
                    "bytes",
                    false,
                ));
                st.metrics.push(metric(
                    "free_space",
                    "Espaço livre no arquivo",
                    free * size,
                    "bytes",
                    false,
                ));
                st.sizes.push(NamedSize {
                    name: "main".into(),
                    bytes: pages * size,
                });
                st.settings.push(("journal_mode".into(), text(r.get(4))));
                st.settings.push((
                    "foreign_keys".into(),
                    if text(r.get(5)) == "1" {
                        "ligado".into()
                    } else {
                        "desligado".into()
                    },
                ));
                st.settings.push((
                    "auto_vacuum".into(),
                    match text(r.get(6)).as_str() {
                        "1" => "full".into(),
                        "2" => "incremental".into(),
                        _ => "desligado".into(),
                    },
                ));
                st.settings.push(("encoding".into(), text(r.get(7))));
                st.settings.push(("page_size".into(), human_bytes(size)));
            }
        }
    }
    Ok(st)
}

/// `16384 8kB` (pages of 8 kB) reads better as `128 MB`.
fn pg_setting(v: &str) -> String {
    let mut it = v.splitn(2, ' ');
    let n = it.next().unwrap_or("");
    let unit = it.next().unwrap_or("");
    let Ok(x) = n.parse::<f64>() else {
        return v.to_string();
    };
    let mult = match unit {
        "8kB" => 8192.0,
        "kB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        "B" => 1.0,
        "ms" if x >= 1000.0 => return format!("{} s", x / 1000.0),
        "ms" | "s" | "min" => return format!("{n} {unit}"),
        "" => return n.to_string(),
        _ => return v.to_string(),
    };
    human_bytes(x * mult)
}

pub fn human_bytes(b: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 {
        format!("{:.0} {}", v, units[i])
    } else {
        format!("{:.1} {}", v, units[i]).replace('.', ",")
    }
}

// ================================================================= users

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DbUser {
    pub name: String,
    /// MySQL's host part (`%`, `localhost`).
    pub host: Option<String>,
    /// The account can sign in; otherwise it is a role that groups privileges.
    pub can_login: bool,
    pub superuser: bool,
    /// Short facts: "cria bancos", "expira em ...", "bloqueado".
    pub flags: Vec<String>,
    pub member_of: Vec<String>,
    pub comment: Option<String>,
    /// The account this connection uses.
    pub current: bool,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct UserList {
    pub users: Vec<DbUser>,
    /// The connection may only see itself.
    pub limited: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Privilege {
    /// server | database | schema | table | role
    pub scope: String,
    /// `loja`, `loja.pedidos`; empty for the whole server.
    pub object: String,
    pub privileges: Vec<String>,
    pub grantable: bool,
}

pub async fn users(pool: &Pool) -> Result<UserList> {
    let d = pool.dialect();
    let mut conn = pool.acquire().await?;
    let mut out = UserList::default();
    match d {
        Dialect::Postgres => {
            let me = rows(&mut conn, "SELECT current_user::text").await;
            let me = me.first().map(|r| text(r.first())).unwrap_or_default();
            for r in rows(
                &mut conn,
                "SELECT r.rolname::text, r.rolcanlogin, r.rolsuper, r.rolcreatedb, r.rolcreaterole, r.rolreplication,
                        r.rolvaliduntil::text, r.rolconnlimit,
                        ARRAY(SELECT b.rolname::text FROM pg_auth_members m JOIN pg_roles b ON b.oid = m.roleid
                              WHERE m.member = r.oid ORDER BY 1),
                        shobj_description(r.oid, 'pg_authid')
                 FROM pg_roles r WHERE r.rolname !~ '^pg_' ORDER BY r.rolcanlogin DESC, r.rolname",
            )
            .await
            {
                let yes = |i: usize| matches!(r.get(i), Some(Value::Bool(true)));
                let mut flags = vec![];
                if yes(3) {
                    flags.push("cria bancos".to_string());
                }
                if yes(4) {
                    flags.push("cria usuários".to_string());
                }
                if yes(5) {
                    flags.push("replicação".to_string());
                }
                let until = text(r.get(6));
                if !until.is_empty() && until != "infinity" {
                    flags.push(format!("senha vale até {}", until.chars().take(10).collect::<String>()));
                }
                if let Some(n) = num(r.get(7)).filter(|n| *n >= 0.0) {
                    flags.push(format!("até {n} conexões"));
                }
                let name = text(r.first());
                out.users.push(DbUser {
                    current: name == me,
                    name,
                    host: None,
                    can_login: yes(1),
                    superuser: yes(2),
                    flags,
                    member_of: match r.get(8) {
                        Some(Value::Array(a)) => a.iter().map(|v| text(Some(v))).collect(),
                        Some(Value::String(s)) => s
                            .trim_matches(|c| c == '{' || c == '}')
                            .split(',')
                            .filter(|x| !x.is_empty())
                            .map(|x| x.trim_matches('"').to_string())
                            .collect(),
                        _ => vec![],
                    },
                    comment: Some(text(r.get(9))).filter(|s| !s.is_empty()),
                });
            }
        }
        Dialect::Mysql => {
            let me = rows(&mut conn, "SELECT CURRENT_USER()").await;
            let me = me.first().map(|r| text(r.first())).unwrap_or_default();
            let all = conn
                .fetch(
                    "SELECT User, Host, account_locked, password_expired, Super_priv, Create_user_priv,
                            (SELECT GROUP_CONCAT(CONCAT(r.FROM_USER, '@', r.FROM_HOST) ORDER BY r.FROM_USER SEPARATOR ',')
                             FROM mysql.role_edges r WHERE r.TO_USER = u.User AND r.TO_HOST = u.Host),
                            authentication_string = '' AND account_locked = 'Y'
                     FROM mysql.user u
                     WHERE User NOT IN ('mysql.sys', 'mysql.session', 'mysql.infoschema')
                     ORDER BY User, Host",
                    10_000,
                )
                .await;
            match all {
                Ok(list) => {
                    for r in list {
                        let name = text(r.first());
                        let host = text(r.get(1));
                        let mut flags = vec![];
                        let role = text(r.get(7)) == "1";
                        if text(r.get(2)) == "Y" && !role {
                            flags.push("bloqueado".into());
                        }
                        if text(r.get(3)) == "Y" {
                            flags.push("senha expirada".into());
                        }
                        if text(r.get(5)) == "Y" {
                            flags.push("cria usuários".into());
                        }
                        out.users.push(DbUser {
                            current: format!("{name}@{host}") == me,
                            name,
                            host: Some(host),
                            can_login: !role,
                            superuser: text(r.get(4)) == "Y",
                            flags,
                            member_of: text(r.get(6))
                                .split(',')
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect(),
                            comment: None,
                        });
                    }
                }
                Err(_) => {
                    // Without access to mysql.user an account sees only itself.
                    let (name, host) = me.split_once('@').unwrap_or((&me, "%"));
                    out.limited = true;
                    out.note = Some(
                        "Esta conta não pode ler a lista de usuários (tabela mysql.user). Aparece só ela mesma.".into(),
                    );
                    out.users.push(DbUser {
                        name: name.into(),
                        host: Some(host.into()),
                        can_login: true,
                        current: true,
                        ..Default::default()
                    });
                }
            }
        }
        Dialect::Clickhouse => {
            let me = rows(&mut conn, "SELECT currentUser()").await;
            let me = me.first().map(|r| text(r.first())).unwrap_or_default();
            let list = conn
                .fetch(
                    "SELECT name, 1, replaceRegexpAll(toString(auth_type), '[^a-z0-9_,]', ''), arrayStringConcat(host_ip, ', '), arrayStringConcat(host_names, ', '),
                            arrayStringConcat(default_roles_list, ',')
                     FROM system.users
                     UNION ALL SELECT name, 0, '', '', '', '' FROM system.roles
                     ORDER BY 2 DESC, 1",
                    10_000,
                )
                .await;
            match list {
                Ok(list) => {
                    for r in list {
                        let name = text(r.first());
                        let login = text(r.get(1)) == "1";
                        let mut flags = vec![];
                        let ips = text(r.get(3));
                        let hosts = text(r.get(4));
                        if login && ips != "::/0" && !(ips.is_empty() && hosts.is_empty()) {
                            flags.push(format!(
                                "entra só de {}",
                                [ips, hosts]
                                    .iter()
                                    .filter(|s| !s.is_empty())
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ));
                        }
                        let auth = text(r.get(2));
                        if !auth.is_empty()
                            && auth != "sha256_password"
                            && auth != "double_sha1_password"
                        {
                            flags.push(format!("senha: {auth}"));
                        }
                        out.users.push(DbUser {
                            current: name == me,
                            name,
                            host: None,
                            can_login: login,
                            superuser: false,
                            flags,
                            member_of: text(r.get(5))
                                .split(',')
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect(),
                            comment: None,
                        });
                    }
                }
                Err(e) => {
                    out.limited = true;
                    out.note = Some(
                        if e.message.contains("ACCESS_DENIED")
                            || e.message.contains("Not enough privileges")
                        {
                            "Esta conta não pode listar usuários (precisa do privilégio SHOW USERS).".into()
                        } else {
                            format!("Não deu para ler a lista de usuários: {}", e.message)
                        },
                    );
                    out.users.push(DbUser {
                        name: me,
                        can_login: true,
                        current: true,
                        ..Default::default()
                    });
                }
            }
        }
        Dialect::Sqlite => {
            out.note =
                Some("O SQLite não tem usuários: quem pode abrir o arquivo pode tudo.".into());
        }
    }
    Ok(out)
}

/// What an account may do, grouped by object.
pub async fn privileges(pool: &Pool, name: &str, host: Option<&str>) -> Result<Vec<Privilege>> {
    let d = pool.dialect();
    let mut conn = pool.acquire().await?;
    let mut out: Vec<Privilege> = vec![];
    let mut add = |scope: &str, object: String, privilege: String, grantable: bool| {
        if let Some(p) = out
            .iter_mut()
            .find(|p| p.scope == scope && p.object == object && p.grantable == grantable)
        {
            if !p.privileges.contains(&privilege) {
                p.privileges.push(privilege);
            }
        } else {
            out.push(Privilege {
                scope: scope.into(),
                object,
                privileges: vec![privilege],
                grantable,
            });
        }
    };
    match d {
        Dialect::Postgres => {
            let role = string_literal(name, d);
            let sql = format!(
                "WITH me AS (SELECT oid FROM pg_roles WHERE rolname = {role})
                 SELECT 'database', datname::text, a.privilege_type, a.is_grantable
                 FROM pg_database, aclexplode(datacl) a, me WHERE a.grantee = me.oid
                 UNION ALL
                 SELECT 'schema', nspname::text, a.privilege_type, a.is_grantable
                 FROM pg_namespace, aclexplode(nspacl) a, me WHERE a.grantee = me.oid
                 UNION ALL
                 SELECT 'table', n.nspname || '.' || c.relname, a.privilege_type, a.is_grantable
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace, aclexplode(c.relacl) a, me
                 WHERE a.grantee = me.oid AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
                   AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                 UNION ALL
                 SELECT 'owner', n.nspname || '.' || c.relname, 'dono', true
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace, me
                 WHERE c.relowner = me.oid AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
                   AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                 ORDER BY 1, 2, 3"
            );
            let list = conn
                .fetch(&sql, 50_000)
                .await
                .map_err(|e| anyhow!("{}", e.message))?;
            let mut owned = vec![];
            for r in list {
                let scope = text(r.first());
                if scope == "owner" {
                    owned.push(text(r.get(1)));
                    continue;
                }
                add(
                    &scope,
                    text(r.get(1)),
                    text(r.get(2)),
                    matches!(r.get(3), Some(Value::Bool(true))),
                );
            }
            if !owned.is_empty() {
                out.push(Privilege {
                    scope: "owner".into(),
                    object: owned.join(", "),
                    privileges: vec!["dono".into()],
                    grantable: true,
                });
            }
        }
        Dialect::Mysql => {
            let who = format!(
                "{}@{}",
                string_literal(name, d),
                string_literal(host.unwrap_or("%"), d)
            );
            let lines = conn
                .fetch(&format!("SHOW GRANTS FOR {who}"), 10_000)
                .await
                .map_err(|e| anyhow!("{}", e.message))?;
            for r in lines {
                for p in parse_mysql_grant(&text(r.first())) {
                    out.push(p);
                }
            }
        }
        Dialect::Clickhouse => {
            let sql = format!(
                "SELECT access_type, database, table, column, grant_option, is_partial_revoke
                 FROM system.grants WHERE user_name = {n} OR role_name = {n}
                 ORDER BY database NULLS FIRST, table NULLS FIRST, access_type",
                n = string_literal(name, d)
            );
            let list = conn
                .fetch(&sql, 50_000)
                .await
                .map_err(|e| anyhow!("{}", e.message))?;
            for r in list {
                let db = text(r.get(1));
                let tb = text(r.get(2));
                let col = text(r.get(3));
                let (scope, object) = match (db.is_empty(), tb.is_empty()) {
                    (true, _) => ("server", String::new()),
                    (false, true) => ("database", db),
                    (false, false) => ("table", format!("{db}.{tb}")),
                };
                let mut privilege = text(r.first());
                if !col.is_empty() {
                    privilege = format!("{privilege}({col})");
                }
                if text(r.get(5)) == "1" {
                    privilege = format!("sem {privilege}");
                }
                add(scope, object, privilege, text(r.get(4)) == "1");
            }
            let roles = conn
                .fetch(
                    &format!(
                        "SELECT granted_role_name, with_admin_option FROM system.role_grants WHERE user_name = {n} OR role_name = {n}",
                        n = string_literal(name, d)
                    ),
                    10_000,
                )
                .await
                .unwrap_or_default();
            for r in roles {
                add(
                    "role",
                    text(r.first()),
                    "papel".into(),
                    text(r.get(1)) == "1",
                );
            }
        }
        Dialect::Sqlite => {}
    }
    Ok(out)
}

/// `GRANT SELECT, INSERT ON `loja`.* TO `u`@`%` WITH GRANT OPTION`
fn parse_mysql_grant(line: &str) -> Vec<Privilege> {
    let Some(rest) = line.strip_prefix("GRANT ") else {
        return vec![];
    };
    let grantable = rest.contains(" WITH GRANT OPTION") || rest.contains(" WITH ADMIN OPTION");
    let Some(on) = rest.find(" ON ") else {
        // A role: GRANT `leitor`@`%` TO `u`@`%`
        let roles = rest.split(" TO ").next().unwrap_or("");
        return roles
            .split(',')
            .map(|r| Privilege {
                scope: "role".into(),
                object: r.trim().replace('`', ""),
                privileges: vec!["papel".into()],
                grantable,
            })
            .collect();
    };
    let privs = split_top(&rest[..on]);
    let after = &rest[on + 4..];
    let target = after.split(" TO ").next().unwrap_or("").trim();
    let target = target
        .strip_prefix("PROCEDURE ")
        .or_else(|| target.strip_prefix("FUNCTION "))
        .unwrap_or(target);
    let clean = target.replace('`', "");
    let (scope, object) = if clean == "*.*" {
        ("server", String::new())
    } else if let Some(db) = clean.strip_suffix(".*") {
        ("database", db.to_string())
    } else {
        ("table", clean)
    };
    vec![Privilege {
        scope: scope.into(),
        object,
        privileges: privs
            .into_iter()
            .filter(|p| p != "USAGE" || scope != "server")
            .collect(),
        grantable,
    }]
    .into_iter()
    .filter(|p| !p.privileges.is_empty())
    .collect()
}

// ----------------------------------------------------------- user changes

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", tag = "action")]
pub enum UserChange {
    /// A new account; `login` false makes a role (PostgreSQL, ClickHouse).
    Create {
        name: String,
        #[serde(default)]
        host: Option<String>,
        #[serde(default)]
        password: Option<String>,
        #[serde(default = "yes")]
        login: bool,
        /// PostgreSQL: CREATEDB, CREATEROLE.
        #[serde(default)]
        options: Vec<String>,
    },
    Password {
        name: String,
        #[serde(default)]
        host: Option<String>,
        password: String,
    },
    Drop {
        name: String,
        #[serde(default)]
        host: Option<String>,
    },
    Grant {
        name: String,
        #[serde(default)]
        host: Option<String>,
        privileges: Vec<String>,
        /// server | database | schema | schema_tables | table
        scope: String,
        #[serde(default)]
        object: String,
        #[serde(default)]
        grantable: bool,
        /// Take them away instead.
        #[serde(default)]
        revoke: bool,
    },
    Role {
        name: String,
        #[serde(default)]
        host: Option<String>,
        role: String,
        #[serde(default)]
        revoke: bool,
    },
}

/// The statements for a change, and the same ones with the password hidden.
pub fn user_plan(c: &UserChange, d: Dialect) -> Result<(Vec<String>, Vec<String>)> {
    let ident = |s: &str| quote_ident(s, d);
    let who = |name: &str, host: &Option<String>| match d {
        Dialect::Mysql => format!(
            "{}@{}",
            string_literal(name, d),
            string_literal(host.as_deref().filter(|h| !h.is_empty()).unwrap_or("%"), d)
        ),
        _ => ident(name),
    };
    let pw = |p: &str| string_literal(p, d);
    const HIDDEN: &str = "'••••••'";
    let need_name = |n: &str| {
        if n.trim().is_empty() {
            Err(anyhow!("Escreva o nome do usuário."))
        } else {
            Ok(())
        }
    };
    let mut real = vec![];
    let mut shown = vec![];
    match c {
        UserChange::Create {
            name,
            host,
            password,
            login,
            options,
        } => {
            need_name(name)?;
            let w = who(name, host);
            let p = password.as_deref().filter(|p| !p.is_empty());
            match d {
                Dialect::Postgres => {
                    let mut opts = vec![if *login { "LOGIN" } else { "NOLOGIN" }.to_string()];
                    for o in options {
                        match o.as_str() {
                            "CREATEDB" | "CREATEROLE" | "REPLICATION" | "SUPERUSER" | "INHERIT"
                            | "NOINHERIT" | "BYPASSRLS" => opts.push(o.clone()),
                            other => return Err(anyhow!("Opção desconhecida: {other}")),
                        }
                    }
                    let base = format!("CREATE ROLE {w} WITH {}", opts.join(" "));
                    match p {
                        Some(p) => {
                            real.push(format!("{base} PASSWORD {}", pw(p)));
                            shown.push(format!("{base} PASSWORD {HIDDEN}"));
                        }
                        None => {
                            real.push(base.clone());
                            shown.push(base);
                        }
                    }
                }
                Dialect::Mysql => {
                    let kw = if *login { "CREATE USER" } else { "CREATE ROLE" };
                    match (p, login) {
                        (Some(p), true) => {
                            real.push(format!("{kw} {w} IDENTIFIED BY {}", pw(p)));
                            shown.push(format!("{kw} {w} IDENTIFIED BY {HIDDEN}"));
                        }
                        _ => {
                            real.push(format!("{kw} {w}"));
                            shown.push(format!("{kw} {w}"));
                        }
                    }
                }
                Dialect::Clickhouse => {
                    if !*login {
                        real.push(format!("CREATE ROLE {w}"));
                        shown.push(format!("CREATE ROLE {w}"));
                    } else {
                        match p {
                            Some(p) => {
                                real.push(format!(
                                    "CREATE USER {w} IDENTIFIED WITH sha256_password BY {}",
                                    pw(p)
                                ));
                                shown.push(format!(
                                    "CREATE USER {w} IDENTIFIED WITH sha256_password BY {HIDDEN}"
                                ));
                            }
                            None => {
                                real.push(format!("CREATE USER {w} IDENTIFIED WITH no_password"));
                                shown.push(format!("CREATE USER {w} IDENTIFIED WITH no_password"));
                            }
                        }
                    }
                }
                Dialect::Sqlite => return Err(anyhow!("O SQLite não tem usuários.")),
            }
        }
        UserChange::Password {
            name,
            host,
            password,
        } => {
            need_name(name)?;
            if password.is_empty() {
                return Err(anyhow!("Escreva a nova senha."));
            }
            let w = who(name, host);
            let (r, s) = match d {
                Dialect::Postgres => (
                    format!("ALTER ROLE {w} WITH PASSWORD {}", pw(password)),
                    format!("ALTER ROLE {w} WITH PASSWORD {HIDDEN}"),
                ),
                Dialect::Mysql => (
                    format!("ALTER USER {w} IDENTIFIED BY {}", pw(password)),
                    format!("ALTER USER {w} IDENTIFIED BY {HIDDEN}"),
                ),
                Dialect::Clickhouse => (
                    format!(
                        "ALTER USER {w} IDENTIFIED WITH sha256_password BY {}",
                        pw(password)
                    ),
                    format!("ALTER USER {w} IDENTIFIED WITH sha256_password BY {HIDDEN}"),
                ),
                Dialect::Sqlite => return Err(anyhow!("O SQLite não tem usuários.")),
            };
            real.push(r);
            shown.push(s);
        }
        UserChange::Drop { name, host } => {
            need_name(name)?;
            let w = who(name, host);
            let s = match d {
                Dialect::Postgres => format!("DROP ROLE {w}"),
                Dialect::Mysql | Dialect::Clickhouse => format!("DROP USER {w}"),
                Dialect::Sqlite => return Err(anyhow!("O SQLite não tem usuários.")),
            };
            real.push(s.clone());
            shown.push(s);
        }
        UserChange::Grant {
            name,
            host,
            privileges,
            scope,
            object,
            grantable,
            revoke,
        } => {
            need_name(name)?;
            if privileges.is_empty() {
                return Err(anyhow!("Marque pelo menos um privilégio."));
            }
            for p in privileges {
                // Keywords only: they go into the statement as they are.
                if !p
                    .chars()
                    .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '_')
                {
                    return Err(anyhow!("Privilégio inválido: {p}"));
                }
            }
            let w = who(name, host);
            let privs = privileges.join(", ");
            let qualified = |o: &str| {
                o.split_once('.')
                    .map(|(a, b)| format!("{}.{}", ident(a), ident(b)))
                    .unwrap_or_else(|| ident(o))
            };
            let target = match (d, scope.as_str()) {
                (Dialect::Postgres, "database") => format!("DATABASE {}", ident(object)),
                (Dialect::Postgres, "schema") => format!("SCHEMA {}", ident(object)),
                (Dialect::Postgres, "schema_tables") => {
                    format!("ALL TABLES IN SCHEMA {}", ident(object))
                }
                (Dialect::Postgres, "schema_sequences") => {
                    format!("ALL SEQUENCES IN SCHEMA {}", ident(object))
                }
                (Dialect::Postgres, "table") => format!("TABLE {}", qualified(object)),
                (Dialect::Postgres, other) => return Err(anyhow!("Alcance desconhecido: {other}")),
                (_, "server") => "*.*".to_string(),
                (_, "database" | "schema" | "schema_tables") => format!("{}.*", ident(object)),
                (_, "table") => qualified(object),
                (_, other) => return Err(anyhow!("Alcance desconhecido: {other}")),
            };
            let s = if *revoke {
                match d {
                    Dialect::Postgres if *grantable => {
                        format!("REVOKE GRANT OPTION FOR {privs} ON {target} FROM {w}")
                    }
                    _ => format!("REVOKE {privs} ON {target} FROM {w}"),
                }
            } else {
                format!(
                    "GRANT {privs} ON {target} TO {w}{}",
                    if *grantable { " WITH GRANT OPTION" } else { "" }
                )
            };
            real.push(s.clone());
            shown.push(s);
        }
        UserChange::Role {
            name,
            host,
            role,
            revoke,
        } => {
            need_name(name)?;
            let w = who(name, host);
            let r = match d {
                Dialect::Mysql => {
                    let (rn, rh) = role.split_once('@').unwrap_or((role, "%"));
                    who(rn, &Some(rh.to_string()))
                }
                _ => ident(role),
            };
            let s = if *revoke {
                format!("REVOKE {r} FROM {w}")
            } else {
                format!("GRANT {r} TO {w}")
            };
            real.push(s.clone());
            shown.push(s);
        }
    }
    Ok((real, shown))
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct UserChangeResult {
    /// The statements, with any password hidden.
    pub statements: Vec<String>,
    pub done: bool,
}

pub async fn change_user(pool: &Pool, c: &UserChange, dry_run: bool) -> Result<UserChangeResult> {
    let (real, shown) = user_plan(c, pool.dialect())?;
    if !dry_run {
        let mut conn = pool.acquire().await?;
        for (i, s) in real.iter().enumerate() {
            conn.run_statement(s)
                .await
                .map_err(|e| anyhow!("{}\n{}", e.message, shown[i]))?;
        }
    }
    Ok(UserChangeResult {
        statements: shown,
        done: !dry_run,
    })
}

// ================================================================= tests

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ConstraintMeta;

    fn table(name: &str, refs: &[&str]) -> TableDetails {
        TableDetails {
            schema: "s".into(),
            name: name.into(),
            constraints: refs
                .iter()
                .map(|r| ConstraintMeta {
                    name: format!("{name}_{r}"),
                    kind: "foreign".into(),
                    ref_table: Some(r.to_string()),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn tables_come_after_what_they_point_to() {
        let t = vec![
            table("itens", &["pedidos", "produtos"]),
            table("pedidos", &["clientes"]),
            table("clientes", &[]),
            table("produtos", &[]),
            table("arvore", &["arvore"]),
        ];
        let names: Vec<&str> = by_dependency(&t)
            .iter()
            .map(|&i| t[i].name.as_str())
            .collect();
        assert_eq!(
            names,
            ["clientes", "pedidos", "produtos", "itens", "arvore"]
        );
        let cycle = vec![table("a", &["b"]), table("b", &["a"]), table("c", &[])];
        let names: Vec<&str> = by_dependency(&cycle)
            .iter()
            .map(|&i| cycle[i].name.as_str())
            .collect();
        assert_eq!(names, ["c", "a", "b"]);
    }

    #[test]
    fn clickhouse_composites_read_back() {
        let v = serde_json::json!(["a", "b'c"]);
        assert_eq!(ch_composite(&v, "Array(String)").unwrap(), "['a', 'b\\'c']");
        let m = serde_json::json!({"k": "v"});
        assert_eq!(
            ch_composite(&m, "Map(String, String)").unwrap(),
            "{'k': 'v'}"
        );
        let t = serde_json::json!({"a": 1, "b": "x"});
        assert_eq!(
            ch_composite(&t, "Tuple(a Int32, b String)").unwrap(),
            "(1, 'x')"
        );
        let n = serde_json::json!([[1, 2], [3]]);
        assert_eq!(
            ch_composite(&n, "Array(Array(UInt8))").unwrap(),
            "[[1, 2], [3]]"
        );
        assert!(ch_composite(&serde_json::json!("x"), "String").is_none());
    }

    #[test]
    fn user_statements_hide_the_password() {
        let c = UserChange::Create {
            name: "ana".into(),
            host: None,
            password: Some("se'gredo".into()),
            login: true,
            options: vec!["CREATEDB".into()],
        };
        let (real, shown) = user_plan(&c, Dialect::Postgres).unwrap();
        assert_eq!(
            real[0],
            "CREATE ROLE ana WITH LOGIN CREATEDB PASSWORD 'se''gredo'"
        );
        assert_eq!(
            shown[0],
            "CREATE ROLE ana WITH LOGIN CREATEDB PASSWORD '••••••'"
        );
        let (real, _) = user_plan(&c, Dialect::Mysql).unwrap();
        assert_eq!(real[0], "CREATE USER 'ana'@'%' IDENTIFIED BY 'se''gredo'");
        let g = UserChange::Grant {
            name: "ana".into(),
            host: Some("localhost".into()),
            privileges: vec!["SELECT".into(), "INSERT".into()],
            scope: "database".into(),
            object: "loja".into(),
            grantable: false,
            revoke: false,
        };
        assert_eq!(
            user_plan(&g, Dialect::Mysql).unwrap().0[0],
            "GRANT SELECT, INSERT ON `loja`.* TO 'ana'@'localhost'"
        );
        let bad = UserChange::Grant {
            name: "ana".into(),
            host: None,
            privileges: vec!["SELECT; DROP".into()],
            scope: "table".into(),
            object: "a.b".into(),
            grantable: false,
            revoke: false,
        };
        assert!(user_plan(&bad, Dialect::Postgres).is_err());
    }

    #[test]
    fn mysql_grant_lines_become_privileges() {
        let p = parse_mysql_grant("GRANT SELECT, INSERT, UPDATE (`nome`, `email`) ON `loja`.`clientes` TO `ana`@`%` WITH GRANT OPTION");
        assert_eq!(p[0].scope, "table");
        assert_eq!(p[0].object, "loja.clientes");
        assert_eq!(
            p[0].privileges,
            ["SELECT", "INSERT", "UPDATE (`nome`, `email`)"]
        );
        assert!(p[0].grantable);
        assert!(parse_mysql_grant("GRANT USAGE ON *.* TO `ana`@`%`").is_empty());
        let r = parse_mysql_grant("GRANT `leitor`@`%` TO `ana`@`%`");
        assert_eq!(r[0].scope, "role");
        assert_eq!(r[0].object, "leitor@%");
        assert_eq!(human_bytes(1536.0), "1,5 KB");
        assert_eq!(pg_setting("16384 8kB"), "128 MB");
    }

    #[test]
    fn mysql_definer_is_dropped() {
        let s = "CREATE ALGORITHM=UNDEFINED DEFINER=`sonda`@`%` SQL SECURITY DEFINER VIEW `v` AS select 1";
        assert_eq!(
            clean_code(s, Dialect::Mysql),
            "CREATE ALGORITHM=UNDEFINED SQL SECURITY DEFINER VIEW `v` AS select 1"
        );
    }
}
