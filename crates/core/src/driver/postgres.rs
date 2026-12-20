//! PostgreSQL.
//!
//! The catalog queries are adapted from DBeaver CE
//! (plugins/org.jkiss.dbeaver.ext.postgresql, Apache-2.0): PostgreDatabase
//! (schema list and utility-schema rules), PostgreSchema (relations by
//! relkind, attributes with pg_get_expr defaults, constraints, indexes) and
//! PostgreServerExtensionBase (version-dependent columns). See NOTICE.

use std::str::FromStr;
use std::time::Duration;

use anyhow::{anyhow, Result};
use futures::TryStreamExt;
use sqlx::pool::PoolConnection;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions, PgSslMode};
use sqlx::{Column, Either, Executor, Row, TypeInfo, ValueRef};

use super::sqlx_util::{db_error, friendly};
use super::{group_columns, quote_ident, Driver, DriverSession, RowSink, WRAP_PREFIX};
use crate::model::*;
use crate::split::Dialect;

#[derive(Clone)]
pub struct Pool(PgPool);

pub struct Session(PoolConnection<sqlx::Postgres>);

impl Driver for Pool {
    type Session = Session;

    async fn connect(cfg: &ConnectionConfig) -> Result<Self> {
        let mut o = PgConnectOptions::new()
            .host(if cfg.host.is_empty() {
                "localhost"
            } else {
                &cfg.host
            })
            .port(cfg.port.unwrap_or(5432))
            .username(&cfg.user)
            .application_name("Sonda");
        if !cfg.database.is_empty() {
            o = o.database(&cfg.database);
        }
        if let Some(p) = &cfg.password {
            o = o.password(p);
        }
        if let Some(m) = &cfg.ssl_mode {
            o = o.ssl_mode(PgSslMode::from_str(m).unwrap_or(PgSslMode::Prefer));
        }
        let pool = PgPoolOptions::new()
            .max_connections(8)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(o)
            .await
            .map_err(friendly)?;
        Ok(Pool(pool))
    }

    async fn close(&self) {
        self.0.close().await
    }

    async fn session(&self) -> Result<Session> {
        Ok(Session(self.0.acquire().await?))
    }

    async fn server_info(&self) -> Result<ServerInfo> {
        let (version, database, user): (String, String, String) =
            sqlx::query_as("select version(), current_database()::text, current_user::text")
                .fetch_one(&self.0)
                .await?;
        Ok(ServerInfo {
            dialect: Dialect::Postgres,
            version,
            database,
            user,
        })
    }

    async fn cancel(&self, backend: i64) -> Result<()> {
        sqlx::query("select pg_cancel_backend($1)")
            .bind(backend as i32)
            .execute(&self.0)
            .await?;
        Ok(())
    }

    async fn schemas(&self) -> Result<Vec<SchemaInfo>> {
        // DBeaver: PostgreDatabase.SchemaCache + PostgreSchema.isUtilitySchema
        let rows = sqlx::query(
            "SELECT n.nspname::text, d.description::text FROM pg_catalog.pg_namespace n
             LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=n.oid AND d.objsubid=0 AND d.classoid='pg_namespace'::regclass
             ORDER BY n.nspname",
        )
        .fetch_all(&self.0)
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

    async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>> {
        pg_objects(&self.0, schema).await
    }

    async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails> {
        pg_details(&self.0, schema, name).await
    }

    async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>> {
        let rows = sqlx::query(
            "SELECT c.relname::text, a.attname::text FROM pg_catalog.pg_attribute a
             JOIN pg_catalog.pg_class c ON c.oid=a.attrelid JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
             WHERE n.nspname=$1 AND c.relkind IN ('r','p','v','m','f') AND a.attnum>0 AND NOT a.attisdropped
             ORDER BY c.relname, a.attnum LIMIT 50000",
        )
        .bind(schema)
        .fetch_all(&self.0)
        .await?;
        Ok(group_columns(rows.iter().map(|r| (r.get(0), r.get(1)))))
    }

    /// Names are left bare when that reads the same to the server (lower
    /// case, no special characters, not a key word), the way pg_dump prints them.
    fn quote_ident(name: &str) -> String {
        if is_plain_pg_ident(name) {
            name.to_string()
        } else {
            format!("\"{}\"", name.replace('"', "\"\""))
        }
    }
}

impl DriverSession for Session {
    async fn backend_id(&mut self) -> Option<i64> {
        sqlx::query_scalar::<_, i32>("select pg_backend_pid()")
            .fetch_one(&mut *self.0)
            .await
            .ok()
            .map(i64::from)
    }

    async fn use_schema(&mut self, schema: &str) -> bool {
        let sql = if schema == "public" {
            "SET search_path TO public".to_string()
        } else {
            format!(
                "SET search_path TO {}, public",
                quote_ident(schema, Dialect::Postgres)
            )
        };
        self.run_simple(&sql).await.is_ok()
    }

    async fn run(&mut self, sql: &str, limit: usize, rs: &mut ResultSet) -> Result<(), DbError> {
        run(&mut self.0, sql, limit, rs).await.map_err(db_error)
    }

    fn retry_error(&self, first: DbError, retry: DbError) -> DbError {
        // Inside an explicit transaction the failed paged attempt aborts the
        // transaction, so the retry only says so; report the original error.
        if retry.code.as_deref() == Some("25P02") {
            let mut f = first;
            f.position = f
                .position
                .and_then(|p| p.checked_sub(WRAP_PREFIX))
                .filter(|p| *p > 0);
            return f;
        }
        retry
    }

    async fn complete_columns(&mut self, sql: &str, rs: &mut ResultSet) {
        if rs.is_query && rs.columns.is_empty() {
            // No rows came back, so ask the server for the column list.
            if let Ok(d) = self.0.describe(sql).await {
                rs.columns = d
                    .columns()
                    .iter()
                    .map(|c| {
                        let t = c.type_info().name().to_string();
                        ColumnInfo {
                            name: c.name().to_string(),
                            kind: kind_of(&t),
                            type_name: t,
                        }
                    })
                    .collect();
            }
        }
        for col in rs.columns.iter_mut() {
            if let Some(oid) = col
                .type_name
                .strip_prefix("oid:")
                .and_then(|o| o.parse::<i64>().ok())
            {
                let name: Option<String> =
                    sqlx::query_scalar("SELECT pg_catalog.format_type($1::int8::oid, NULL)")
                        .bind(oid)
                        .fetch_one(&mut *self.0)
                        .await
                        .ok();
                col.type_name = name.unwrap_or_else(|| "?".into()).to_uppercase();
                col.kind = kind_of(&col.type_name);
            }
        }
    }

    async fn run_simple(&mut self, sql: &str) -> Result<()> {
        self.0.execute(sql).await?;
        Ok(())
    }

    async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64> {
        let mut n = 0;
        let mut cols: Vec<ColumnInfo> = vec![];
        let mut s = sqlx::raw_sql(sql).fetch(&mut *self.0);
        while let Some(row) = s.try_next().await? {
            if n == 0 {
                cols = row.columns().iter().map(column_info).collect();
                sink.header(&cols)?;
            }
            let mut rec = Vec::with_capacity(row.len());
            for (i, col) in cols.iter().enumerate() {
                let v = row.try_get_raw(i)?;
                rec.push(if v.is_null() {
                    serde_json::Value::Null
                } else {
                    let s = v.as_str().map_err(sqlx::Error::Decode)?;
                    text_to_json(&col.kind, &col.type_name, s)
                });
            }
            sink.row(&rec)?;
            n += 1;
        }
        Ok(n)
    }

    fn close_on_drop(&mut self) {
        self.0.close_on_drop()
    }
}

fn column_info(c: &sqlx::postgres::PgColumn) -> ColumnInfo {
    let ti = c.type_info();
    // Extension types (citext, hstore, PostGIS…) have no built-in
    // name; keep the oid so complete_columns() can ask the server.
    let t = match (ti.name(), ti.oid()) {
        ("?", Some(oid)) => format!("oid:{}", oid.0),
        (n, _) => n.to_string(),
    };
    ColumnInfo {
        name: c.name().to_string(),
        kind: kind_of(&t),
        type_name: t,
    }
}

async fn run(
    c: &mut PoolConnection<sqlx::Postgres>,
    sql: &str,
    limit: usize,
    rs: &mut ResultSet,
) -> Result<(), sqlx::Error> {
    // The simple query protocol returns every value as text, exactly as
    // psql shows it, which covers arrays, ranges, enums and custom types.
    let mut stream = sqlx::raw_sql(sql).fetch_many(&mut **c);
    while let Some(item) = stream.try_next().await? {
        match item {
            Either::Left(done) => {
                if !rs.is_query {
                    rs.rows_affected = Some(rs.rows_affected.unwrap_or(0) + done.rows_affected());
                }
            }
            Either::Right(row) => {
                rs.is_query = true;
                rs.rows_affected = None;
                if rs.columns.is_empty() {
                    rs.columns = row.columns().iter().map(column_info).collect();
                }
                if rs.rows.len() >= limit {
                    rs.truncated = true;
                    break;
                }
                let mut out = Vec::with_capacity(rs.columns.len());
                for (i, col) in rs.columns.iter().enumerate() {
                    let v = row.try_get_raw(i)?;
                    if v.is_null() {
                        out.push(serde_json::Value::Null);
                    } else {
                        let s = v.as_str().map_err(sqlx::Error::Decode)?;
                        out.push(text_to_json(&col.kind, &col.type_name, s));
                    }
                }
                rs.rows.push(out);
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- catalog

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

    // Triggers, listed by name with the table they watch (DBeaver:
    // PostgreTableBase triggers); the ones that keep foreign keys stay out.
    let rows = sqlx::query(
        "SELECT t.tgname::text, c.relname::text, t.tgtype::int4, d.description::text
         FROM pg_catalog.pg_trigger t
         JOIN pg_catalog.pg_class c ON c.oid=t.tgrelid
         JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=t.oid AND d.classoid='pg_trigger'::regclass
         WHERE n.nspname=$1 AND NOT t.tgisinternal
         ORDER BY 1, 2",
    )
    .bind(schema)
    .fetch_all(p)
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

    // Extensions live in the schema that holds their objects.
    let rows = sqlx::query(
        "SELECT e.extname::text, e.extversion::text, d.description::text
         FROM pg_catalog.pg_extension e
         JOIN pg_catalog.pg_namespace n ON n.oid=e.extnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=e.oid AND d.classoid='pg_extension'::regclass
         WHERE n.nspname=$1 ORDER BY 1",
    )
    .bind(schema)
    .fetch_all(p)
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
        return pg_trigger_or_extension(p, schema, name).await;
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

async fn pg_trigger_or_extension(
    p: &sqlx::PgPool,
    schema: &str,
    name: &str,
) -> Result<TableDetails> {
    let triggers = sqlx::query(
        "SELECT pg_catalog.pg_get_triggerdef(t.oid, true)::text, d.description::text
         FROM pg_catalog.pg_trigger t
         JOIN pg_catalog.pg_class c ON c.oid=t.tgrelid
         JOIN pg_catalog.pg_namespace n ON n.oid=c.relnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=t.oid AND d.classoid='pg_trigger'::regclass
         WHERE n.nspname=$1 AND t.tgname=$2 AND NOT t.tgisinternal ORDER BY c.relname",
    )
    .bind(schema)
    .bind(name)
    .fetch_all(p)
    .await
    .unwrap_or_default();
    if !triggers.is_empty() {
        let ddl = triggers
            .iter()
            .map(|r| format!("{};", r.get::<String, _>(0)))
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
    let ext = sqlx::query(
        "SELECT e.extversion::text, d.description::text,
                (SELECT count(*) FROM pg_catalog.pg_depend dep WHERE dep.refobjid=e.oid AND dep.deptype='e')::int8
         FROM pg_catalog.pg_extension e
         JOIN pg_catalog.pg_namespace n ON n.oid=e.extnamespace
         LEFT OUTER JOIN pg_catalog.pg_description d ON d.objoid=e.oid AND d.classoid='pg_extension'::regclass
         WHERE n.nspname=$1 AND e.extname=$2",
    )
    .bind(schema)
    .bind(name)
    .fetch_optional(p)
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
        string_literal_pg(&version)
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

fn string_literal_pg(s: &str) -> String {
    crate::export::string_literal(s, Dialect::Postgres)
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
        quote_ident(schema, Dialect::Postgres),
        quote_ident(name, Dialect::Postgres)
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
        Some(v) => crate::trf!(
            "\n\n-- Último valor usado: {v}",
            "\n\n-- Last value used: {v}"
        ),
        None => crate::i18n::tr("\n\n-- Ainda não foi usada", "\n\n-- Not used yet").to_string(),
    });
    Some(s)
}

pub(crate) fn pg_table_ddl(t: &TableDetails) -> String {
    use Dialect::Postgres;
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
