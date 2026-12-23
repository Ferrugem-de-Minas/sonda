//! PostgreSQL's own catalogue, read the same way whether Sonda speaks to the
//! server itself or through its Java driver (for Kerberos).

use anyhow::{anyhow, Result};
use serde_json::Value;

use crate::domain::model::{ColumnMeta, ConstraintMeta, IndexMeta, ObjectInfo, TableDetails};
use crate::domain::sql::ddl::pg_table_ddl;
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

/// Whoever can run a query; the values may come as text.
pub trait Ask: Sync {
    fn ask(&self, sql: &str) -> impl std::future::Future<Output = Result<Vec<Vec<Value>>>> + Send;
}

pub struct Row(Vec<Value>);

impl Row {
    fn get<T: Cell>(&self, i: usize) -> T {
        T::read(self.0.get(i).unwrap_or(&Value::Null))
    }
}

trait Cell {
    fn read(v: &Value) -> Self;
}

impl Cell for String {
    fn read(v: &Value) -> Self {
        match v {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            other => other.to_string(),
        }
    }
}

impl Cell for i64 {
    fn read(v: &Value) -> Self {
        v.as_i64()
            .or_else(|| v.as_str()?.trim().parse().ok())
            .unwrap_or_default()
    }
}

impl Cell for i32 {
    fn read(v: &Value) -> Self {
        i64::read(v) as i32
    }
}

impl Cell for bool {
    fn read(v: &Value) -> Self {
        v.as_bool()
            .unwrap_or_else(|| matches!(v.as_str(), Some("t" | "true")))
    }
}

/// A list, that the query wrote as JSON.
impl Cell for Vec<String> {
    fn read(v: &Value) -> Self {
        serde_json::from_str(&String::read(v)).unwrap_or_default()
    }
}

impl<T: Cell> Cell for Option<T> {
    fn read(v: &Value) -> Self {
        (!v.is_null()).then(|| T::read(v))
    }
}

trait Arg: Sync {
    fn literal(&self) -> String;
}

impl Arg for &str {
    fn literal(&self) -> String {
        string_literal(self, Dialect::Postgres)
    }
}

impl Arg for i64 {
    fn literal(&self) -> String {
        self.to_string()
    }
}

async fn all(p: &impl Ask, sql: &str, args: &[&dyn Arg]) -> Result<Vec<Row>> {
    // In one pass, or a value with "$2" inside would be replaced too.
    let mut parts = sql.split('$');
    let mut full = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let n = part
            .chars()
            .next()
            .and_then(|c| c.to_digit(10))
            .unwrap_or(0) as usize;
        match n.checked_sub(1).and_then(|i| args.get(i)) {
            Some(arg) => {
                full.push_str(&arg.literal());
                full.push_str(&part[1..]);
            }
            None => {
                full.push('$');
                full.push_str(part);
            }
        }
    }
    Ok(p.ask(&full).await?.into_iter().map(Row).collect())
}

async fn optional(p: &impl Ask, sql: &str, args: &[&dyn Arg]) -> Result<Option<Row>> {
    Ok(all(p, sql, args).await?.into_iter().next())
}

async fn scalar(p: &impl Ask, sql: &str, args: &[&dyn Arg]) -> Result<Option<String>> {
    Ok(optional(p, sql, args).await?.and_then(|r| r.get(0)))
}

/// PostgreSQL key words that can't stand unquoted as a table or column name
/// (reserved, type/function-name and column-name categories).
fn pg_action(code: &str) -> Option<String> {
    Some(
        match code {
            "a" => "NO ACTION",
            "r" => "RESTRICT",
            "c" => "CASCADE",
            "n" => "SET NULL",
            "d" => "SET DEFAULT",
            _ => return None,
        }
        .to_string(),
    )
}

// ---------------------------------------------------------------- schemas

async fn pg_version(p: &impl Ask) -> i32 {
    scalar(p, "SHOW server_version_num", &[])
        .await
        .ok()
        .flatten()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100000)
}

pub async fn objects(p: &impl Ask, schema: &str) -> Result<Vec<ObjectInfo>> {
    let version = pg_version(p).await;
    // DBeaver: PostgreSchema.TableCache — every relation except indexes and
    // composite types; partitions are listed under their parent, so they are
    // left out here (relispartition exists since PG 10).
    let partition_filter = if version >= 100000 {
        "AND NOT c.relispartition"
    } else {
        ""
    };
    let sql = format!(
        "SELECT c.relname::text, c.relkind::text, d.description::text, CASE WHEN c.relkind='p' THEN (SELECT sum(NULLIF(ch.reltuples,-1))::int8 FROM pg_catalog.pg_inherits i JOIN pg_catalog.pg_class ch ON ch.oid=i.inhrelid WHERE i.inhparent=c.oid) ELSE NULLIF(c.reltuples,-1)::int8 END
         FROM pg_catalog.pg_class c
         JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=c.oid AND d.objsubid=0 AND d.classoid='pg_class'::regclass
         WHERE n.nspname=$1 AND c.relkind IN ('r','p','v','m','f','S') {partition_filter}
         ORDER BY c.relname"
    );
    let mut out: Vec<ObjectInfo> = all(p, &sql, &[&schema])
        .await?
        .into_iter()
        .map(|r| {
            let kind = match r.get::<String>(1).as_str() {
                "r" => "table",
                "p" => "partitioned",
                "v" => "view",
                "m" => "matview",
                "f" => "foreign",
                "S" => "sequence",
                _ => "table",
            }
            .to_string();
            let est: Option<i64> = r.get(3);
            ObjectInfo {
                name: r.get(0),
                row_estimate: if kind == "view" || kind == "sequence" {
                    None
                } else {
                    est
                },
                kind,
                comment: r.get(2),
                detail: None,
            }
        })
        .collect();

    // Functions and procedures. prokind exists since PG 11; before that,
    // aggregates were flagged with proisagg (DBeaver: PostgreProcedureCache).
    let kind_expr = if version >= 110000 {
        "p.prokind::text"
    } else {
        "CASE WHEN p.proisagg THEN 'a' ELSE 'f' END"
    };
    let sql = format!(
        "SELECT p.proname::text, {kind_expr}, pg_catalog.pg_get_function_identity_arguments(p.oid)::text, d.description::text
         FROM pg_catalog.pg_proc p
         JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=p.oid AND d.objsubid=0 AND d.classoid='pg_proc'::regclass
         WHERE n.nspname=$1
           AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend dep WHERE dep.objid=p.oid AND dep.deptype='e')
         ORDER BY p.proname, 3"
    );
    for r in all(p, &sql, &[&schema]).await? {
        let k: String = r.get(1);
        let kind = match k.as_str() {
            "p" => "procedure",
            "f" => "function",
            _ => continue, // aggregates and window functions stay out of the tree
        };
        out.push(ObjectInfo {
            name: r.get(0),
            kind: kind.into(),
            comment: r.get(3),
            row_estimate: None,
            detail: Some(r.get(2)),
        });
    }

    // Triggers, listed by name with the table they watch (DBeaver:
    // PostgreTableBase triggers); the ones that keep foreign keys stay out.
    let rows = all(p, "SELECT t.tgname::text, c.relname::text, t.tgtype::int4, d.description::text
         FROM pg_catalog.pg_trigger t
         JOIN pg_catalog.pg_class c ON c.oid=t.tgrelid
         JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=t.oid AND d.classoid='pg_trigger'::regclass
         WHERE n.nspname=$1 AND NOT t.tgisinternal
         ORDER BY 1, 2", &[&schema])
    .await
    .unwrap_or_default();
    for r in rows {
        let table: String = r.get(1);
        out.push(ObjectInfo {
            name: r.get(0),
            kind: "trigger".into(),
            comment: r.get(3),
            row_estimate: None,
            detail: Some(format!("{} ON {table}", trigger_when(r.get(2)))),
        });
    }

    let rows = all(
        p,
        &format!("SELECT name, shape, comment FROM ({PG_TYPES}) t ORDER BY name"),
        &[&schema],
    )
    .await
    .unwrap_or_default();
    for r in rows {
        out.push(ObjectInfo {
            name: r.get(0),
            kind: "type".into(),
            comment: r.get(2),
            row_estimate: None,
            detail: Some(r.get(1)),
        });
    }

    // Extensions live in the schema that holds their objects.
    let rows = all(p, "SELECT e.extname::text, e.extversion::text, d.description::text
         FROM pg_catalog.pg_extension e
         JOIN pg_catalog.pg_namespace n ON n.oid=e.extnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=e.oid AND d.classoid='pg_extension'::regclass
         WHERE n.nspname=$1 ORDER BY 1", &[&schema])
    .await
    .unwrap_or_default();
    for r in rows {
        out.push(ObjectInfo {
            name: r.get(0),
            kind: "extension".into(),
            comment: r.get(2),
            row_estimate: None,
            detail: Some(r.get(1)),
        });
    }
    Ok(out)
}

/// Enums, domains and composite types made by hand, with what they are made of.
/// The row types of tables and what extensions brought stay out.
const PG_TYPES: &str = "SELECT t.typname::text AS name,
       CASE t.typtype WHEN 'e' THEN 'ENUM' WHEN 'd' THEN 'DOMAIN' ELSE 'COMPOSITE' END AS shape,
       pg_catalog.obj_description(t.oid, 'pg_type') AS comment,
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
       END AS body
FROM pg_catalog.pg_type t
JOIN pg_catalog.pg_namespace n ON n.oid = t.typnamespace
LEFT JOIN pg_catalog.pg_class k ON k.oid = t.typrelid
WHERE n.nspname = $1 AND (t.typtype IN ('e', 'd') OR (t.typtype = 'c' AND k.relkind = 'c'))
  AND NOT EXISTS (SELECT 1 FROM pg_catalog.pg_depend dep WHERE dep.objid = t.oid AND dep.deptype = 'e')";

async fn pg_type_details(p: &impl Ask, schema: &str, name: &str) -> Option<TableDetails> {
    let r = optional(
        p,
        &format!("SELECT shape, body, comment FROM ({PG_TYPES}) t WHERE name = $2"),
        &[&schema, &name],
    )
    .await
    .ok()??;
    let shape: String = r.get(0);
    let body: String = r.get::<Option<String>>(1).unwrap_or_default();
    let at = format!(
        "{}.{}",
        quote_ident(schema, Dialect::Postgres),
        quote_ident(name, Dialect::Postgres)
    );
    let ddl = match shape.as_str() {
        "ENUM" => format!("CREATE TYPE {at} AS ENUM ({body});"),
        "DOMAIN" => format!("CREATE DOMAIN {at} AS {body};"),
        _ => format!("CREATE TYPE {at} AS ({body});"),
    };
    Some(TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: "type".into(),
        comment: r.get(2),
        ddl: Some(ddl),
        ..Default::default()
    })
}

/// "BEFORE INSERT OR UPDATE" from pg_trigger.tgtype.
fn trigger_when(tgtype: i32) -> String {
    let timing = if tgtype & 64 != 0 {
        "INSTEAD OF"
    } else if tgtype & 2 != 0 {
        "BEFORE"
    } else {
        "AFTER"
    };
    let events: Vec<&str> = [
        (4, "INSERT"),
        (16, "UPDATE"),
        (8, "DELETE"),
        (32, "TRUNCATE"),
    ]
    .iter()
    .filter(|(bit, _)| tgtype & bit != 0)
    .map(|(_, e)| *e)
    .collect();
    format!("{timing} {}", events.join(" OR "))
}

pub async fn details(p: &impl Ask, schema: &str, name: &str) -> Result<TableDetails> {
    let version = pg_version(p).await;
    let rel = optional(p, "SELECT c.oid::int8, c.relkind::text, d.description::text, CASE WHEN c.relkind='p' THEN (SELECT sum(NULLIF(ch.reltuples,-1))::int8 FROM pg_catalog.pg_inherits i JOIN pg_catalog.pg_class ch ON ch.oid=i.inhrelid WHERE i.inhparent=c.oid) ELSE NULLIF(c.reltuples,-1)::int8 END,
                CASE WHEN c.relkind='p' THEN (SELECT sum(pg_catalog.pg_total_relation_size(i.inhrelid))::int8 FROM pg_catalog.pg_inherits i WHERE i.inhparent=c.oid)
                     WHEN c.relkind IN ('r','m','t') THEN pg_catalog.pg_total_relation_size(c.oid) END
         FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=c.oid AND d.objsubid=0 AND d.classoid='pg_class'::regclass
         WHERE n.nspname=$1 AND c.relname=$2 AND c.relkind <> 'c'", &[&schema, &name])
    .await?;
    let Some(rel) = rel else {
        return pg_routine_details(p, schema, name).await;
    };
    let oid: i64 = rel.get(0);
    let relkind: String = rel.get(1);
    let kind = match relkind.as_str() {
        "p" => "partitioned",
        "v" => "view",
        "m" => "matview",
        "f" => "foreign",
        "S" => "sequence",
        _ => "table",
    };
    let est: Option<i64> = rel.get(3);
    let mut t = TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: kind.into(),
        comment: rel.get(2),
        row_estimate: if kind == "view" || kind == "sequence" {
            None
        } else {
            est
        },
        size_bytes: rel.get(4),
        ..Default::default()
    };

    // DBeaver: PostgreSchema.TableCache.prepareChildrenStatement (attributes).
    let identity = if version >= 100000 {
        "a.attidentity::text"
    } else {
        "''::text"
    };
    let generated = if version >= 120000 {
        "a.attgenerated::text"
    } else {
        "''::text"
    };
    let sql = format!(
        "SELECT a.attname::text, a.attnum::int8, pg_catalog.format_type(a.atttypid, a.atttypmod)::text,
                a.attnotnull, pg_catalog.pg_get_expr(ad.adbin, ad.adrelid, true)::text, dsc.description::text,
                {identity}, {generated}
         FROM pg_catalog.pg_attribute a
         LEFT OUTER JOIN pg_catalog.pg_attrdef ad ON (a.attrelid=ad.adrelid AND a.attnum = ad.adnum)
         LEFT OUTER JOIN pg_catalog.pg_description dsc ON (a.attrelid=dsc.objoid AND a.attnum = dsc.objsubid)
         WHERE NOT a.attisdropped AND a.attnum > 0 AND a.attrelid=$1::int8::oid
         ORDER BY a.attnum"
    );
    for r in all(p, &sql, &[&oid]).await? {
        let ident: String = r.get(6);
        let gen: String = r.get(7);
        let default: Option<String> = r.get(4);
        let extra = match (ident.as_str(), gen.as_str()) {
            ("a", _) => Some("GENERATED ALWAYS AS IDENTITY".to_string()),
            ("d", _) => Some("GENERATED BY DEFAULT AS IDENTITY".to_string()),
            (_, "s") => Some(format!(
                "GENERATED ALWAYS AS ({}) STORED",
                default.clone().unwrap_or_default()
            )),
            _ => None,
        };
        t.columns.push(ColumnMeta {
            name: r.get(0),
            position: r.get(1),
            data_type: r.get(2),
            nullable: !r.get::<bool>(3),
            default: if gen == "s" { None } else { default },
            comment: r.get(5),
            primary_key: false,
            extra,
        });
    }

    // DBeaver: PostgreSchema.ConstraintCache. Column lists are resolved in SQL
    // with ordinality so composite keys keep their order.
    let rows = all(p, "SELECT c.conname::text, c.contype::text, pg_catalog.pg_get_constraintdef(c.oid, true)::text,
                rn.nspname::text, rt.relname::text,
                to_json(ARRAY(SELECT a.attname::text FROM unnest(c.conkey) WITH ORDINALITY k(n,o)
                      JOIN pg_catalog.pg_attribute a ON a.attrelid=c.conrelid AND a.attnum=k.n ORDER BY k.o))::text,
                to_json(ARRAY(SELECT a.attname::text FROM unnest(c.confkey) WITH ORDINALITY k(n,o)
                      JOIN pg_catalog.pg_attribute a ON a.attrelid=c.confrelid AND a.attnum=k.n ORDER BY k.o))::text,
                c.confupdtype::text, c.confdeltype::text
         FROM pg_catalog.pg_constraint c
         LEFT OUTER JOIN pg_catalog.pg_class rt ON rt.oid=c.confrelid
         LEFT OUTER JOIN pg_catalog.pg_namespace rn ON rn.oid=rt.relnamespace
         WHERE c.conrelid=$1::int8::oid
         ORDER BY CASE c.contype WHEN 'p' THEN 0 WHEN 'u' THEN 1 WHEN 'f' THEN 2 ELSE 3 END, c.conname", &[&oid])
    .await?;
    for r in rows {
        let ty: String = r.get(1);
        let kind = match ty.as_str() {
            "p" => "primary",
            "u" => "unique",
            "f" => "foreign",
            "c" => "check",
            "x" => "exclude",
            _ => "other",
        };
        let cols: Vec<String> = r.get(5);
        if kind == "primary" {
            for c in t.columns.iter_mut() {
                if cols.contains(&c.name) {
                    c.primary_key = true;
                }
            }
        }
        let fk = kind == "foreign";
        t.constraints.push(ConstraintMeta {
            name: r.get(0),
            kind: kind.into(),
            columns: cols,
            definition: r.get(2),
            ref_schema: r.get(3),
            ref_table: r.get(4),
            ref_columns: r.get(6),
            on_update: if fk {
                pg_action(&r.get::<String>(7))
            } else {
                None
            },
            on_delete: if fk {
                pg_action(&r.get::<String>(8))
            } else {
                None
            },
        });
    }

    // DBeaver: PostgreSchema.IndexCache.
    let rows = all(
        p,
        "SELECT ic.relname::text, i.indisunique, i.indisprimary, am.amname::text,
                pg_catalog.pg_get_indexdef(i.indexrelid)::text,
                to_json(ARRAY(SELECT pg_catalog.pg_get_indexdef(i.indexrelid, k, true)::text
                      FROM generate_series(1, i.indnatts) k ORDER BY k))::text
         FROM pg_catalog.pg_index i
         JOIN pg_catalog.pg_class ic ON ic.oid=i.indexrelid
         JOIN pg_catalog.pg_am am ON am.oid=ic.relam
         WHERE i.indrelid=$1::int8::oid
         ORDER BY i.indisprimary DESC, ic.relname",
        &[&oid],
    )
    .await?;
    for r in rows {
        t.indexes.push(IndexMeta {
            name: r.get(0),
            unique: r.get(1),
            primary: r.get(2),
            method: r.get(3),
            definition: r.get(4),
            columns: r.get(5),
        });
    }

    t.ddl = Some(match kind {
        "view" | "matview" => {
            let def: Option<String> = scalar(
                p,
                "SELECT pg_catalog.pg_get_viewdef($1::int8::oid, true)::text",
                &[&oid],
            )
            .await?;
            let q = format!(
                "{}.{}",
                quote_ident(schema, Dialect::Postgres),
                quote_ident(name, Dialect::Postgres)
            );
            let head = if kind == "view" {
                "CREATE OR REPLACE VIEW"
            } else {
                "CREATE MATERIALIZED VIEW"
            };
            format!("{head} {q} AS\n{}", def.unwrap_or_default().trim_end())
        }
        "sequence" => pg_sequence_ddl(p, schema, name)
            .await
            .unwrap_or_else(|| pg_table_ddl(&t)),
        _ => pg_table_ddl(&t),
    });
    Ok(t)
}

async fn pg_routine_details(p: &impl Ask, schema: &str, name: &str) -> Result<TableDetails> {
    let rows = all(p, "SELECT pg_catalog.pg_get_functiondef(p.oid)::text, d.description::text
         FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=p.oid AND d.objsubid=0 AND d.classoid='pg_proc'::regclass
         WHERE n.nspname=$1 AND p.proname=$2", &[&schema, &name])
    .await
    .unwrap_or_default();
    if rows.is_empty() {
        if let Some(t) = pg_type_details(p, schema, name).await {
            return Ok(t);
        }
        return pg_trigger_or_extension(p, schema, name).await;
    }
    let ddl = rows
        .iter()
        .map(|r| format!("{};", r.get::<String>(0).trim_end()))
        .collect::<Vec<_>>()
        .join("\n\n");
    Ok(TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: "function".into(),
        comment: rows[0].get(1),
        ddl: Some(ddl),
        ..Default::default()
    })
}

async fn pg_trigger_or_extension(p: &impl Ask, schema: &str, name: &str) -> Result<TableDetails> {
    let triggers = all(p, "SELECT pg_catalog.pg_get_triggerdef(t.oid, true)::text, d.description::text
         FROM pg_catalog.pg_trigger t
         JOIN pg_catalog.pg_class c ON c.oid=t.tgrelid
         JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=t.oid AND d.classoid='pg_trigger'::regclass
         WHERE n.nspname=$1 AND t.tgname=$2 AND NOT t.tgisinternal ORDER BY c.relname", &[&schema, &name])
    .await
    .unwrap_or_default();
    if !triggers.is_empty() {
        let ddl = triggers
            .iter()
            .map(|r| format!("{};", r.get::<String>(0)))
            .collect::<Vec<_>>()
            .join("\n\n");
        return Ok(TableDetails {
            schema: schema.into(),
            name: name.into(),
            kind: "trigger".into(),
            comment: triggers[0].get(1),
            ddl: Some(ddl),
            ..Default::default()
        });
    }
    let ext = optional(p, "SELECT e.extversion::text, d.description::text,
                (SELECT count(*) FROM pg_catalog.pg_depend dep WHERE dep.refobjid=e.oid AND dep.deptype='e')::int8
         FROM pg_catalog.pg_extension e
         JOIN pg_catalog.pg_namespace n ON n.oid=e.extnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=e.oid AND d.classoid='pg_extension'::regclass
         WHERE n.nspname=$1 AND e.extname=$2", &[&schema, &name])
    .await?;
    let Some(r) = ext else {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "Objeto {schema}.{name} não encontrado",
                "Object {schema}.{name} not found"
            )
        ));
    };
    let version: String = r.get(0);
    let comment: Option<String> = r.get(1);
    let owned: i64 = r.get(2);
    let mut ddl = String::new();
    if let Some(c) = &comment {
        ddl.push_str(&format!("-- {c}\n"));
    }
    ddl.push_str(&crate::trf!(
        "-- Versão {version}; a extensão traz {owned} objeto(s).\nCREATE EXTENSION IF NOT EXISTS {} WITH SCHEMA {} VERSION {};", "-- Version {version}; the extension brings {owned} object(s).\nCREATE EXTENSION IF NOT EXISTS {} WITH SCHEMA {} VERSION {};",
        quote_ident(name, Dialect::Postgres),
        quote_ident(schema, Dialect::Postgres),
        crate::domain::sql::literal::string_literal(&version, Dialect::Postgres)
    ));
    Ok(TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: "extension".into(),
        comment,
        ddl: Some(ddl),
        ..Default::default()
    })
}

/// pg_sequences exists since PG 10; older servers fall back to the table-like DDL.
async fn pg_sequence_ddl(p: &impl Ask, schema: &str, name: &str) -> Option<String> {
    let r = optional(p, "SELECT data_type::text, start_value, min_value, max_value, increment_by, cycle, cache_size, last_value
         FROM pg_catalog.pg_sequences WHERE schemaname=$1 AND sequencename=$2", &[&schema, &name])
    .await
    .ok()??;
    let q = format!(
        "{}.{}",
        quote_ident(schema, Dialect::Postgres),
        quote_ident(name, Dialect::Postgres)
    );
    let last: Option<i64> = r.get(7);
    let mut s = format!(
        "CREATE SEQUENCE {q}\n    AS {}\n    INCREMENT BY {}\n    MINVALUE {}\n    MAXVALUE {}\n    START WITH {}\n    CACHE {}\n    {}CYCLE;",
        r.get::<String>(0),
        r.get::<i64>(4),
        r.get::<i64>(2),
        r.get::<i64>(3),
        r.get::<i64>(1),
        r.get::<i64>(6),
        if r.get::<bool>(5) { "" } else { "NO " },
    );
    let owner: Option<String> = scalar(p, "SELECT quote_ident(tn.nspname)||'.'||quote_ident(t.relname)||'.'||quote_ident(a.attname)
         FROM pg_catalog.pg_class s JOIN pg_catalog.pg_namespace sn ON sn.oid=s.relnamespace
         JOIN pg_catalog.pg_depend d ON d.objid=s.oid AND d.classid='pg_class'::regclass AND d.deptype IN ('a','i')
         JOIN pg_catalog.pg_class t ON t.oid=d.refobjid JOIN pg_catalog.pg_namespace tn ON tn.oid=t.relnamespace
         JOIN pg_catalog.pg_attribute a ON a.attrelid=t.oid AND a.attnum=d.refobjsubid
         WHERE sn.nspname=$1 AND s.relname=$2 LIMIT 1", &[&schema, &name])
    .await
    .ok()
    .flatten();
    if let Some(o) = owner {
        s.push_str(&format!("\n\nALTER SEQUENCE {q} OWNED BY {o};"));
    }
    s.push_str(&match last {
        Some(v) => crate::trf!(
            "\n\n-- Último valor usado: {v}",
            "\n\n-- Last value used: {v}"
        ),
        None => crate::i18n::tr("\n\n-- Ainda não foi usada", "\n\n-- Not used yet").to_string(),
    });
    Some(s)
}
