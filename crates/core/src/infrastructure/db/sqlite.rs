//! SQLite.

use std::str::FromStr;
use std::time::Duration;

use anyhow::{anyhow, Context, Result};
use futures::TryStreamExt;
use sqlx::pool::PoolConnection;
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions, SqliteRow};
use sqlx::{Column, Either, Executor, Row, TypeInfo, ValueRef};

use super::sqlx_util::{db_error, friendly, ready};
use super::{group_columns, Driver, DriverSession};
use crate::application::ports::RowSink;
use crate::domain::model::*;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

#[derive(Clone)]
pub struct Pool(SqlitePool);

pub struct Session(PoolConnection<sqlx::Sqlite>);

impl Driver for Pool {
    type Session = Session;

    async fn connect(cfg: &ConnectionConfig) -> Result<Self> {
        let file = cfg
            .file
            .clone()
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| cfg.database.clone());
        if file.is_empty() {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Informe o arquivo do banco SQLite",
                    "Enter the SQLite database file"
                )
            ));
        }
        let o = if file == ":memory:" {
            SqliteConnectOptions::from_str("sqlite::memory:")?
        } else {
            SqliteConnectOptions::new()
                .filename(&file)
                .create_if_missing(false)
        }
        .read_only(cfg.read_only)
        .foreign_keys(true);
        // One connection keeps temp tables and transactions consistent
        // between the editor and the object tree for in-memory databases.
        let max = if file == ":memory:" { 1 } else { 4 };
        let pool = SqlitePoolOptions::new()
            .max_connections(max)
            .acquire_timeout(Duration::from_secs(10))
            .connect_with(o)
            .await
            .map_err(friendly)
            .with_context(|| crate::trf!("Não consegui abrir {file}", "Couldn't open {file}"))?;
        Ok(Pool(pool))
    }

    async fn close(&self) {
        self.0.close().await
    }

    async fn session(&self) -> Result<Session> {
        Ok(Session(self.0.acquire().await?))
    }

    async fn server_info(&self) -> Result<ServerInfo> {
        let v: String = sqlx::query_scalar("select sqlite_version()")
            .fetch_one(&self.0)
            .await?;
        Ok(ServerInfo {
            dialect: Dialect::Sqlite,
            version: format!("SQLite {v}"),
            database: "main".into(),
            user: String::new(),
        })
    }

    async fn cancel(&self, _backend: i64) -> Result<()> {
        Err(anyhow!(
            "{}",
            crate::trf!(
                "O SQLite não permite cancelar um comando em andamento",
                "SQLite can't cancel a running command"
            )
        ))
    }

    async fn schemas(&self) -> Result<Vec<SchemaInfo>> {
        let rows = sqlx::query("PRAGMA database_list")
            .fetch_all(&self.0)
            .await?;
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

    async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>> {
        lite_objects(&self.0, schema).await
    }

    async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails> {
        lite_details(&self.0, schema, name).await
    }

    async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>> {
        let qs = quote_ident(schema, Dialect::Sqlite);
        let rows = sqlx::query(ready(format!(
            "SELECT m.name, c.name FROM {qs}.sqlite_master m JOIN pragma_table_info(m.name, ?) c
             WHERE m.type IN ('table','view') ORDER BY m.name, c.cid"
        )))
        .bind(schema)
        .fetch_all(&self.0)
        .await?;
        Ok(group_columns(rows.iter().map(|r| (r.get(0), r.get(1)))))
    }
}

impl DriverSession for Session {
    async fn backend_id(&mut self) -> Option<i64> {
        None
    }

    async fn use_schema(&mut self, _schema: &str) -> bool {
        // Unqualified names already resolve across attached files.
        true
    }

    async fn run(&mut self, sql: &str, limit: usize, rs: &mut ResultSet) -> Result<(), DbError> {
        run(&mut self.0, sql, limit, rs).await.map_err(db_error)
    }

    async fn complete_columns(&mut self, sql: &str, rs: &mut ResultSet) {
        if rs.is_query && rs.columns.is_empty() {
            // No rows came back, so ask for the column list.
            if let Ok(d) = self
                .0
                .describe(sqlx::SqlSafeStr::into_sql_str(ready(sql)))
                .await
            {
                rs.columns = d.columns().iter().map(column_info).collect();
            }
        }
    }

    async fn run_simple(&mut self, sql: &str) -> Result<()> {
        self.0.execute(sqlx::raw_sql(ready(sql))).await?;
        Ok(())
    }

    async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64> {
        let mut n = 0;
        let mut s = sqlx::raw_sql(ready(sql)).fetch(&mut *self.0);
        while let Some(row) = s.try_next().await? {
            if n == 0 {
                sink.header(&columns(&row))?;
            }
            let mut rec = Vec::with_capacity(row.len());
            for i in 0..row.len() {
                rec.push(value(&row, i)?);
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

fn column_info(c: &sqlx::sqlite::SqliteColumn) -> ColumnInfo {
    let t = c.type_info().name().to_string();
    ColumnInfo {
        name: c.name().to_string(),
        kind: kind_of(&t),
        type_name: t,
    }
}

/// The columns of a result. NUMERIC, DECIMAL(10,2) and calculated columns come
/// as "NULL" from the driver: there, the first row says what they hold.
fn columns(row: &SqliteRow) -> Vec<ColumnInfo> {
    let mut all: Vec<ColumnInfo> = row.columns().iter().map(column_info).collect();
    for (i, c) in all.iter_mut().enumerate() {
        if c.type_name != "NULL" {
            continue;
        }
        if let Ok(v) = row.try_get_raw(i) {
            if !v.is_null() {
                c.type_name = v.type_info().name().to_string();
                c.kind = kind_of(&c.type_name);
            }
        }
    }
    all
}

async fn run(
    c: &mut PoolConnection<sqlx::Sqlite>,
    sql: &str,
    limit: usize,
    rs: &mut ResultSet,
) -> Result<(), sqlx::Error> {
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
                    rs.columns = columns(&row);
                }
                if rs.rows.len() >= limit {
                    rs.truncated = true;
                    break;
                }
                let mut out = Vec::with_capacity(rs.columns.len());
                for i in 0..rs.columns.len() {
                    out.push(value(&row, i)?);
                }
                rs.rows.push(out);
            }
        }
    }
    Ok(())
}

/// A value by its storage class, which in SQLite belongs to the value and not
/// to the column.
fn value(row: &SqliteRow, i: usize) -> Result<serde_json::Value, sqlx::Error> {
    use serde_json::Value;
    let raw = row.try_get_raw(i)?;
    if raw.is_null() {
        return Ok(Value::Null);
    }
    let ty = raw.type_info().name().to_ascii_uppercase();
    Ok(match ty.as_str() {
        "INTEGER" => {
            let n: i64 = row.try_get_unchecked(i)?;
            if n.unsigned_abs() <= (1u64 << 53) {
                Value::from(n)
            } else {
                Value::String(n.to_string())
            }
        }
        "REAL" => {
            let f: f64 = row.try_get_unchecked(i)?;
            serde_json::Number::from_f64(f)
                .map(Value::Number)
                .unwrap_or(Value::String(f.to_string()))
        }
        "BLOB" => {
            let b: Vec<u8> = row.try_get_unchecked(i)?;
            Value::String(format!("X'{}'", hex::encode_upper(b)))
        }
        _ => {
            let s: String = row.try_get_unchecked(i)?;
            Value::String(s)
        }
    })
}

// ---------------------------------------------------------------- catalog

fn lite_master(schema: &str) -> String {
    format!("{}.sqlite_master", quote_ident(schema, Dialect::Sqlite))
}

async fn lite_objects(p: &sqlx::SqlitePool, schema: &str) -> Result<Vec<ObjectInfo>> {
    let sql = format!(
        "SELECT name, type, tbl_name FROM {} WHERE type IN ('table','view','trigger') ORDER BY type, name",
        lite_master(schema)
    );
    let rows = sqlx::query(ready(sql)).fetch_all(p).await?;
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

async fn lite_details(p: &sqlx::SqlitePool, schema: &str, name: &str) -> Result<TableDetails> {
    let master = lite_master(schema);
    let row = sqlx::query(ready(format!(
        "SELECT type, sql FROM {master} WHERE name=?"
    )))
    .bind(name)
    .fetch_optional(p)
    .await?
    .ok_or_else(|| {
        anyhow!(
            "{}",
            crate::trf!("Objeto {name} não encontrado", "Object {name} not found")
        )
    })?;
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
    let qs = quote_ident(schema, Dialect::Sqlite);
    // table_xinfo also lists generated columns (hidden = 2 or 3).
    let rows = sqlx::query(ready(format!("SELECT cid, name, type, \"notnull\", dflt_value, pk, hidden FROM {qs}.pragma_table_xinfo(?)")))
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
    let idx = sqlx::query(ready(format!(
        "SELECT name, \"unique\", origin FROM {qs}.pragma_index_list(?)"
    )))
    .bind(name)
    .fetch_all(p)
    .await?;
    for r in idx {
        let iname: String = r.get(0);
        let origin: String = r.get(2);
        let cols: Vec<String> = sqlx::query_scalar(ready(format!(
            "SELECT coalesce(name, '<expressão>') FROM {qs}.pragma_index_info(?) ORDER BY seqno"
        )))
        .bind(&iname)
        .fetch_all(p)
        .await?;
        let def: Option<String> = sqlx::query_scalar(ready(format!(
            "SELECT sql FROM {master} WHERE type='index' AND name=?"
        )))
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
    let fks = sqlx::query(ready(format!(
        "SELECT id, seq, \"table\", \"from\", \"to\", on_update, on_delete FROM {qs}.pragma_foreign_key_list(?) ORDER BY id, seq"
    )))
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
        let q = format!("{qs}.{}", quote_ident(name, Dialect::Sqlite));
        // Exact counts are cheap enough for a local file up to a few million rows.
        t.row_estimate = sqlx::query_scalar::<_, i64>(ready(format!("SELECT count(*) FROM {q}")))
            .fetch_one(p)
            .await
            .ok();
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn columns_the_driver_does_not_name_take_the_type_of_the_value() {
        let p = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let row = sqlx::raw_sql(
            "CREATE TABLE t (a NUMERIC, b DECIMAL(10,2), c TEXT, d NUMERIC);
             INSERT INTO t VALUES (180, 1.5, 'x', NULL);
             SELECT a, b, c, d, a + b AS e FROM t",
        )
        .fetch_one(&p)
        .await
        .unwrap();
        let got: Vec<(String, bool)> = columns(&row)
            .into_iter()
            .map(|c| (c.type_name, c.kind == ValueKind::Number))
            .collect();
        let is = |t: &str, n: bool| (t.to_string(), n);
        assert_eq!(
            got,
            [
                is("INTEGER", true),
                is("REAL", true),
                is("TEXT", false),
                is("NULL", false),
                is("REAL", true)
            ]
        );
    }
}
