//! An SQL copy of a schema that the app can load back (backup and restore).

use std::collections::{BTreeMap, HashSet};
use std::io::Write;

use anyhow::{anyhow, Result};
use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::application::ports::{Database, RowSink, Session};
use crate::application::rows::{rows, text};
use crate::domain::model::{ColumnInfo, TableDetails};
use crate::domain::sql::ddl::pg_table_ddl;
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::{place_parts, qualified, quote_ident};
use crate::domain::sql::split::Dialect;
use crate::domain::transfer::{self, Family};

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

pub fn yes() -> bool {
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
    /// Rows written of each table.
    #[serde(skip)]
    #[ts(skip)]
    pub counts: BTreeMap<String, u64>,
}

/// Rows per `INSERT`: big enough to load fast, small enough for any server.
const BATCH: usize = 200;

struct Inserts<'a, W: Write> {
    w: &'a mut W,
    dialect: Dialect,
    /// The server takes one row in each INSERT.
    single: bool,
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
        if self.single {
            for row in &self.buf {
                writeln!(self.w, "{} {row};", self.head)?;
            }
        } else {
            writeln!(self.w, "{}\n{};", self.head, self.buf.join(",\n"))?;
        }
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
pub fn split_top(s: &str) -> Vec<String> {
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
        // The database goes in a USE: SQL Server refuses it in front of code.
        Dialect::Sqlserver => {
            let owner = place_parts(schema).pop().unwrap_or_default();
            format!("{}.{}", q(&owner, d), q(name, d))
        }
        _ => qualified(schema, name, d),
    }
}

fn source(schema: &str, name: &str, d: Dialect) -> String {
    if d == Dialect::Sqlite && (schema.is_empty() || schema == "main") {
        return q(name, d);
    }
    qualified(schema, name, d)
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
pub async fn dump<W: Write + Send>(
    pool: &dyn Database,
    o: &DumpOptions,
    w: W,
) -> Result<DumpSummary> {
    let mut conn = pool.acquire().await?;
    dump_on(pool, &mut conn, o, w).await
}

/// The same, reading the rows on a connection that the caller prepared, such
/// as one that sees a single moment of the database.
pub async fn dump_on<W: Write + Send>(
    pool: &dyn Database,
    conn: &mut Session,
    o: &DumpOptions,
    mut w: W,
) -> Result<DumpSummary> {
    let d = pool.dialect();
    let schema = o.schema.as_str();
    let objects = pool.objects(schema).await?;
    let wanted = |n: &str| o.tables.is_empty() || o.tables.iter().any(|t| t == n);
    let mut sum = DumpSummary::default();
    for t in &o.tables {
        if !objects.iter().any(|x| &x.name == t) {
            sum.notes.push(crate::trf!(
                "{t} não existe mais em {schema}.",
                "{t} no longer exists in {schema}."
            ));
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
                ) || d.over_jdbc()
                    && matches!(x.kind.as_str(), "sequence" | "package" | "synonym" | "type")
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
        sum.notes.push(crate::trf!(
            "Ficaram de fora porque dependem de outro servidor: {}.",
            "Left out because they depend on another server: {}.",
            skipped.join(", ")
        ));
    }
    let events: Vec<&str> = objects
        .iter()
        .filter(|x| x.kind == "event" && o.tables.is_empty())
        .map(|x| x.name.as_str())
        .collect();
    if o.code && !events.is_empty() {
        sum.notes.push(crate::trf!(
            "Os eventos agendados não entram no backup: {}.",
            "Scheduled events are not included in the backup: {}.",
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
            Err(e) => sum.notes.push(crate::trf!(
                "Não consegui ler {n}: {e:#}",
                "Couldn't read {n}: {e:#}"
            )),
        }
    }
    let order = by_dependency(&tables);
    if d == Dialect::Postgres {
        // A row policy would quietly leave rows out; this way the server
        // refuses to read the table, and the copy says so.
        conn.run_simple("SET row_security = off").await?;
        conn.close_on_drop();
    }

    // PostgreSQL partitions are loaded through their parent.
    let mut partitions: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut part_keys: BTreeMap<String, String> = BTreeMap::new();
    if d == Dialect::Postgres {
        let lit = string_literal(schema, d);
        for r in rows(
            conn,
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
            conn,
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
        Dialect::Oracle => "Oracle",
        Dialect::Sqlserver => "SQL Server",
        Dialect::Ansi | Dialect::Hive => "JDBC",
    };
    writeln!(
        w,
        "{}",
        crate::trf!(
            "-- Cópia de {schema} ({server}), feita pelo Sonda em {now}.",
            "-- Copy of {schema} ({server}), made by Sonda on {now}."
        )
    )?;
    writeln!(
        w,
        "{}",
        crate::trf!(
            "-- {} tabela(s){}{}.",
            "-- {} table(s){}{}.",
            tables.len(),
            if o.structure {
                crate::i18n::tr(", com a estrutura", ", with the structure")
            } else {
                ""
            },
            if o.data {
                crate::i18n::tr(" e os dados", " and the data")
            } else {
                crate::i18n::tr(", sem os dados", ", without the data")
            }
        )
    )?;
    writeln!(w, "{}", crate::trf!("-- Para carregar: Administração > Backup > Carregar um backup, ou rode o arquivo no editor SQL.", "-- To load it: Administration > Backup > Load a backup, or run the file in the SQL editor."))?;
    if matches!(d, Dialect::Mysql | Dialect::Sqlite) {
        writeln!(
            w,
            "{}",
            crate::trf!(
                "-- As tabelas vão para o banco que estiver aberto na hora de carregar.",
                "-- The tables go to whichever database is open when you load it."
            )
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
        Dialect::Sqlserver if place_parts(schema).len() > 1 => {
            writeln!(w, "USE {};\nGO", q(&place_parts(schema)[0], d))?;
        }
        // In Oracle a schema is a user, and the others create theirs in ways
        // of their own.
        _ if d.over_jdbc() && o.structure => sum.notes.push(crate::trf!(
            "O esquema {schema} precisa existir no banco em que a cópia for carregada.",
            "The schema {schema} must exist in the database where the copy is loaded."
        )),
        _ => {}
    }
    writeln!(w)?;

    // ---- what the tables need first (PostgreSQL)
    let mut sequences: Vec<(String, Option<i64>)> = vec![];
    // ---- drop, in reverse order; first, because a table takes its
    // sequences with it
    if o.drop && o.structure {
        writeln!(
            w,
            "{}",
            crate::trf!(
                "-- Apaga o que já existir com esses nomes.",
                "-- Drops whatever already exists with these names."
            )
        )?;
        for (name, kind) in code_objects.iter().rev() {
            let kw = match kind.as_str() {
                "view" => "VIEW",
                "matview" if d == Dialect::Postgres => "MATERIALIZED VIEW",
                "matview" if d == Dialect::Oracle => "MATERIALIZED VIEW",
                "matview" => "VIEW",
                _ => continue,
            };
            writeln!(w, "{}", drop_if_exists(kw, &target(schema, name, d), d))?;
        }
        for &i in order.iter().rev() {
            if partitions.contains_key(&tables[i].name) {
                continue;
            }
            let name = target(schema, &tables[i].name, d);
            writeln!(w, "{}", drop_if_exists("TABLE", &name, d))?;
        }
        writeln!(w)?;
    }

    if d == Dialect::Postgres && o.structure {
        let ext = rows(
            conn,
            "SELECT extname::text FROM pg_catalog.pg_extension WHERE extname <> 'plpgsql' ORDER BY 1",
        )
        .await;
        if !ext.is_empty() {
            writeln!(
                w,
                "{}",
                crate::trf!(
                    "-- Extensões que o banco de origem usa.",
                    "-- Extensions used by the source database."
                )
            )?;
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
            conn,
            &format!(
                "SELECT t.typname::text, t.typtype::text,
                   CASE t.typtype
                     WHEN 'e' THEN (SELECT string_agg(quote_literal(e.enumlabel), ', ' ORDER BY e.enumsortorder)
                                    FROM pg_catalog.pg_enum e WHERE e.enumtypid = t.oid)
                     WHEN 'c' THEN (SELECT string_agg(quote_ident(a.attname) || ' ' || pg_catalog.format_type(a.atttypid, a.atttypmod), ', ' ORDER BY a.attnum)
                                    FROM pg_catalog.pg_attribute a WHERE a.attrelid = t.typrelid AND a.attnum > 0 AND NOT a.attisdropped)
                     ELSE pg_catalog.format_type(t.typbasetype, t.typtypmod)
                       || COALESCE(' DEFAULT ' || t.typdefault, '')
                       || CASE WHEN t.typnotnull THEN ' NOT NULL' ELSE '' END
                       || COALESCE((SELECT ' ' || string_agg(pg_catalog.pg_get_constraintdef(c.oid), ' ')
                                    FROM pg_catalog.pg_constraint c WHERE c.contypid = t.oid AND c.contype = 'c'), '')
                   END
                 FROM pg_catalog.pg_type t JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace
                 LEFT JOIN pg_catalog.pg_class k ON k.oid = t.typrelid
                 WHERE n.nspname = {lit} AND (t.typtype IN ('e', 'd') OR (t.typtype = 'c' AND k.relkind = 'c'))
                   AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend dep WHERE dep.objid = t.oid AND dep.deptype = 'e')
                 ORDER BY t.typtype DESC, t.oid"
            ),
        )
        .await;
        if !types.is_empty() {
            writeln!(
                w,
                "{}",
                crate::trf!("-- Tipos do esquema.", "-- Schema types.")
            )?;
            for r in &types {
                let name = format!("{}.{}", q(schema, d), q(&text(r.first()), d));
                if o.drop {
                    writeln!(w, "DROP TYPE IF EXISTS {name} CASCADE;")?;
                }
                let made = text(r.get(2));
                let body = match text(r.get(1)).as_str() {
                    "e" => format!("CREATE TYPE {name} AS ENUM ({made})"),
                    "c" => format!("CREATE TYPE {name} AS ({made})"),
                    _ => format!("CREATE DOMAIN {name} AS {made}"),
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
                conn,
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
                conn,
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
                    writeln!(w, "{}", crate::trf!("-- Sequências.", "-- Sequences."))?;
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
                    sum.notes.push(crate::trf!(
                        "O servidor não mostrou o código de {name}; ele ficou de fora.",
                        "The server didn't show the code of {name}; it was left out."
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
            Err(e) => sum.notes.push(crate::trf!(
                "Não consegui ler {name}: {e:#}",
                "Couldn't read {name}: {e:#}"
            )),
        }
    }
    let routines: Vec<&(String, String, String)> = code_ddl
        .iter()
        .filter(|(_, k, _)| !matches!(k.as_str(), "view" | "matview" | "trigger"))
        .collect();
    if !routines.is_empty() {
        writeln!(
            w,
            "{}",
            crate::trf!(
                "-- Funções e procedimentos.",
                "-- Functions and procedures."
            )
        )?;
        for (name, kind, ddl) in &routines {
            // Oracle replaces the code itself; the rest has to go first.
            let gone = match d {
                Dialect::Oracle => matches!(kind.as_str(), "sequence" | "synonym"),
                Dialect::Sqlserver => true,
                _ => false,
            };
            if o.drop && gone {
                let kw = kind.to_uppercase();
                writeln!(w, "{}", drop_if_exists(&kw, &target(schema, name, d), d))?;
            }
            if o.drop && d == Dialect::Mysql {
                let kw = if kind == "function" {
                    "FUNCTION"
                } else {
                    "PROCEDURE"
                };
                writeln!(w, "DROP {kw} IF EXISTS {};", q(name, d))?;
            }
            writeln!(w, "{}", block(clean_code(ddl, d), kind, d))?;
            writeln!(w)?;
            sum.other += 1;
        }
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
        let single = d == Dialect::Oracle || super::transfer::one_by_one(pool).await;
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
            writeln!(
                w,
                "{}",
                crate::trf!("-- Dados de {}", "-- Data of {}", t.name)
            )?;
            let numbered = d == Dialect::Sqlserver
                && t.columns
                    .iter()
                    .any(|c| c.extra.as_deref() == Some("IDENTITY"));
            if numbered {
                let name = target(schema, &t.name, d);
                writeln!(w, "SET IDENTITY_INSERT {name} ON;")?;
            }
            let mut sink = Inserts {
                w: &mut w,
                dialect: d,
                single,
                head,
                fams: vec![],
                types: vec![],
                keep,
                buf: vec![],
                rows: 0,
            };
            conn.export(&sql, &mut sink).await.map_err(|e| {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "Não consegui ler os dados de {}: {e:#}",
                        "Couldn't read the data of {}: {e:#}",
                        t.name
                    )
                )
            })?;
            sink.flush()?;
            let copied = sink.rows;
            sum.rows += copied;
            sum.counts.insert(t.name.clone(), copied);
            if numbered {
                let name = target(schema, &t.name, d);
                writeln!(w, "SET IDENTITY_INSERT {name} OFF;")?;
            }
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
                        writeln!(
                            w,
                            "{}",
                            crate::trf!(
                                "-- Chaves estrangeiras, depois dos dados.",
                                "-- Foreign keys, after the data."
                            )
                        )?;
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
                    conn,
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
            writeln!(
                w,
                "{}",
                crate::trf!(
                    "-- Os contadores voltam ao ponto em que estavam.",
                    "-- The counters go back to where they were."
                )
            )?;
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
                    crate::i18n::tr("Visão", "View")
                } else {
                    crate::i18n::tr("Visão materializada", "Materialized view")
                }
            )?;
            let body = clean_code(ddl, d);
            if d == Dialect::Sqlserver {
                writeln!(w, "{}", block(body, kind, d))?;
                writeln!(w)?;
                sum.other += 1;
                continue;
            }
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
        .map(|(_, k, ddl)| block(clean_code(ddl, d), k, d))
        .collect();
    if d == Dialect::Postgres && o.structure && o.code {
        let names: Vec<String> = tables.iter().map(|t| string_literal(&t.name, d)).collect();
        if !names.is_empty() {
            for r in rows(
                conn,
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
    if d == Dialect::Postgres && o.structure {
        write_policies(conn, schema, &tables, &mut w, &mut sum).await?;
    }
    if !triggers.is_empty() {
        writeln!(
            w,
            "{}",
            crate::trf!(
                "-- Gatilhos, por último, para não disparar enquanto os dados entram.",
                "-- Triggers come last, so they don't fire while the data is loaded."
            )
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
            writeln!(w, "{}", crate::trf!("-- Atenção: {n}", "-- Warning: {n}"))?;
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

/// `DROP … IF EXISTS`, which Oracle only learned in version 23.
fn drop_if_exists(kw: &str, name: &str, d: Dialect) -> String {
    if d != Dialect::Oracle {
        return format!("DROP {kw} IF EXISTS {name}{};", cascade(d));
    }
    let more = if kw == "TABLE" {
        " CASCADE CONSTRAINTS"
    } else {
        ""
    };
    format!(
        "BEGIN EXECUTE IMMEDIATE {}; EXCEPTION WHEN OTHERS THEN IF SQLCODE NOT IN (-942, -1434, -2289, -12003) THEN RAISE; END IF; END;\n/",
        string_literal(&format!("DROP {kw} {name}{more}"), d)
    )
}

/// Code with the mark that ends it, where a `;` is only part of it: a lone
/// `/` in Oracle, and a batch of its own in SQL Server.
fn block(code: String, kind: &str, d: Dialect) -> String {
    let code = code.trim_end();
    match d {
        Dialect::Oracle if matches!(kind, "sequence" | "synonym" | "view" | "matview") => {
            format!("{};", code.trim_end_matches(';'))
        }
        Dialect::Oracle if code.ends_with("\n/") => code.to_string(),
        Dialect::Oracle => format!("{code}\n/"),
        Dialect::Sqlserver => format!("GO\n{code}\nGO"),
        _ => code.to_string(),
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
            let mut ddl = pg_table_ddl(&copy);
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

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DumpArg {
    pub id: String,
    #[serde(flatten)]
    pub options: crate::application::backup::DumpOptions,
}

/// Row security comes after the data, or the policies would stop it.
async fn write_policies<W: Write + Send>(
    conn: &mut crate::application::ports::Session,
    schema: &str,
    tables: &[TableDetails],
    w: &mut W,
    sum: &mut DumpSummary,
) -> Result<()> {
    let d = Dialect::Postgres;
    let names: Vec<String> = tables.iter().map(|t| string_literal(&t.name, d)).collect();
    if names.is_empty() {
        return Ok(());
    }
    let list = names.join(", ");
    let owner = string_literal(schema, d);
    let mut out = vec![];
    for r in rows(
        conn,
        &format!(
            "SELECT c.relname::text, c.relrowsecurity, c.relforcerowsecurity
             FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace
             WHERE n.nspname = {owner} AND c.relname IN ({list}) AND (c.relrowsecurity OR c.relforcerowsecurity)
             ORDER BY 1"
        ),
    )
    .await
    {
        let table = qualified(schema, &text(r.first()), d);
        for (i, word) in [(1, "ENABLE"), (2, "FORCE")] {
            if r.get(i).and_then(Value::as_bool) == Some(true) {
                out.push(format!("ALTER TABLE {table} {word} ROW LEVEL SECURITY;"));
            }
        }
    }
    for r in rows(
        conn,
        &format!(
            "SELECT tablename::text, policyname::text, permissive, cmd, qual, with_check,
                    (SELECT string_agg(CASE x WHEN 'public' THEN 'PUBLIC' ELSE quote_ident(x) END, ', ') FROM unnest(roles) x)
             FROM pg_catalog.pg_policies WHERE schemaname = {owner} AND tablename IN ({list}) ORDER BY 1, 2"
        ),
    )
    .await
    {
        let mut sql = format!(
            "CREATE POLICY {} ON {} AS {} FOR {} TO {}",
            q(&text(r.get(1)), d),
            qualified(schema, &text(r.first()), d),
            text(r.get(2)),
            text(r.get(3)),
            text(r.get(6)),
        );
        for (i, word) in [(4, "USING"), (5, "WITH CHECK")] {
            let rule = text(r.get(i));
            if !rule.is_empty() {
                sql.push_str(&format!(" {word} ({rule})"));
            }
        }
        out.push(format!("{sql};"));
    }
    if out.is_empty() {
        return Ok(());
    }
    writeln!(
        w,
        "{}",
        crate::trf!(
            "-- Segurança por linha. Os papéis citados precisam existir.",
            "-- Row security. The roles named must exist."
        )
    )?;
    for sql in &out {
        writeln!(w, "{sql}")?;
        sum.other += 1;
    }
    writeln!(w)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::ConstraintMeta;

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
    fn mysql_definer_is_dropped() {
        let s = "CREATE ALGORITHM=UNDEFINED DEFINER=`sonda`@`%` SQL SECURITY DEFINER VIEW `v` AS select 1";
        assert_eq!(
            clean_code(s, Dialect::Mysql),
            "CREATE ALGORITHM=UNDEFINED SQL SECURITY DEFINER VIEW `v` AS select 1"
        );
    }
}
