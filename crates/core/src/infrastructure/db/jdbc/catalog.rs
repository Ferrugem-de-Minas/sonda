//! What JDBC doesn't tell, asked in SQL: the packages, triggers, sequences
//! and source code of Oracle and SQL Server, and the views of the others.
//! Whatever fails here falls back to what JDBC gave.

use std::collections::HashSet;

use serde_json::Value;

use super::{extras, Pool};
use crate::domain::model::{ObjectInfo, TableDetails};
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::{place_parts, qualified, quote_ident};
use crate::domain::sql::split::Dialect;

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn some(v: Option<&Value>) -> Option<String> {
    Some(text(v)).filter(|s| !s.trim().is_empty())
}

fn number(v: Option<&Value>) -> Option<i64> {
    text(v).parse().ok()
}

fn lit(s: &str, d: Dialect) -> String {
    string_literal(s, d)
}

/// SQL Server's catalogue views are inside each database: `[sales].sys.`.
fn sys(schema: &str) -> (String, String) {
    let mut parts = place_parts(schema);
    let name = parts.pop().unwrap_or_default();
    match parts.pop() {
        Some(db) => (
            format!("{}.sys.", quote_ident(&db, Dialect::Sqlserver)),
            name,
        ),
        None => ("sys.".into(), name),
    }
}

/// The schemas that came with Oracle.
pub async fn system_schemas(p: &Pool) -> HashSet<String> {
    if p.dialect() != Dialect::Oracle {
        return HashSet::new();
    }
    p.rows("SELECT username FROM all_users WHERE oracle_maintained = 'Y'")
        .await
        .unwrap_or_default()
        .iter()
        .map(|r| text(r.first()))
        .collect()
}

/// SQL Server's driver leaves schemas out of its list, so they are asked
/// in SQL: those of the database in use first, then the other databases.
pub async fn schemas(p: &Pool) -> Option<Vec<String>> {
    if p.dialect() != Dialect::Sqlserver {
        return None;
    }
    let d = Dialect::Sqlserver;
    let rows = p
        .rows(
            "SELECT name, CASE WHEN name = DB_NAME() THEN 0 WHEN database_id <= 4 THEN 2 ELSE 1 END AS turn \
             FROM sys.databases WHERE state = 0 AND HAS_DBACCESS(name) = 1 ORDER BY turn, name",
        )
        .await
        .ok()?;
    let mut out = vec![];
    for r in &rows {
        let db = text(r.first());
        // Fixed roles have a schema each, from 16384 on, that nobody uses.
        let sql = format!(
            "SELECT name FROM {}.sys.schemas WHERE schema_id < 16384 ORDER BY CASE name WHEN 'dbo' THEN 0 ELSE 1 END, name",
            quote_ident(&db, d)
        );
        let current = number(r.get(1)) == Some(0);
        for s in p.rows(&sql).await.unwrap_or_default() {
            let name = quote_part(&text(s.first()));
            out.push(if current {
                name
            } else {
                format!("{}.{name}", quote_part(&db))
            });
        }
    }
    (!out.is_empty()).then_some(out)
}

pub fn is_system(d: Dialect, place: &str, maintained: &HashSet<String>) -> bool {
    if maintained.contains(place) {
        return true;
    }
    let parts = place_parts(place);
    let schema = parts
        .last()
        .cloned()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let catalog = parts
        .iter()
        .rev()
        .nth(1)
        .cloned()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(
        schema.as_str(),
        "information_schema"
            | "pg_catalog"
            | "pg_toast"
            | "sys"
            | "definition_schema"
            | "sqlj"
            | "nullid"
            | "systools"
            | "system_lobs"
    ) {
        return true;
    }
    match d {
        Dialect::Sqlserver => {
            schema.starts_with("db_")
                || schema == "guest"
                || matches!(catalog.as_str(), "master" | "model" | "msdb" | "tempdb")
        }
        Dialect::Oracle => matches!(
            schema.as_str(),
            "system" | "outln" | "xdb" | "sysaux" | "ctisys"
        ),
        // Db2, Derby: SYSCAT, SYSIBM, SYSCS_UTIL…
        _ => schema.starts_with("sys") && schema != "system",
    }
}

/// The objects of a schema, for the databases with more than JDBC lists.
pub async fn objects(p: &Pool, schema: &str) -> Option<Vec<ObjectInfo>> {
    let d = p.dialect();
    let rows = match d {
        Dialect::Oracle => {
            let owner = lit(&place_parts(schema).pop()?, d);
            p.rows(&format!(
                "SELECT o.object_name, o.object_type, c.comments, t.num_rows \
                 FROM all_objects o \
                 LEFT JOIN all_tab_comments c ON c.owner = o.owner AND c.table_name = o.object_name AND o.object_type IN ('TABLE', 'VIEW') \
                 LEFT JOIN all_tables t ON t.owner = o.owner AND t.table_name = o.object_name AND o.object_type = 'TABLE' \
                 WHERE o.owner = {owner} AND o.generated = 'N' AND o.object_name NOT LIKE 'BIN$%' \
                 AND o.object_type IN ('TABLE', 'VIEW', 'MATERIALIZED VIEW', 'SEQUENCE', 'FUNCTION', 'PROCEDURE', 'PACKAGE', 'TRIGGER', 'SYNONYM', 'TYPE') \
                 AND (o.secondary = 'N' OR o.secondary IS NULL) \
                 ORDER BY o.object_name"
            ))
            .await
        }
        Dialect::Sqlserver => {
            let (sys, name) = sys(schema);
            p.rows(&format!(
                "SELECT o.name, RTRIM(o.type), CAST(e.value AS nvarchar(4000)), \
                 (SELECT SUM(x.rows) FROM {sys}partitions x WHERE x.object_id = o.object_id AND x.index_id IN (0, 1)) \
                 FROM {sys}objects o JOIN {sys}schemas s ON s.schema_id = o.schema_id \
                 LEFT JOIN {sys}extended_properties e ON e.class = 1 AND e.major_id = o.object_id AND e.minor_id = 0 AND e.name = 'MS_Description' \
                 WHERE s.name = {} AND o.is_ms_shipped = 0 AND o.type IN ('U', 'V', 'P', 'PC', 'FN', 'IF', 'TF', 'FS', 'FT', 'TR', 'SO', 'SN') \
                 ORDER BY o.name",
                lit(&name, d)
            ))
            .await
        }
        _ => return None,
    }
    .ok()?;
    // A materialised view also has a table with its name.
    let materialised: HashSet<String> = rows
        .iter()
        .filter(|r| text(r.get(1)) == "MATERIALIZED VIEW")
        .map(|r| text(r.first()))
        .collect();
    Some(
        rows.iter()
            .filter(|r| !(text(r.get(1)) == "TABLE" && materialised.contains(&text(r.first()))))
            .map(|r| ObjectInfo {
                name: text(r.first()),
                kind: kind(&text(r.get(1))).into(),
                comment: some(r.get(2)),
                row_estimate: number(r.get(3)),
                detail: None,
            })
            .collect(),
    )
}

fn kind(type_: &str) -> &'static str {
    match type_ {
        "V" | "VIEW" => "view",
        "MATERIALIZED VIEW" => "matview",
        "SO" | "SEQUENCE" => "sequence",
        "P" | "PC" | "PROCEDURE" => "procedure",
        "FN" | "IF" | "TF" | "FS" | "FT" | "FUNCTION" => "function",
        "TR" | "TRIGGER" => "trigger",
        "SN" | "SYNONYM" => "synonym",
        "PACKAGE" => "package",
        "TYPE" => "type",
        _ => "table",
    }
}

fn source(schema: &str, name: &str, kind: &str, ddl: String) -> TableDetails {
    TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: kind.into(),
        ddl: Some(ddl),
        ..Default::default()
    }
}

/// The source of a procedure, function, trigger, package, sequence or
/// synonym. `None` for tables and views, which JDBC describes.
pub async fn code(p: &Pool, schema: &str, name: &str) -> Option<TableDetails> {
    let d = p.dialect();
    match d {
        Dialect::Oracle => {
            let owner = lit(&place_parts(schema).pop()?, d);
            let found = p
                .rows(&format!(
                    "SELECT object_type FROM all_objects WHERE owner = {owner} AND object_name = {} \
                     AND object_type IN ('SEQUENCE', 'FUNCTION', 'PROCEDURE', 'PACKAGE', 'TRIGGER', 'SYNONYM', 'TYPE')",
                    lit(name, d)
                ))
                .await
                .ok()?;
            let type_ = text(found.first()?.first());
            let ddl = oracle_ddl(p, &type_, schema, name).await?;
            Some(source(schema, name, kind(&type_), ddl))
        }
        Dialect::Sqlserver => {
            let (sys, place) = sys(schema);
            let found = p
                .rows(&format!(
                    "SELECT RTRIM(o.type), m.definition, y.base_object_name \
                     FROM {sys}objects o JOIN {sys}schemas s ON s.schema_id = o.schema_id \
                     LEFT JOIN {sys}sql_modules m ON m.object_id = o.object_id \
                     LEFT JOIN {sys}synonyms y ON y.object_id = o.object_id \
                     WHERE s.name = {} AND o.name = {} AND o.type NOT IN ('U', 'V', 'S', 'IT')",
                    lit(&place, d),
                    lit(name, d)
                ))
                .await
                .ok()?;
            let row = found.first()?;
            let type_ = text(row.first());
            let full = qualified(&quote_part(&place), name, d);
            let ddl = match (type_.as_str(), some(row.get(1)), some(row.get(2))) {
                (_, Some(code), _) => code,
                ("SN", _, Some(target)) => format!("CREATE SYNONYM {full} FOR {target};"),
                ("SO", ..) => format!("CREATE SEQUENCE {full};"),
                _ => crate::trf!(
                    "-- O servidor não mostra o código de {name}.",
                    "-- The server doesn't show the code of {name}."
                ),
            };
            Some(source(schema, name, kind(&type_), ddl))
        }
        _ => None,
    }
}

/// A part of a place, written so that it reads back as one part.
fn quote_part(s: &str) -> String {
    if s.contains('.') || s.contains('"') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

/// `CREATE …` as Oracle itself writes it, without the storage clauses.
async fn oracle_ddl(p: &Pool, type_: &str, schema: &str, name: &str) -> Option<String> {
    let d = Dialect::Oracle;
    let _ = p
        .rows(
            "BEGIN \
             DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'SEGMENT_ATTRIBUTES', FALSE); \
             DBMS_METADATA.SET_TRANSFORM_PARAM(DBMS_METADATA.SESSION_TRANSFORM, 'SQLTERMINATOR', TRUE); \
             END;",
        )
        .await;
    let owner = place_parts(schema).pop()?;
    let r = p
        .rows(&format!(
            "SELECT DBMS_METADATA.GET_DDL({}, {}, {}) FROM dual",
            lit(&type_.replace(' ', "_"), d),
            lit(name, d),
            lit(&owner, d)
        ))
        .await
        .ok()?;
    let ddl = some(r.first()?.first())?;
    // The lines come with spaces in front.
    Some(ddl.trim().to_string())
}

/// Adds what only the database's own catalogue knows about a table or view.
pub async fn finish(p: &Pool, t: &mut TableDetails) {
    let d = p.dialect();
    let owner = place_parts(&t.schema).pop().unwrap_or_default();
    let view = matches!(t.kind.as_str(), "view" | "matview");
    match d {
        Dialect::Oracle => {
            let type_ = match t.kind.as_str() {
                "view" => "VIEW",
                "matview" => "MATERIALIZED_VIEW",
                _ => "TABLE",
            };
            t.ddl = oracle_ddl(p, type_, &t.schema, &t.name).await;
            if t.kind == "table" {
                let (o, n) = (lit(&owner, d), lit(&t.name, d));
                let sql = format!(
                    "SELECT num_rows FROM all_tables WHERE owner = {o} AND table_name = {n}"
                );
                t.row_estimate = first(p, &sql).await;
                let sql = format!(
                    "SELECT SUM(bytes) FROM user_segments WHERE USER = {o} AND segment_name = {n}"
                );
                t.size_bytes = first(p, &sql).await;
                let sql = format!(
                    "SELECT comments FROM all_tab_comments WHERE owner = {o} AND table_name = {n}"
                );
                t.comment = t.comment.take().or(first_text(p, &sql).await);
                let sql = format!("SELECT column_name, comments FROM all_col_comments WHERE owner = {o} AND table_name = {n} AND comments IS NOT NULL");
                column_comments(t, p.rows(&sql).await.unwrap_or_default());
            }
        }
        Dialect::Sqlserver => {
            let (sys, place) = sys(&t.schema);
            let wanted = format!(
                "{sys}objects o JOIN {sys}schemas s ON s.schema_id = o.schema_id WHERE s.name = {} AND o.name = {}",
                lit(&place, d),
                lit(&t.name, d)
            );
            if view {
                let sql = format!("SELECT (SELECT m.definition FROM {sys}sql_modules m WHERE m.object_id = o.object_id) FROM {wanted}");
                t.ddl = first_text(p, &sql).await;
                return;
            }
            let sql = format!("SELECT (SELECT SUM(x.rows) FROM {sys}partitions x WHERE x.object_id = o.object_id AND x.index_id IN (0, 1)) FROM {wanted}");
            t.row_estimate = first(p, &sql).await;
            let sql = format!("SELECT (SELECT SUM(a.total_pages) * 8192 FROM {sys}partitions x JOIN {sys}allocation_units a ON a.container_id = x.partition_id WHERE x.object_id = o.object_id) FROM {wanted}");
            t.size_bytes = first(p, &sql).await;
        }
        _ if view => {
            t.ddl = extras::code(p, &t.schema, &t.name, "view").await;
            if t.ddl.is_some() {
                return;
            }
            let (s, n) = (lit(&owner, d), lit(&t.name, d));
            let sql = format!("SELECT view_definition FROM information_schema.views WHERE table_schema = {s} AND table_name = {n}");
            if let Some(body) = first_text(p, &sql).await {
                let body = body.trim().trim_end_matches(';').to_string();
                // Some databases keep the whole statement, others the query.
                t.ddl = Some(if body.to_ascii_uppercase().starts_with("CREATE") {
                    format!("{body};")
                } else {
                    format!(
                        "CREATE VIEW {} AS\n{body};",
                        qualified(&t.schema, &t.name, d)
                    )
                });
            }
        }
        _ => {}
    }
}

fn column_comments(t: &mut TableDetails, rows: Vec<Vec<Value>>) {
    for r in rows {
        let name = text(r.first());
        if let Some(c) = t.columns.iter_mut().find(|c| c.name == name) {
            c.comment = some(r.get(1));
        }
    }
}

async fn first(p: &Pool, sql: &str) -> Option<i64> {
    number(p.rows(sql).await.ok()?.first()?.first())
}

async fn first_text(p: &Pool, sql: &str) -> Option<String> {
    some(p.rows(sql).await.ok()?.first()?.first())
}

/// A function or procedure of the databases that follow the standard.
pub async fn routine(p: &Pool, schema: &str, name: &str) -> Option<TableDetails> {
    let d = p.dialect();
    let owner = place_parts(schema).pop()?;
    let sql = format!(
        "SELECT routine_type, routine_definition FROM information_schema.routines WHERE routine_schema = {} AND routine_name = {}",
        lit(&owner, d),
        lit(name, d)
    );
    let rows = p.rows(&sql).await.unwrap_or_default();
    let procedure = rows
        .first()
        .is_some_and(|r| text(r.first()).eq_ignore_ascii_case("procedure"));
    let body = rows.first().and_then(|r| some(r.get(1)));
    // It must be in the list, or it doesn't exist.
    let listed = p.objects(schema).await.ok()?;
    let kind = match listed.iter().find(|o| o.name == name) {
        Some(o) => o.kind.clone(),
        None if rows.is_empty() => return None,
        None if procedure => "procedure".into(),
        None => "function".into(),
    };
    let own = extras::code(p, schema, name, &kind).await;
    let ddl = own.or(body).unwrap_or_else(|| {
        crate::trf!(
            "-- O driver não mostra o código de {name}.",
            "-- The driver doesn't show the code of {name}."
        )
    });
    Some(source(schema, name, &kind, ddl))
}
