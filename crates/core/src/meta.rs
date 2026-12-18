//! Database object metadata: schemas, objects, columns, indexes, constraints
//! and DDL.
//!
//! The PostgreSQL catalog queries are adapted from DBeaver CE
//! (plugins/org.jkiss.dbeaver.ext.postgresql, Apache-2.0): PostgreDatabase
//! (schema list and utility-schema rules), PostgreSchema (relations by
//! relkind, attributes with pg_get_expr defaults, constraints, indexes) and
//! PostgreServerExtensionBase (version-dependent columns). See NOTICE.

use anyhow::{anyhow, Result};
use sqlx::Row;

use crate::db::{my_str, Pool};
use crate::model::*;

// ---------------------------------------------------------------- helpers

/// PostgreSQL key words that can't stand unquoted as a table or column name
/// (reserved, type/function-name and column-name categories).
const PG_KEYWORDS: &[&str] = &[
    "all",
    "analyse",
    "analyze",
    "and",
    "any",
    "array",
    "as",
    "asc",
    "asymmetric",
    "authorization",
    "between",
    "bigint",
    "binary",
    "bit",
    "boolean",
    "both",
    "case",
    "cast",
    "char",
    "character",
    "check",
    "coalesce",
    "collate",
    "collation",
    "column",
    "concurrently",
    "constraint",
    "create",
    "cross",
    "current_catalog",
    "current_date",
    "current_role",
    "current_schema",
    "current_time",
    "current_timestamp",
    "current_user",
    "dec",
    "decimal",
    "default",
    "deferrable",
    "desc",
    "distinct",
    "do",
    "else",
    "end",
    "except",
    "exists",
    "extract",
    "false",
    "fetch",
    "float",
    "for",
    "foreign",
    "freeze",
    "from",
    "full",
    "grant",
    "greatest",
    "group",
    "grouping",
    "having",
    "ilike",
    "in",
    "initially",
    "inner",
    "inout",
    "int",
    "integer",
    "intersect",
    "interval",
    "into",
    "is",
    "isnull",
    "join",
    "json",
    "json_array",
    "json_arrayagg",
    "json_exists",
    "json_object",
    "json_objectagg",
    "json_query",
    "json_scalar",
    "json_serialize",
    "json_table",
    "json_value",
    "lateral",
    "leading",
    "least",
    "left",
    "like",
    "limit",
    "localtime",
    "localtimestamp",
    "merge_action",
    "national",
    "natural",
    "nchar",
    "none",
    "normalize",
    "not",
    "notnull",
    "null",
    "nullif",
    "numeric",
    "offset",
    "on",
    "only",
    "or",
    "order",
    "out",
    "outer",
    "overlaps",
    "overlay",
    "placing",
    "position",
    "precision",
    "primary",
    "real",
    "references",
    "returning",
    "right",
    "row",
    "select",
    "session_user",
    "setof",
    "similar",
    "smallint",
    "some",
    "substring",
    "symmetric",
    "system_user",
    "table",
    "tablesample",
    "then",
    "time",
    "timestamp",
    "to",
    "trailing",
    "treat",
    "trim",
    "true",
    "union",
    "unique",
    "user",
    "using",
    "values",
    "varchar",
    "variadic",
    "verbose",
    "when",
    "where",
    "window",
    "with",
    "xmlattributes",
    "xmlconcat",
    "xmlelement",
    "xmlexists",
    "xmlforest",
    "xmlnamespaces",
    "xmlparse",
    "xmlpi",
    "xmlroot",
    "xmlserialize",
    "xmltable",
];

/// Quotes an identifier. PostgreSQL names are left bare when that reads the
/// same to the server (lower case, no special characters, not a key word),
/// the way pg_dump prints them.
pub fn quote_ident(name: &str, dialect: crate::split::Dialect) -> String {
    use crate::split::Dialect::*;
    match dialect {
        Mysql => format!("`{}`", name.replace('`', "``")),
        Clickhouse => format!("`{}`", name.replace('\\', "\\\\").replace('`', "\\`")),
        Postgres if is_plain_pg_ident(name) => name.to_string(),
        _ => format!("\"{}\"", name.replace('"', "\"\"")),
    }
}

fn is_plain_pg_ident(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '$')
        && !PG_KEYWORDS.contains(&name)
}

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

pub async fn schemas(pool: &Pool) -> Result<Vec<SchemaInfo>> {
    match pool {
        Pool::Pg(p) => {
            // DBeaver: PostgreDatabase.SchemaCache + PostgreSchema.isUtilitySchema
            let rows = sqlx::query(
                "SELECT n.nspname::text, d.description::text FROM pg_catalog.pg_namespace n
                 LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=n.oid AND d.objsubid=0 AND d.classoid='pg_namespace'::regclass
                 ORDER BY n.nspname",
            )
            .fetch_all(p)
            .await?;
            Ok(rows
                .into_iter()
                .filter_map(|r| {
                    let name: String = r.get(0);
                    if name.starts_with("pg_toast") || name.starts_with("pg_temp") {
                        return None;
                    }
                    let system = name == "information_schema" || name.starts_with("pg_");
                    Some(SchemaInfo {
                        name,
                        system,
                        comment: r.get(1),
                    })
                })
                .collect())
        }
        Pool::My(p) => {
            let rows = sqlx::query("SELECT CAST(SCHEMA_NAME AS CHAR) FROM information_schema.SCHEMATA ORDER BY SCHEMA_NAME")
                .fetch_all(p)
                .await?;
            Ok(rows
                .iter()
                .filter_map(|r| my_str(r, 0))
                .map(|name| {
                    let system = matches!(
                        name.as_str(),
                        "mysql" | "information_schema" | "performance_schema" | "sys"
                    );
                    SchemaInfo {
                        name,
                        system,
                        comment: None,
                    }
                })
                .collect())
        }
        Pool::Ch(c) => {
            let rows = c
                .select(
                    "SELECT name, comment FROM system.databases ORDER BY name",
                    &[],
                )
                .await?;
            Ok(rows
                .into_iter()
                .map(|r| {
                    let name = col(&r, 0);
                    let system = matches!(
                        name.as_str(),
                        "system" | "INFORMATION_SCHEMA" | "information_schema"
                    );
                    SchemaInfo {
                        name,
                        system,
                        comment: opt(&r, 1),
                    }
                })
                .collect())
        }
        Pool::Lite(p) => {
            let rows = sqlx::query("PRAGMA database_list").fetch_all(p).await?;
            Ok(rows
                .into_iter()
                .map(|r| r.get::<String, _>(1))
                .filter(|n| n != "temp")
                .map(|name| SchemaInfo {
                    name,
                    system: false,
                    comment: None,
                })
                .collect())
        }
    }
}

// ---------------------------------------------------------------- objects

pub async fn objects(pool: &Pool, schema: &str) -> Result<Vec<ObjectInfo>> {
    match pool {
        Pool::Pg(p) => pg_objects(p, schema).await,
        Pool::My(p) => my_objects(p, schema).await,
        Pool::Lite(p) => lite_objects(p, schema).await,
        Pool::Ch(c) => ch_objects(c, schema).await,
    }
}

async fn pg_version(p: &sqlx::PgPool) -> i32 {
    sqlx::query_scalar::<_, String>("SHOW server_version_num")
        .fetch_one(p)
        .await
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(100000)
}

async fn pg_objects(p: &sqlx::PgPool, schema: &str) -> Result<Vec<ObjectInfo>> {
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
    let mut out: Vec<ObjectInfo> = sqlx::query(&sql)
        .bind(schema)
        .fetch_all(p)
        .await?
        .into_iter()
        .map(|r| {
            let kind = match r.get::<String, _>(1).as_str() {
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
    for r in sqlx::query(&sql).bind(schema).fetch_all(p).await? {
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
    Ok(out)
}

async fn my_objects(p: &sqlx::MySqlPool, schema: &str) -> Result<Vec<ObjectInfo>> {
    let rows = sqlx::query(
        "SELECT CAST(TABLE_NAME AS CHAR), CAST(TABLE_TYPE AS CHAR), CAST(TABLE_COMMENT AS CHAR), CAST(TABLE_ROWS AS CHAR)
         FROM information_schema.TABLES WHERE TABLE_SCHEMA=? ORDER BY TABLE_NAME",
    )
    .bind(schema)
    .fetch_all(p)
    .await?;
    let mut out: Vec<ObjectInfo> = rows
        .iter()
        .map(|r| {
            let ty = my_str(r, 1).unwrap_or_default();
            let kind = if ty.contains("VIEW") { "view" } else { "table" };
            ObjectInfo {
                name: my_str(r, 0).unwrap_or_default(),
                kind: kind.into(),
                comment: my_str(r, 2).filter(|c| !c.is_empty() && c != "VIEW"),
                // InnoDB statistics can be far off on tables that were just loaded, so the
                // tree shows no estimate for MySQL; the table view counts instead.
                row_estimate: None,
                detail: None,
            }
        })
        .collect();
    let rows = sqlx::query(
        "SELECT CAST(ROUTINE_NAME AS CHAR), CAST(ROUTINE_TYPE AS CHAR), CAST(ROUTINE_COMMENT AS CHAR)
         FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA=? ORDER BY ROUTINE_NAME",
    )
    .bind(schema)
    .fetch_all(p)
    .await?;
    for r in &rows {
        let kind = if my_str(r, 1).unwrap_or_default() == "PROCEDURE" {
            "procedure"
        } else {
            "function"
        };
        out.push(ObjectInfo {
            name: my_str(r, 0).unwrap_or_default(),
            kind: kind.into(),
            comment: my_str(r, 2).filter(|c| !c.is_empty()),
            row_estimate: None,
            detail: None,
        });
    }
    let rows = sqlx::query(
        "SELECT CAST(TRIGGER_NAME AS CHAR), CAST(CONCAT(ACTION_TIMING,' ',EVENT_MANIPULATION,' ON ',EVENT_OBJECT_TABLE) AS CHAR)
         FROM information_schema.TRIGGERS WHERE TRIGGER_SCHEMA=? ORDER BY TRIGGER_NAME",
    )
    .bind(schema)
    .fetch_all(p)
    .await?;
    for r in &rows {
        out.push(ObjectInfo {
            name: my_str(r, 0).unwrap_or_default(),
            kind: "trigger".into(),
            comment: None,
            row_estimate: None,
            detail: my_str(r, 1),
        });
    }
    Ok(out)
}

fn lite_master(schema: &str) -> String {
    format!(
        "{}.sqlite_master",
        quote_ident(schema, crate::split::Dialect::Sqlite)
    )
}

async fn lite_objects(p: &sqlx::SqlitePool, schema: &str) -> Result<Vec<ObjectInfo>> {
    let sql = format!(
        "SELECT name, type, tbl_name FROM {} WHERE type IN ('table','view','trigger') ORDER BY type, name",
        lite_master(schema)
    );
    let rows = sqlx::query(&sql).fetch_all(p).await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            let name: String = r.get(0);
            let ty: String = r.get(1);
            let tbl: String = r.get(2);
            ObjectInfo {
                kind: if ty == "table" && name.starts_with("sqlite_") {
                    "system".into()
                } else {
                    ty.clone()
                },
                detail: if ty == "trigger" {
                    Some(format!("ON {tbl}"))
                } else {
                    None
                },
                name,
                comment: None,
                row_estimate: None,
            }
        })
        .collect())
}

// ---------------------------------------------------------------- table details

pub async fn table_details(pool: &Pool, schema: &str, name: &str) -> Result<TableDetails> {
    match pool {
        Pool::Pg(p) => pg_details(p, schema, name).await,
        Pool::My(p) => my_details(p, schema, name).await,
        Pool::Lite(p) => lite_details(p, schema, name).await,
        Pool::Ch(c) => ch_details(c, schema, name).await,
    }
}

async fn pg_details(p: &sqlx::PgPool, schema: &str, name: &str) -> Result<TableDetails> {
    let version = pg_version(p).await;
    let rel = sqlx::query(
        "SELECT c.oid::int8, c.relkind::text, d.description::text, CASE WHEN c.relkind='p' THEN (SELECT sum(NULLIF(ch.reltuples,-1))::int8 FROM pg_catalog.pg_inherits i JOIN pg_catalog.pg_class ch ON ch.oid=i.inhrelid WHERE i.inhparent=c.oid) ELSE NULLIF(c.reltuples,-1)::int8 END,
                CASE WHEN c.relkind='p' THEN (SELECT sum(pg_catalog.pg_total_relation_size(i.inhrelid))::int8 FROM pg_catalog.pg_inherits i WHERE i.inhparent=c.oid)
                     WHEN c.relkind IN ('r','m','t') THEN pg_catalog.pg_total_relation_size(c.oid) END
         FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=c.oid AND d.objsubid=0 AND d.classoid='pg_class'::regclass
         WHERE n.nspname=$1 AND c.relname=$2",
    )
    .bind(schema)
    .bind(name)
    .fetch_optional(p)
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
    for r in sqlx::query(&sql).bind(oid).fetch_all(p).await? {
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
            nullable: !r.get::<bool, _>(3),
            default: if gen == "s" { None } else { default },
            comment: r.get(5),
            primary_key: false,
            extra,
        });
    }

    // DBeaver: PostgreSchema.ConstraintCache. Column lists are resolved in SQL
    // with ordinality so composite keys keep their order.
    let rows = sqlx::query(
        "SELECT c.conname::text, c.contype::text, pg_catalog.pg_get_constraintdef(c.oid, true)::text,
                rn.nspname::text, rt.relname::text,
                ARRAY(SELECT a.attname::text FROM unnest(c.conkey) WITH ORDINALITY k(n,o)
                      JOIN pg_catalog.pg_attribute a ON a.attrelid=c.conrelid AND a.attnum=k.n ORDER BY k.o),
                ARRAY(SELECT a.attname::text FROM unnest(c.confkey) WITH ORDINALITY k(n,o)
                      JOIN pg_catalog.pg_attribute a ON a.attrelid=c.confrelid AND a.attnum=k.n ORDER BY k.o),
                c.confupdtype::text, c.confdeltype::text
         FROM pg_catalog.pg_constraint c
         LEFT OUTER JOIN pg_catalog.pg_class rt ON rt.oid=c.confrelid
         LEFT OUTER JOIN pg_catalog.pg_namespace rn ON rn.oid=rt.relnamespace
         WHERE c.conrelid=$1::int8::oid
         ORDER BY CASE c.contype WHEN 'p' THEN 0 WHEN 'u' THEN 1 WHEN 'f' THEN 2 ELSE 3 END, c.conname",
    )
    .bind(oid)
    .fetch_all(p)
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
                pg_action(&r.get::<String, _>(7))
            } else {
                None
            },
            on_delete: if fk {
                pg_action(&r.get::<String, _>(8))
            } else {
                None
            },
        });
    }

    // DBeaver: PostgreSchema.IndexCache.
    let rows = sqlx::query(
        "SELECT ic.relname::text, i.indisunique, i.indisprimary, am.amname::text,
                pg_catalog.pg_get_indexdef(i.indexrelid)::text,
                ARRAY(SELECT pg_catalog.pg_get_indexdef(i.indexrelid, k, true)::text
                      FROM generate_series(1, i.indnatts) k ORDER BY k)
         FROM pg_catalog.pg_index i
         JOIN pg_catalog.pg_class ic ON ic.oid=i.indexrelid
         JOIN pg_catalog.pg_am am ON am.oid=ic.relam
         WHERE i.indrelid=$1::int8::oid
         ORDER BY i.indisprimary DESC, ic.relname",
    )
    .bind(oid)
    .fetch_all(p)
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
            let def: Option<String> =
                sqlx::query_scalar("SELECT pg_catalog.pg_get_viewdef($1::int8::oid, true)::text")
                    .bind(oid)
                    .fetch_one(p)
                    .await?;
            let q = format!(
                "{}.{}",
                quote_ident(schema, crate::split::Dialect::Postgres),
                quote_ident(name, crate::split::Dialect::Postgres)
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

async fn pg_routine_details(p: &sqlx::PgPool, schema: &str, name: &str) -> Result<TableDetails> {
    let rows = sqlx::query(
        "SELECT pg_catalog.pg_get_functiondef(p.oid)::text, d.description::text
         FROM pg_catalog.pg_proc p JOIN pg_catalog.pg_namespace n ON n.oid=p.pronamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=p.oid AND d.objsubid=0 AND d.classoid='pg_proc'::regclass
         WHERE n.nspname=$1 AND p.proname=$2",
    )
    .bind(schema)
    .bind(name)
    .fetch_all(p)
    .await
    .unwrap_or_default();
    if rows.is_empty() {
        return Err(anyhow!("Objeto {schema}.{name} não encontrado"));
    }
    let ddl = rows
        .iter()
        .map(|r| format!("{};", r.get::<String, _>(0).trim_end()))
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

/// pg_sequences exists since PG 10; older servers fall back to the table-like DDL.
async fn pg_sequence_ddl(p: &sqlx::PgPool, schema: &str, name: &str) -> Option<String> {
    let r = sqlx::query(
        "SELECT data_type::text, start_value, min_value, max_value, increment_by, cycle, cache_size, last_value
         FROM pg_catalog.pg_sequences WHERE schemaname=$1 AND sequencename=$2",
    )
    .bind(schema)
    .bind(name)
    .fetch_optional(p)
    .await
    .ok()??;
    let q = format!(
        "{}.{}",
        quote_ident(schema, crate::split::Dialect::Postgres),
        quote_ident(name, crate::split::Dialect::Postgres)
    );
    let last: Option<i64> = r.get(7);
    let mut s = format!(
        "CREATE SEQUENCE {q}\n    AS {}\n    INCREMENT BY {}\n    MINVALUE {}\n    MAXVALUE {}\n    START WITH {}\n    CACHE {}\n    {}CYCLE;",
        r.get::<String, _>(0),
        r.get::<i64, _>(4),
        r.get::<i64, _>(2),
        r.get::<i64, _>(3),
        r.get::<i64, _>(1),
        r.get::<i64, _>(6),
        if r.get::<bool, _>(5) { "" } else { "NO " },
    );
    let owner: Option<String> = sqlx::query_scalar(
        "SELECT quote_ident(tn.nspname)||'.'||quote_ident(t.relname)||'.'||quote_ident(a.attname)
         FROM pg_catalog.pg_class s JOIN pg_catalog.pg_namespace sn ON sn.oid=s.relnamespace
         JOIN pg_catalog.pg_depend d ON d.objid=s.oid AND d.classid='pg_class'::regclass AND d.deptype IN ('a','i')
         JOIN pg_catalog.pg_class t ON t.oid=d.refobjid JOIN pg_catalog.pg_namespace tn ON tn.oid=t.relnamespace
         JOIN pg_catalog.pg_attribute a ON a.attrelid=t.oid AND a.attnum=d.refobjsubid
         WHERE sn.nspname=$1 AND s.relname=$2 LIMIT 1",
    )
    .bind(schema)
    .bind(name)
    .fetch_optional(p)
    .await
    .ok()
    .flatten();
    if let Some(o) = owner {
        s.push_str(&format!("\n\nALTER SEQUENCE {q} OWNED BY {o};"));
    }
    s.push_str(&match last {
        Some(v) => format!("\n\n-- Último valor usado: {v}"),
        None => "\n\n-- Ainda não foi usada".to_string(),
    });
    Some(s)
}

fn pg_table_ddl(t: &TableDetails) -> String {
    use crate::split::Dialect::Postgres;
    let q = |s: &str| quote_ident(s, Postgres);
    let full = format!("{}.{}", q(&t.schema), q(&t.name));
    let mut lines: Vec<String> = t
        .columns
        .iter()
        .map(|c| {
            let mut s = format!("    {} {}", q(&c.name), c.data_type);
            if let Some(e) = &c.extra {
                s.push(' ');
                s.push_str(e);
            }
            if let Some(d) = &c.default {
                s.push_str(&format!(" DEFAULT {d}"));
            }
            if !c.nullable {
                s.push_str(" NOT NULL");
            }
            s
        })
        .collect();
    for c in &t.constraints {
        if let Some(d) = &c.definition {
            lines.push(format!("    CONSTRAINT {} {}", q(&c.name), d));
        }
    }
    let kw = if t.kind == "foreign" {
        "CREATE FOREIGN TABLE"
    } else {
        "CREATE TABLE"
    };
    let mut out = format!("{kw} {full} (\n{}\n);", lines.join(",\n"));
    for i in &t.indexes {
        let backs_constraint = t.constraints.iter().any(|c| c.name == i.name);
        if !backs_constraint {
            if let Some(d) = &i.definition {
                out.push_str(&format!("\n{d};"));
            }
        }
    }
    let lit = |s: &str| format!("'{}'", s.replace('\'', "''"));
    if let Some(c) = &t.comment {
        out.push_str(&format!("\n\nCOMMENT ON TABLE {full} IS {};", lit(c)));
    }
    for c in &t.columns {
        if let Some(cm) = &c.comment {
            out.push_str(&format!(
                "\nCOMMENT ON COLUMN {full}.{} IS {};",
                q(&c.name),
                lit(cm)
            ));
        }
    }
    out
}

async fn my_details(p: &sqlx::MySqlPool, schema: &str, name: &str) -> Result<TableDetails> {
    let rel = sqlx::query(
        "SELECT CAST(TABLE_TYPE AS CHAR), CAST(TABLE_COMMENT AS CHAR), CAST(TABLE_ROWS AS CHAR), CAST(DATA_LENGTH + INDEX_LENGTH AS CHAR)
         FROM information_schema.TABLES WHERE TABLE_SCHEMA=? AND TABLE_NAME=?",
    )
    .bind(schema)
    .bind(name)
    .fetch_optional(p)
    .await?;
    let Some(rel) = rel else {
        return my_routine_details(p, schema, name).await;
    };
    let is_view = my_str(&rel, 0).unwrap_or_default().contains("VIEW");
    let mut t = TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: if is_view { "view" } else { "table" }.into(),
        comment: my_str(&rel, 1).filter(|c| !c.is_empty() && c != "VIEW"),
        row_estimate: if is_view {
            None
        } else {
            my_str(&rel, 2)
                .and_then(|s| s.parse().ok())
                .filter(|n: &i64| *n > 0)
        },
        size_bytes: my_str(&rel, 3).and_then(|s| s.parse().ok()),
        ..Default::default()
    };
    if !is_view && t.row_estimate.unwrap_or(0) < 200_000 {
        let q = format!(
            "{}.{}",
            quote_ident(schema, crate::split::Dialect::Mysql),
            quote_ident(name, crate::split::Dialect::Mysql)
        );
        if let Ok(n) = sqlx::query_scalar::<_, i64>(&format!("SELECT COUNT(*) FROM {q}"))
            .fetch_one(p)
            .await
        {
            t.row_estimate = Some(n);
        }
    }
    let rows = sqlx::query(
        "SELECT CAST(COLUMN_NAME AS CHAR), ORDINAL_POSITION, CAST(COLUMN_TYPE AS CHAR), CAST(IS_NULLABLE AS CHAR),
                CAST(COLUMN_DEFAULT AS CHAR), CAST(COLUMN_COMMENT AS CHAR), CAST(COLUMN_KEY AS CHAR), CAST(EXTRA AS CHAR)
         FROM information_schema.COLUMNS WHERE TABLE_SCHEMA=? AND TABLE_NAME=? ORDER BY ORDINAL_POSITION",
    )
    .bind(schema)
    .bind(name)
    .fetch_all(p)
    .await?;
    for r in &rows {
        t.columns.push(ColumnMeta {
            name: my_str(r, 0).unwrap_or_default(),
            position: my_str(r, 1).and_then(|s| s.parse().ok()).unwrap_or(0),
            data_type: my_str(r, 2).unwrap_or_default(),
            nullable: my_str(r, 3).as_deref() == Some("YES"),
            default: my_str(r, 4),
            comment: my_str(r, 5).filter(|c| !c.is_empty()),
            primary_key: my_str(r, 6).as_deref() == Some("PRI"),
            extra: my_str(r, 7).filter(|c| !c.is_empty()),
        });
    }
    let rows = sqlx::query(
        "SELECT CAST(INDEX_NAME AS CHAR), NON_UNIQUE, CAST(COLUMN_NAME AS CHAR), CAST(INDEX_TYPE AS CHAR), CAST(EXPRESSION AS CHAR)
         FROM information_schema.STATISTICS WHERE TABLE_SCHEMA=? AND TABLE_NAME=? ORDER BY INDEX_NAME='PRIMARY' DESC, INDEX_NAME, SEQ_IN_INDEX",
    )
    .bind(schema)
    .bind(name)
    .fetch_all(p)
    .await;
    // EXPRESSION only exists in MySQL 8; fall back without it.
    let rows = match rows {
        Ok(r) => r,
        Err(_) => sqlx::query(
            "SELECT CAST(INDEX_NAME AS CHAR), NON_UNIQUE, CAST(COLUMN_NAME AS CHAR), CAST(INDEX_TYPE AS CHAR), NULL
             FROM information_schema.STATISTICS WHERE TABLE_SCHEMA=? AND TABLE_NAME=? ORDER BY INDEX_NAME='PRIMARY' DESC, INDEX_NAME, SEQ_IN_INDEX",
        )
        .bind(schema)
        .bind(name)
        .fetch_all(p)
        .await?,
    };
    for r in &rows {
        let iname = my_str(r, 0).unwrap_or_default();
        let col = my_str(r, 2)
            .or_else(|| my_str(r, 4).map(|e| format!("({e})")))
            .unwrap_or_default();
        if let Some(ix) = t.indexes.iter_mut().find(|i| i.name == iname) {
            ix.columns.push(col);
        } else {
            t.indexes.push(IndexMeta {
                primary: iname == "PRIMARY",
                unique: my_str(r, 1).as_deref() == Some("0"),
                method: my_str(r, 3),
                columns: vec![col],
                definition: None,
                name: iname,
            });
        }
    }
    let rows = sqlx::query(
        "SELECT CAST(k.CONSTRAINT_NAME AS CHAR), CAST(k.COLUMN_NAME AS CHAR), CAST(k.REFERENCED_TABLE_SCHEMA AS CHAR),
                CAST(k.REFERENCED_TABLE_NAME AS CHAR), CAST(k.REFERENCED_COLUMN_NAME AS CHAR),
                CAST(r.UPDATE_RULE AS CHAR), CAST(r.DELETE_RULE AS CHAR)
         FROM information_schema.KEY_COLUMN_USAGE k
         JOIN information_schema.REFERENTIAL_CONSTRAINTS r
           ON r.CONSTRAINT_SCHEMA=k.CONSTRAINT_SCHEMA AND r.CONSTRAINT_NAME=k.CONSTRAINT_NAME AND r.TABLE_NAME=k.TABLE_NAME
         WHERE k.TABLE_SCHEMA=? AND k.TABLE_NAME=? AND k.REFERENCED_TABLE_NAME IS NOT NULL
         ORDER BY k.CONSTRAINT_NAME, k.ORDINAL_POSITION",
    )
    .bind(schema)
    .bind(name)
    .fetch_all(p)
    .await?;
    for r in &rows {
        let cname = my_str(r, 0).unwrap_or_default();
        let col = my_str(r, 1).unwrap_or_default();
        let rcol = my_str(r, 4).unwrap_or_default();
        if let Some(c) = t.constraints.iter_mut().find(|c| c.name == cname) {
            c.columns.push(col);
            c.ref_columns.push(rcol);
        } else {
            t.constraints.push(ConstraintMeta {
                name: cname,
                kind: "foreign".into(),
                columns: vec![col],
                ref_schema: my_str(r, 2),
                ref_table: my_str(r, 3),
                ref_columns: vec![rcol],
                on_update: my_str(r, 5),
                on_delete: my_str(r, 6),
                definition: None,
            });
        }
    }
    let pk: Vec<String> = t
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.clone())
        .collect();
    if !pk.is_empty() {
        t.constraints.insert(
            0,
            ConstraintMeta {
                name: "PRIMARY".into(),
                kind: "primary".into(),
                columns: pk,
                ..Default::default()
            },
        );
    }
    let q = format!(
        "{}.{}",
        quote_ident(schema, crate::split::Dialect::Mysql),
        quote_ident(name, crate::split::Dialect::Mysql)
    );
    let show = if is_view {
        format!("SHOW CREATE VIEW {q}")
    } else {
        format!("SHOW CREATE TABLE {q}")
    };
    if let Ok(r) = sqlx::raw_sql(&show).fetch_one(p).await {
        t.ddl = my_str(&r, 1).map(|s| format!("{s};"));
    }
    Ok(t)
}

async fn my_routine_details(p: &sqlx::MySqlPool, schema: &str, name: &str) -> Result<TableDetails> {
    let ty = sqlx::query("SELECT CAST(ROUTINE_TYPE AS CHAR) FROM information_schema.ROUTINES WHERE ROUTINE_SCHEMA=? AND ROUTINE_NAME=?")
        .bind(schema)
        .bind(name)
        .fetch_optional(p)
        .await?
        .and_then(|r| my_str(&r, 0));
    let q = format!(
        "{}.{}",
        quote_ident(schema, crate::split::Dialect::Mysql),
        quote_ident(name, crate::split::Dialect::Mysql)
    );
    let (kind, show, col) = match ty.as_deref() {
        Some("PROCEDURE") => ("procedure", format!("SHOW CREATE PROCEDURE {q}"), 2),
        Some(_) => ("function", format!("SHOW CREATE FUNCTION {q}"), 2),
        None => ("trigger", format!("SHOW CREATE TRIGGER {q}"), 2),
    };
    let r = sqlx::raw_sql(&show)
        .fetch_one(p)
        .await
        .map_err(|_| anyhow!("Objeto {schema}.{name} não encontrado"))?;
    Ok(TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: kind.into(),
        ddl: Some(my_str(&r, col).map(|s| format!("DELIMITER //\n{s} //\nDELIMITER ;")).unwrap_or_else(|| {
            "-- O servidor não mostrou a definição deste objeto.\n-- No MySQL isso exige ser o dono dele ou ter o privilégio SHOW_ROUTINE.".to_string()
        })),
        ..Default::default()
    })
}

async fn lite_details(p: &sqlx::SqlitePool, schema: &str, name: &str) -> Result<TableDetails> {
    let master = lite_master(schema);
    let row = sqlx::query(&format!("SELECT type, sql FROM {master} WHERE name=?"))
        .bind(name)
        .fetch_optional(p)
        .await?
        .ok_or_else(|| anyhow!("Objeto {name} não encontrado"))?;
    let ty: String = row.get(0);
    let mut t = TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: ty.clone(),
        ddl: row.get::<Option<String>, _>(1).map(|s| format!("{s};")),
        ..Default::default()
    };
    if ty == "trigger" {
        return Ok(t);
    }
    let qs = quote_ident(schema, crate::split::Dialect::Sqlite);
    // table_xinfo also lists generated columns (hidden = 2 or 3).
    let rows = sqlx::query(&format!("SELECT cid, name, type, \"notnull\", dflt_value, pk, hidden FROM {qs}.pragma_table_xinfo(?)"))
        .bind(name)
        .fetch_all(p)
        .await?;
    for r in rows {
        let hidden: i64 = r.get(6);
        if hidden == 1 {
            continue;
        }
        let pk: i64 = r.get(5);
        t.columns.push(ColumnMeta {
            position: r.get::<i64, _>(0) + 1,
            name: r.get(1),
            data_type: r.get(2),
            nullable: r.get::<i64, _>(3) == 0 && pk == 0,
            default: r.get(4),
            primary_key: pk > 0,
            extra: if hidden >= 2 {
                Some("GENERATED".into())
            } else {
                None
            },
            comment: None,
        });
    }
    let pk: Vec<String> = t
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.clone())
        .collect();
    if !pk.is_empty() {
        t.constraints.push(ConstraintMeta {
            name: "PRIMARY KEY".into(),
            kind: "primary".into(),
            columns: pk,
            ..Default::default()
        });
    }
    let idx = sqlx::query(&format!(
        "SELECT name, \"unique\", origin FROM {qs}.pragma_index_list(?)"
    ))
    .bind(name)
    .fetch_all(p)
    .await?;
    for r in idx {
        let iname: String = r.get(0);
        let origin: String = r.get(2);
        let cols: Vec<String> = sqlx::query_scalar(&format!(
            "SELECT coalesce(name, '<expressão>') FROM {qs}.pragma_index_info(?) ORDER BY seqno"
        ))
        .bind(&iname)
        .fetch_all(p)
        .await?;
        let def: Option<String> = sqlx::query_scalar(&format!(
            "SELECT sql FROM {master} WHERE type='index' AND name=?"
        ))
        .bind(&iname)
        .fetch_optional(p)
        .await?
        .flatten();
        if let Some(d) = &def {
            if let Some(ddl) = t.ddl.as_mut() {
                ddl.push_str(&format!("\n{d};"));
            }
        }
        t.indexes.push(IndexMeta {
            name: iname,
            unique: r.get::<i64, _>(1) == 1,
            primary: origin == "pk",
            columns: cols,
            method: None,
            definition: def,
        });
    }
    let fks = sqlx::query(&format!(
        "SELECT id, seq, \"table\", \"from\", \"to\", on_update, on_delete FROM {qs}.pragma_foreign_key_list(?) ORDER BY id, seq"
    ))
    .bind(name)
    .fetch_all(p)
    .await?;
    for r in fks {
        let id: i64 = r.get(0);
        let cname = format!("fk_{id}");
        let from: String = r.get(3);
        let to: Option<String> = r.get(4);
        if let Some(c) = t.constraints.iter_mut().find(|c| c.name == cname) {
            c.columns.push(from);
            c.ref_columns.push(to.unwrap_or_default());
        } else {
            t.constraints.push(ConstraintMeta {
                name: cname,
                kind: "foreign".into(),
                columns: vec![from],
                ref_schema: Some(schema.into()),
                ref_table: Some(r.get(2)),
                ref_columns: vec![to.unwrap_or_default()],
                on_update: Some(r.get(5)),
                on_delete: Some(r.get(6)),
                definition: None,
            });
        }
    }
    if ty == "table" {
        let q = format!("{qs}.{}", quote_ident(name, crate::split::Dialect::Sqlite));
        // Exact counts are cheap enough for a local file up to a few million rows.
        t.row_estimate = sqlx::query_scalar::<_, i64>(&format!("SELECT count(*) FROM {q}"))
            .fetch_one(p)
            .await
            .ok();
    }
    Ok(t)
}

// ---------------------------------------------------------------- ClickHouse

fn col(r: &[Option<String>], i: usize) -> String {
    r.get(i).cloned().flatten().unwrap_or_default()
}

fn opt(r: &[Option<String>], i: usize) -> Option<String> {
    r.get(i).cloned().flatten().filter(|s| !s.is_empty())
}

fn num(r: &[Option<String>], i: usize) -> Option<i64> {
    opt(r, i).and_then(|s| s.parse().ok())
}

fn ch_kind(engine: &str) -> &'static str {
    match engine {
        "View" | "LiveView" | "WindowView" => "view",
        "MaterializedView" => "matview",
        "Dictionary" => "dictionary",
        _ => "table",
    }
}

async fn ch_objects(c: &crate::clickhouse::Client, schema: &str) -> Result<Vec<ObjectInfo>> {
    let rows = c
        .select(
            "SELECT name, engine, comment, total_rows FROM system.tables
             WHERE database = {db:String} AND NOT is_temporary AND NOT startsWith(name, '.inner') ORDER BY name",
            &[("db", schema)],
        )
        .await?;
    let mut out: Vec<ObjectInfo> = rows
        .iter()
        .map(|r| {
            let kind = ch_kind(&col(r, 1));
            ObjectInfo {
                name: col(r, 0),
                kind: kind.into(),
                comment: opt(r, 2),
                row_estimate: if kind == "table" { num(r, 3) } else { None },
                detail: None,
            }
        })
        .collect();
    // SQL functions are global; the tree lists them under `default`.
    if schema == "default" {
        if let Ok(rows) = c
            .select(
                "SELECT name FROM system.functions WHERE origin = 'SQLUserDefined' ORDER BY name",
                &[],
            )
            .await
        {
            for r in rows {
                out.push(ObjectInfo {
                    name: col(&r, 0),
                    kind: "function".into(),
                    comment: None,
                    row_estimate: None,
                    detail: None,
                });
            }
        }
    }
    Ok(out)
}

async fn ch_details(
    c: &crate::clickhouse::Client,
    schema: &str,
    name: &str,
) -> Result<TableDetails> {
    let p = [("db", schema), ("t", name)];
    let rel = c
        .select(
            "SELECT engine, comment, total_rows, total_bytes, primary_key, sorting_key, partition_key, engine_full
             FROM system.tables WHERE database = {db:String} AND name = {t:String}",
            &p,
        )
        .await?
        .into_iter()
        .next();
    let Some(rel) = rel else {
        let f = c
            .select("SELECT create_query FROM system.functions WHERE name = {t:String} AND origin = 'SQLUserDefined'", &p)
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| anyhow!("Objeto {schema}.{name} não encontrado"))?;
        return Ok(TableDetails {
            schema: schema.into(),
            name: name.into(),
            kind: "function".into(),
            ddl: opt(&f, 0).map(|d| format!("{d};")),
            ..Default::default()
        });
    };
    let engine = col(&rel, 0);
    let kind = ch_kind(&engine);
    let mut t = TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: kind.into(),
        comment: opt(&rel, 1),
        row_estimate: num(&rel, 2),
        size_bytes: num(&rel, 3),
        engine: Some(engine.clone()).filter(|e| !e.is_empty()),
        ..Default::default()
    };
    for r in c
        .select(
            "SELECT name, position, type, default_kind, default_expression, comment, is_in_primary_key, compression_codec
             FROM system.columns WHERE database = {db:String} AND table = {t:String} ORDER BY position",
            &p,
        )
        .await?
    {
        let ty = col(&r, 2);
        let default_kind = col(&r, 3);
        let mut extra = vec![];
        if matches!(default_kind.as_str(), "MATERIALIZED" | "ALIAS" | "EPHEMERAL") {
            extra.push(default_kind.to_lowercase());
        }
        if let Some(codec) = opt(&r, 7) {
            extra.push(codec);
        }
        t.columns.push(ColumnMeta {
            name: col(&r, 0),
            position: num(&r, 1).unwrap_or(0),
            nullable: ty.starts_with("Nullable("),
            data_type: ty,
            default: opt(&r, 4),
            comment: opt(&r, 5),
            primary_key: col(&r, 6) == "1",
            extra: if extra.is_empty() { None } else { Some(extra.join(" ")) },
        });
    }
    let keys = |s: Option<String>| -> Vec<String> {
        s.map(|k| k.split(", ").map(str::to_string).collect())
            .unwrap_or_default()
    };
    if let Some(pk) = opt(&rel, 4) {
        t.indexes.push(IndexMeta {
            name: "PRIMARY KEY".into(),
            columns: keys(Some(pk.clone())),
            unique: false,
            primary: true,
            method: None,
            definition: Some(format!("PRIMARY KEY ({pk})")),
        });
    }
    if let Some(sk) = opt(&rel, 5).filter(|sk| Some(sk) != opt(&rel, 4).as_ref()) {
        t.indexes.push(IndexMeta {
            name: "ORDER BY".into(),
            columns: keys(Some(sk.clone())),
            definition: Some(format!("ORDER BY ({sk})")),
            ..Default::default()
        });
    }
    if let Some(pk) = opt(&rel, 6) {
        t.indexes.push(IndexMeta {
            name: "PARTITION BY".into(),
            columns: vec![pk.clone()],
            definition: Some(format!("PARTITION BY {pk}")),
            ..Default::default()
        });
    }
    if let Ok(rows) = c
        .select(
            "SELECT name, expr, type_full, granularity FROM system.data_skipping_indices
             WHERE database = {db:String} AND table = {t:String} ORDER BY name",
            &p,
        )
        .await
    {
        for r in rows {
            t.indexes.push(IndexMeta {
                name: col(&r, 0),
                columns: vec![col(&r, 1)],
                method: opt(&r, 2),
                definition: Some(format!(
                    "INDEX {} {} TYPE {} GRANULARITY {}",
                    col(&r, 0),
                    col(&r, 1),
                    col(&r, 2),
                    col(&r, 3)
                )),
                ..Default::default()
            });
        }
    }
    let q = format!(
        "{}.{}",
        quote_ident(schema, crate::split::Dialect::Clickhouse),
        quote_ident(name, crate::split::Dialect::Clickhouse)
    );
    let what = if kind == "dictionary" {
        "DICTIONARY"
    } else {
        "TABLE"
    };
    if let Ok(rows) = c.select(&format!("SHOW CREATE {what} {q}"), &[]).await {
        t.ddl = rows
            .into_iter()
            .next()
            .and_then(|r| opt(&r, 0))
            .map(|d| format!("{d};"));
    }
    if kind != "table" {
        t.row_estimate = None;
        t.size_bytes = None;
    }
    Ok(t)
}

// ---------------------------------------------------------------- autocomplete

/// Table → column names for one schema, used by the editor's autocomplete.
pub async fn completion_schema(pool: &Pool, schema: &str) -> Result<Vec<(String, Vec<String>)>> {
    let mut out: Vec<(String, Vec<String>)> = vec![];
    let mut push = |t: String, c: String| match out.last_mut() {
        Some((lt, cols)) if *lt == t => cols.push(c),
        _ => out.push((t, vec![c])),
    };
    match pool {
        Pool::Pg(p) => {
            for r in sqlx::query(
                "SELECT c.relname::text, a.attname::text FROM pg_catalog.pg_attribute a
                 JOIN pg_catalog.pg_class c ON c.oid=a.attrelid JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
                 WHERE n.nspname=$1 AND c.relkind IN ('r','p','v','m','f') AND a.attnum>0 AND NOT a.attisdropped
                 ORDER BY c.relname, a.attnum LIMIT 50000",
            )
            .bind(schema)
            .fetch_all(p)
            .await?
            {
                push(r.get(0), r.get(1));
            }
        }
        Pool::My(p) => {
            for r in sqlx::query(
                "SELECT CAST(TABLE_NAME AS CHAR), CAST(COLUMN_NAME AS CHAR) FROM information_schema.COLUMNS
                 WHERE TABLE_SCHEMA=? ORDER BY TABLE_NAME, ORDINAL_POSITION LIMIT 50000",
            )
            .bind(schema)
            .fetch_all(p)
            .await?
            {
                push(my_str(&r, 0).unwrap_or_default(), my_str(&r, 1).unwrap_or_default());
            }
        }
        Pool::Ch(c) => {
            for r in c
                .select(
                    "SELECT table, name FROM system.columns WHERE database = {db:String} ORDER BY table, position LIMIT 50000",
                    &[("db", schema)],
                )
                .await?
            {
                push(col(&r, 0), col(&r, 1));
            }
        }
        Pool::Lite(p) => {
            let qs = quote_ident(schema, crate::split::Dialect::Sqlite);
            for r in sqlx::query(&format!(
                "SELECT m.name, c.name FROM {qs}.sqlite_master m JOIN pragma_table_info(m.name, ?) c
                 WHERE m.type IN ('table','view') ORDER BY m.name, c.cid"
            ))
            .bind(schema)
            .fetch_all(p)
            .await?
            {
                push(r.get(0), r.get(1));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::quote_ident;
    use crate::split::Dialect::*;

    #[test]
    fn identifiers_are_quoted_only_when_needed() {
        assert_eq!(quote_ident("pedidos", Postgres), "pedidos");
        assert_eq!(quote_ident("itens_2026", Postgres), "itens_2026");
        assert_eq!(quote_ident("user", Postgres), "\"user\"");
        assert_eq!(quote_ident("Pedidos", Postgres), "\"Pedidos\"");
        assert_eq!(quote_ident("ação", Postgres), "\"ação\"");
        assert_eq!(quote_ident("2026", Postgres), "\"2026\"");
        assert_eq!(
            quote_ident("Tabela \"Estranha\"", Postgres),
            "\"Tabela \"\"Estranha\"\"\""
        );
        assert_eq!(quote_ident("", Postgres), "\"\"");
        assert_eq!(quote_ident("a`b", Mysql), "`a``b`");
        assert_eq!(quote_ident("x", Sqlite), "\"x\"");
    }
}
