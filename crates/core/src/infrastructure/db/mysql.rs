//! MySQL and MariaDB.

use std::time::Duration;

use anyhow::{anyhow, Result};
use futures::TryStreamExt;
use sqlx::mysql::{MySqlConnectOptions, MySqlPool, MySqlPoolOptions, MySqlRow, MySqlSslMode};
use sqlx::pool::PoolConnection;
use sqlx::{Column, Either, Executor, Row, TypeInfo, ValueRef};

use super::sqlx_util::{db_error, friendly, ready};
use super::{group_columns, tls, Driver, DriverSession};
use crate::application::ports::RowSink;
use crate::domain::model::*;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

#[derive(Clone)]
pub struct Pool(MySqlPool);

pub struct Session(PoolConnection<sqlx::MySql>);

impl Driver for Pool {
    type Session = Session;

    async fn connect(cfg: &ConnectionConfig) -> Result<Self> {
        let mut o = MySqlConnectOptions::new()
            .host(if cfg.host.is_empty() {
                "localhost"
            } else {
                &cfg.host
            })
            .port(cfg.port.unwrap_or(3306))
            .username(&cfg.user)
            .charset("utf8mb4");
        if !cfg.database.is_empty() {
            o = o.database(&cfg.database);
        }
        if let Some(p) = &cfg.password {
            o = o.password(p);
        }
        if let Some(m) = &cfg.ssl_mode {
            let mode = match m.as_str() {
                "disable" => MySqlSslMode::Disabled,
                "require" => MySqlSslMode::Required,
                "verify-ca" => MySqlSslMode::VerifyCa,
                "verify-full" => MySqlSslMode::VerifyIdentity,
                _ => MySqlSslMode::Preferred,
            };
            o = o.ssl_mode(mode);
        }
        if let Some(files) = &cfg.ssl {
            let pem = tls::read(files)?;
            if let Some(ca) = pem.ca {
                o = o.ssl_ca_from_pem(ca);
            }
            if let Some((cert, key)) = pem.identity {
                o = o
                    .ssl_client_cert_from_pem(cert)
                    .ssl_client_key_from_pem(key);
            }
        }
        let pool = MySqlPoolOptions::new()
            .max_connections(8)
            .acquire_timeout(Duration::from_secs(10))
            .after_connect(|conn, _| {
                Box::pin(async move {
                    // MySQL 8 caches table statistics for a day by default, so a
                    // freshly loaded table can read as empty. MariaDB lacks the
                    // variable, hence the ignored error.
                    let _ = conn
                        .execute("SET SESSION information_schema_stats_expiry = 0")
                        .await;
                    Ok(())
                })
            })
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
        let r = sqlx::query("select cast(version() as char), cast(coalesce(database(),'') as char), cast(current_user() as char)")
            .fetch_one(&self.0)
            .await?;
        Ok(ServerInfo {
            dialect: Dialect::Mysql,
            version: my_str(&r, 0).unwrap_or_default(),
            database: my_str(&r, 1).unwrap_or_default(),
            user: my_str(&r, 2).unwrap_or_default(),
        })
    }

    async fn cancel(&self, backend: i64) -> Result<()> {
        sqlx::raw_sql(ready(format!("KILL QUERY {backend}")))
            .execute(&self.0)
            .await?;
        Ok(())
    }

    async fn schemas(&self) -> Result<Vec<SchemaInfo>> {
        let rows = sqlx::query("SELECT CAST(SCHEMA_NAME AS CHAR) FROM information_schema.SCHEMATA ORDER BY SCHEMA_NAME")
            .fetch_all(&self.0)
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

    async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>> {
        my_objects(&self.0, schema).await
    }

    async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails> {
        my_details(&self.0, schema, name).await
    }

    async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>> {
        let rows = sqlx::query(
            "SELECT CAST(TABLE_NAME AS CHAR), CAST(COLUMN_NAME AS CHAR) FROM information_schema.COLUMNS
             WHERE TABLE_SCHEMA=? ORDER BY TABLE_NAME, ORDINAL_POSITION LIMIT 50000",
        )
        .bind(schema)
        .fetch_all(&self.0)
        .await?;
        Ok(group_columns(rows.iter().map(|r| {
            (
                my_str(r, 0).unwrap_or_default(),
                my_str(r, 1).unwrap_or_default(),
            )
        })))
    }
}

impl DriverSession for Session {
    async fn backend_id(&mut self) -> Option<i64> {
        sqlx::query_scalar::<_, u64>("select connection_id()")
            .fetch_one(&mut *self.0)
            .await
            .ok()
            .map(|v| v as i64)
    }

    async fn use_schema(&mut self, schema: &str) -> bool {
        let sql = format!("USE {}", quote_ident(schema, Dialect::Mysql));
        self.run_simple(&sql).await.is_ok()
    }

    async fn run(&mut self, sql: &str, limit: usize, rs: &mut ResultSet) -> Result<(), DbError> {
        run(&mut self.0, sql, limit, rs).await.map_err(db_error)
    }

    async fn complete_columns(&mut self, sql: &str, rs: &mut ResultSet) {
        if rs.is_query && rs.columns.is_empty() {
            // No rows came back, so ask the server for the column list.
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
        // Values go through the same conversion as the grid, so the file
        // matches what the user saw.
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
                if row.try_get_raw(i)?.is_null() {
                    rec.push(serde_json::Value::Null);
                    continue;
                }
                let b: Vec<u8> = row.try_get_unchecked(i)?;
                rec.push(value(col, &b));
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

fn column_info(c: &sqlx::mysql::MySqlColumn) -> ColumnInfo {
    let t = c.type_info().name().to_string();
    ColumnInfo {
        name: c.name().to_string(),
        kind: kind_of(&t),
        type_name: t,
    }
}

async fn run(
    c: &mut PoolConnection<sqlx::MySql>,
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
                    rs.columns = row.columns().iter().map(column_info).collect();
                }
                if rs.rows.len() >= limit {
                    rs.truncated = true;
                    break;
                }
                let mut out = Vec::with_capacity(rs.columns.len());
                for (i, col) in rs.columns.iter().enumerate() {
                    if row.try_get_raw(i)?.is_null() {
                        out.push(serde_json::Value::Null);
                        continue;
                    }
                    let bytes: Vec<u8> = row.try_get_unchecked(i)?;
                    out.push(value(col, &bytes));
                }
                rs.rows.push(out);
            }
        }
    }
    Ok(())
}

fn value(col: &ColumnInfo, bytes: &[u8]) -> serde_json::Value {
    let t = col.type_name.to_ascii_uppercase();
    if t == "BIT" {
        // BIT(n) arrives as raw big-endian bytes even in the text protocol.
        let bits: String = bytes.iter().map(|b| format!("{b:08b}")).collect();
        let trimmed = bits.trim_start_matches('0');
        return serde_json::Value::String(format!(
            "b'{}'",
            if trimmed.is_empty() { "0" } else { trimmed }
        ));
    }
    match std::str::from_utf8(bytes) {
        Ok(s)
            if !(col.kind == ValueKind::Binary
                && s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')) =>
        {
            text_to_json(&col.kind, &col.type_name, s)
        }
        _ => serde_json::Value::String(format!("0x{}", hex::encode_upper(bytes))),
    }
}

/// Reads a column as text whatever its declared type, which avoids the
/// VARBINARY/BLOB mismatches of information_schema in MySQL 8.
/// `COLUMN_DEFAULT` gives a text default without its quotes and an
/// expression without its parentheses; this turns both back into SQL, the
/// way `SHOW CREATE TABLE` writes them.
pub(crate) fn default_sql(raw: &str, extra: &str, column_type: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if extra.contains("DEFAULT_GENERATED") {
        let now = [
            "current_timestamp",
            "now(",
            "localtimestamp",
            "current_date",
            "curdate(",
        ];
        return if now.iter().any(|n| lower.starts_with(n)) {
            raw.to_string()
        } else {
            format!("({raw})")
        };
    }
    let ty = column_type.to_ascii_lowercase();
    let base = ty.split(['(', ' ']).next().unwrap_or("");
    let numeric = matches!(
        base,
        "tinyint"
            | "smallint"
            | "mediumint"
            | "int"
            | "integer"
            | "bigint"
            | "decimal"
            | "numeric"
            | "float"
            | "double"
            | "real"
            | "bool"
            | "boolean"
    );
    if (numeric && raw.parse::<f64>().is_ok()) || (ty.starts_with("bit") && lower.starts_with("b'"))
    {
        return raw.to_string();
    }
    format!("'{}'", raw.replace('\\', "\\\\").replace('\'', "''"))
}

fn my_str(r: &MySqlRow, i: usize) -> Option<String> {
    let raw = r.try_get_raw(i).ok()?;
    if raw.is_null() {
        return None;
    }
    if let Ok(s) = r.try_get_unchecked::<String, _>(i) {
        return Some(s);
    }
    if let Ok(b) = r.try_get_unchecked::<Vec<u8>, _>(i) {
        return Some(String::from_utf8_lossy(&b).into_owned());
    }
    if let Ok(n) = r.try_get_unchecked::<i64, _>(i) {
        return Some(n.to_string());
    }
    if let Ok(n) = r.try_get_unchecked::<u64, _>(i) {
        return Some(n.to_string());
    }
    None
}

// ---------------------------------------------------------------- catalog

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
    // Scheduled events (DBeaver: MySQLEvent). Reading them may need the
    // EVENT privilege; without it the list is just empty.
    let rows = sqlx::query(
        "SELECT CAST(EVENT_NAME AS CHAR), CAST(EVENT_TYPE AS CHAR), CAST(INTERVAL_VALUE AS CHAR), CAST(INTERVAL_FIELD AS CHAR),
                CAST(EXECUTE_AT AS CHAR), CAST(STATUS AS CHAR), CAST(EVENT_COMMENT AS CHAR)
         FROM information_schema.EVENTS WHERE EVENT_SCHEMA=? ORDER BY EVENT_NAME",
    )
    .bind(schema)
    .fetch_all(p)
    .await
    .unwrap_or_default();
    for r in &rows {
        let when = if my_str(r, 1).as_deref() == Some("RECURRING") {
            let n = my_str(r, 2).unwrap_or_default();
            let unit = my_str(r, 3).unwrap_or_default();
            crate::trf!(
                "a cada {n} {}",
                "every {n} {}",
                interval_unit(&unit, n.trim() == "1")
            )
        } else {
            format!("em {}", my_str(r, 4).unwrap_or_default())
        };
        let off = my_str(r, 5).is_some_and(|s| s != "ENABLED");
        out.push(ObjectInfo {
            name: my_str(r, 0).unwrap_or_default(),
            kind: "event".into(),
            comment: my_str(r, 6).filter(|c| !c.is_empty()),
            row_estimate: None,
            detail: Some(if off {
                format!("{when}, desligado")
            } else {
                when
            }),
        });
    }
    Ok(out)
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
            quote_ident(schema, Dialect::Mysql),
            quote_ident(name, Dialect::Mysql)
        );
        if let Ok(n) = sqlx::query_scalar::<_, i64>(ready(format!("SELECT COUNT(*) FROM {q}")))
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
            default: my_str(r, 4).map(|d| {
                default_sql(
                    &d,
                    my_str(r, 7).as_deref().unwrap_or(""),
                    &my_str(r, 2).unwrap_or_default(),
                )
            }),
            comment: my_str(r, 5).filter(|c| !c.is_empty()),
            primary_key: my_str(r, 6).as_deref() == Some("PRI"),
            extra: my_str(r, 7).filter(|c| !c.is_empty()),
        });
    }
    let rows = sqlx::query(
        "SELECT CAST(INDEX_NAME AS CHAR), CAST(NON_UNIQUE AS CHAR), CAST(COLUMN_NAME AS CHAR), CAST(INDEX_TYPE AS CHAR), CAST(EXPRESSION AS CHAR)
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
            "SELECT CAST(INDEX_NAME AS CHAR), CAST(NON_UNIQUE AS CHAR), CAST(COLUMN_NAME AS CHAR), CAST(INDEX_TYPE AS CHAR), NULL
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
        quote_ident(schema, Dialect::Mysql),
        quote_ident(name, Dialect::Mysql)
    );
    let show = if is_view {
        format!("SHOW CREATE VIEW {q}")
    } else {
        format!("SHOW CREATE TABLE {q}")
    };
    if let Ok(r) = sqlx::raw_sql(ready(show)).fetch_one(p).await {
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
        quote_ident(schema, Dialect::Mysql),
        quote_ident(name, Dialect::Mysql)
    );
    let is_event = ty.is_none()
        && sqlx::query(
            "SELECT 1 FROM information_schema.EVENTS WHERE EVENT_SCHEMA=? AND EVENT_NAME=?",
        )
        .bind(schema)
        .bind(name)
        .fetch_optional(p)
        .await
        .ok()
        .flatten()
        .is_some();
    let (kind, show, col) = match ty.as_deref() {
        Some("PROCEDURE") => ("procedure", format!("SHOW CREATE PROCEDURE {q}"), 2),
        Some(_) => ("function", format!("SHOW CREATE FUNCTION {q}"), 2),
        None if is_event => ("event", format!("SHOW CREATE EVENT {q}"), 3),
        None => ("trigger", format!("SHOW CREATE TRIGGER {q}"), 2),
    };
    let r = sqlx::raw_sql(ready(show)).fetch_one(p).await.map_err(|_| {
        anyhow!(
            "{}",
            crate::trf!(
                "Objeto {schema}.{name} não encontrado",
                "Object {schema}.{name} not found"
            )
        )
    })?;
    Ok(TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: kind.into(),
        ddl: Some(my_str(&r, col).map(|s| format!("DELIMITER //\n{s} //\nDELIMITER ;")).unwrap_or_else(|| {
            crate::i18n::tr("-- O servidor não mostrou a definição deste objeto.\n-- No MySQL isso exige ser o dono dele ou ter o privilégio SHOW_ROUTINE.", "-- The server didn't show this object's definition.\n-- In MySQL this requires owning it or having the SHOW_ROUTINE privilege.").to_string()
        })),
        ..Default::default()
    })
}

/// MySQL's INTERVAL_FIELD in words ("DAY" → "dia", "dias"). Compound units
/// like DAY_HOUR stay as MySQL writes them, in lower case.
fn interval_unit(field: &str, one: bool) -> String {
    let (a, b) = match field {
        "YEAR" => (
            crate::i18n::tr("ano", "year"),
            crate::i18n::tr("anos", "years"),
        ),
        "QUARTER" => (
            crate::i18n::tr("trimestre", "quarter"),
            crate::i18n::tr("trimestres", "quarters"),
        ),
        "MONTH" => (
            crate::i18n::tr("mês", "month"),
            crate::i18n::tr("meses", "months"),
        ),
        "WEEK" => (
            crate::i18n::tr("semana", "week"),
            crate::i18n::tr("semanas", "weeks"),
        ),
        "DAY" => (
            crate::i18n::tr("dia", "day"),
            crate::i18n::tr("dias", "days"),
        ),
        "HOUR" => (
            crate::i18n::tr("hora", "hour"),
            crate::i18n::tr("horas", "hours"),
        ),
        "MINUTE" => (
            crate::i18n::tr("minuto", "minute"),
            crate::i18n::tr("minutos", "minutes"),
        ),
        "SECOND" => (
            crate::i18n::tr("segundo", "second"),
            crate::i18n::tr("segundos", "seconds"),
        ),
        other => return other.to_lowercase(),
    };
    (if one { a } else { b }).to_string()
}
