//! PostgreSQL.
//!
//! The catalog queries are adapted from DBeaver CE
//! (plugins/org.jkiss.dbeaver.ext.postgresql, Apache-2.0): PostgreDatabase
//! (schema list and utility-schema rules), PostgreSchema (relations by
//! relkind, attributes with pg_get_expr defaults, constraints, indexes) and
//! PostgreServerExtensionBase (version-dependent columns). See NOTICE.

use std::str::FromStr;
use std::time::Duration;

use anyhow::Result;
use futures::TryStreamExt;
use sqlx::pool::PoolConnection;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions, PgSslMode};
use sqlx::{Column, Either, Executor, Row, TypeInfo, ValueRef};

use super::sqlx_util::{db_error, friendly, ready};
use super::{group_columns, pg_catalog, tls, Driver, DriverSession};
use crate::application::ports::RowSink;
use crate::domain::model::*;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;
use crate::domain::sql::statement::WRAP_PREFIX;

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
        if let Some(files) = &cfg.ssl {
            let pem = tls::read(files)?;
            if let Some(ca) = pem.ca {
                o = o.ssl_root_cert_from_pem(ca);
            }
            if let Some((cert, key)) = pem.identity {
                o = o
                    .ssl_client_cert_from_pem(cert)
                    .ssl_client_key_from_pem(key);
            }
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
        pg_catalog::objects(&self.0, schema).await
    }

    async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails> {
        pg_catalog::details(&self.0, schema, name).await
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
            if let Ok(d) = self
                .0
                .describe(sqlx::SqlSafeStr::into_sql_str(ready(sql)))
                .await
            {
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
        self.0.execute(sqlx::raw_sql(ready(sql))).await?;
        Ok(())
    }

    async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64> {
        let mut n = 0;
        let mut cols: Vec<ColumnInfo> = vec![];
        let mut s = sqlx::raw_sql(ready(sql)).fetch(&mut *self.0);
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
    let mut stream = sqlx::raw_sql(ready(sql)).fetch_many(&mut **c);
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

impl pg_catalog::Ask for sqlx::PgPool {
    async fn ask(&self, sql: &str) -> Result<Vec<Vec<serde_json::Value>>> {
        let rows = sqlx::raw_sql(ready(sql.to_string()))
            .fetch_all(self)
            .await?;
        rows.iter()
            .map(|r| {
                (0..r.columns().len())
                    .map(|i| {
                        let v = r.try_get_raw(i)?;
                        Ok(match v.is_null() {
                            true => serde_json::Value::Null,
                            false => v.as_str().map_err(sqlx::Error::Decode)?.into(),
                        })
                    })
                    .collect()
            })
            .collect()
    }
}
