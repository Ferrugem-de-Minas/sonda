//! Connections, sessions and statement execution for the three drivers.

use std::str::FromStr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context, Result};
use futures::TryStreamExt;
use sqlx::mysql::{MySqlConnectOptions, MySqlPool, MySqlPoolOptions, MySqlSslMode};
use sqlx::pool::PoolConnection;
use sqlx::postgres::{PgConnectOptions, PgPool, PgPoolOptions, PgSslMode};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePool, SqlitePoolOptions};
use sqlx::{Column, Either, Executor, MySql, Postgres, Row, Sqlite, TypeInfo, ValueRef};

use crate::clickhouse;
use crate::model::*;
use crate::split::{self, Dialect};

#[derive(Clone)]
pub enum Pool {
    Pg(PgPool),
    My(MySqlPool),
    Lite(SqlitePool),
    Ch(Arc<clickhouse::Client>),
}

pub enum Conn {
    Pg(PoolConnection<Postgres>),
    My(PoolConnection<MySql>),
    Lite(PoolConnection<Sqlite>),
    Ch(clickhouse::Session),
}

impl Pool {
    pub fn dialect(&self) -> Dialect {
        match self {
            Pool::Pg(_) => Dialect::Postgres,
            Pool::My(_) => Dialect::Mysql,
            Pool::Lite(_) => Dialect::Sqlite,
            Pool::Ch(_) => Dialect::Clickhouse,
        }
    }

    pub async fn acquire(&self) -> Result<Conn> {
        Ok(match self {
            Pool::Pg(p) => Conn::Pg(p.acquire().await?),
            Pool::My(p) => Conn::My(p.acquire().await?),
            Pool::Lite(p) => Conn::Lite(p.acquire().await?),
            Pool::Ch(c) => Conn::Ch(c.session()),
        })
    }

    pub async fn close(&self) {
        match self {
            Pool::Pg(p) => p.close().await,
            Pool::My(p) => p.close().await,
            Pool::Lite(p) => p.close().await,
            Pool::Ch(_) => {}
        }
    }
}

pub async fn connect(cfg: &ConnectionConfig) -> Result<Pool> {
    let timeout = Duration::from_secs(10);
    match cfg.dialect() {
        Dialect::Postgres => {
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
                .acquire_timeout(timeout)
                .connect_with(o)
                .await
                .map_err(friendly)?;
            Ok(Pool::Pg(pool))
        }
        Dialect::Mysql => {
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
            let pool = MySqlPoolOptions::new()
                .max_connections(8)
                .acquire_timeout(timeout)
                .after_connect(|conn, _| {
                    Box::pin(async move {
                        // MySQL 8 caches table statistics for a day by default, so a
                        // freshly loaded table can read as empty. MariaDB lacks the
                        // variable, hence the ignored error.
                        let _ = sqlx::Executor::execute(
                            &mut *conn,
                            "SET SESSION information_schema_stats_expiry = 0",
                        )
                        .await;
                        Ok(())
                    })
                })
                .connect_with(o)
                .await
                .map_err(friendly)?;
            Ok(Pool::My(pool))
        }
        Dialect::Sqlite => {
            let file = cfg
                .file
                .clone()
                .filter(|f| !f.is_empty())
                .unwrap_or_else(|| cfg.database.clone());
            if file.is_empty() {
                return Err(anyhow!("Informe o arquivo do banco SQLite"));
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
                .acquire_timeout(timeout)
                .connect_with(o)
                .await
                .map_err(friendly)
                .with_context(|| format!("Não consegui abrir {file}"))?;
            Ok(Pool::Lite(pool))
        }
        Dialect::Clickhouse => Ok(Pool::Ch(clickhouse::Client::connect(cfg).await?)),
    }
}

fn friendly(e: sqlx::Error) -> anyhow::Error {
    match &e {
        sqlx::Error::PoolTimedOut => {
            anyhow!("Tempo esgotado ao conectar. Confira host, porta e firewall.")
        }
        sqlx::Error::Io(io) => anyhow!("Falha de rede: {io}"),
        sqlx::Error::Database(d) => anyhow!("{}", d.message()),
        _ => anyhow!("{e}"),
    }
}

pub async fn server_info(pool: &Pool) -> Result<ServerInfo> {
    let (version, database, user): (String, String, String) = match pool {
        Pool::Pg(p) => {
            sqlx::query_as("select version(), current_database()::text, current_user::text")
                .fetch_one(p)
                .await?
        }
        Pool::My(p) => {
            let r = sqlx::query("select cast(version() as char), cast(coalesce(database(),'') as char), cast(current_user() as char)")
                .fetch_one(p)
                .await?;
            (
                my_str(&r, 0).unwrap_or_default(),
                my_str(&r, 1).unwrap_or_default(),
                my_str(&r, 2).unwrap_or_default(),
            )
        }
        Pool::Lite(p) => {
            let v: String = sqlx::query_scalar("select sqlite_version()")
                .fetch_one(p)
                .await?;
            (format!("SQLite {v}"), "main".into(), String::new())
        }
        Pool::Ch(c) => {
            let rows = c
                .select("SELECT version(), currentDatabase(), currentUser()", &[])
                .await?;
            let r = rows.into_iter().next().unwrap_or_default();
            let get = |i: usize| r.get(i).cloned().flatten().unwrap_or_default();
            (format!("ClickHouse {}", get(0)), get(1), get(2))
        }
    };
    Ok(ServerInfo {
        dialect: pool.dialect(),
        version,
        database,
        user,
    })
}

/// Reads a MySQL column as text whatever its declared type, which avoids the
/// VARBINARY/BLOB mismatches of information_schema in MySQL 8.
pub fn my_str(r: &sqlx::mysql::MySqlRow, i: usize) -> Option<String> {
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

pub fn db_error(e: &sqlx::Error) -> DbError {
    match e {
        sqlx::Error::Database(d) => {
            let mut out = DbError {
                message: d.message().to_string(),
                code: d.code().map(|c| c.to_string()),
                ..Default::default()
            };
            if let Some(pg) = d.try_downcast_ref::<sqlx::postgres::PgDatabaseError>() {
                out.detail = pg.detail().map(str::to_string);
                out.hint = pg.hint().map(str::to_string);
                if let Some(sqlx::postgres::PgErrorPosition::Original(p)) = pg.position() {
                    out.position = Some(p);
                }
            }
            out
        }
        other => DbError {
            message: other.to_string(),
            ..Default::default()
        },
    }
}

/// How a statement may be wrapped to fetch only one page of rows.
fn pageable(stmt: &str, dialect: Dialect) -> bool {
    let kw = split::leading_keyword(stmt, dialect);
    if !matches!(kw.as_str(), "SELECT" | "WITH" | "VALUES" | "TABLE") {
        return false;
    }
    let lower = split::strip_comments(stmt, dialect).to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .collect();
    let has = |w: &str| words.contains(&w);
    if has("into") || (has("for") && (has("update") || has("share"))) {
        return false;
    }
    if kw == "WITH" && (has("insert") || has("update") || has("delete") || has("merge")) {
        return false;
    }
    true
}

fn strip_trailing_semicolons(s: &str) -> &str {
    s.trim_end().trim_end_matches(';').trim_end()
}

fn wrap_page(stmt: &str, limit: usize, offset: usize) -> String {
    // The newline before the closing parenthesis keeps a trailing `-- comment` harmless.
    let mut s = format!(
        "SELECT * FROM (\n{}\n) sonda_q LIMIT {}",
        strip_trailing_semicolons(stmt),
        limit + 1
    );
    if offset > 0 {
        s.push_str(&format!(" OFFSET {offset}"));
    }
    s
}

const WRITE_KEYWORDS: &[&str] = &[
    "INSERT", "UPDATE", "DELETE", "MERGE", "CREATE", "ALTER", "DROP", "TRUNCATE", "GRANT",
    "REVOKE", "COMMENT", "REPLACE", "RENAME", "VACUUM", "REINDEX", "CLUSTER", "COPY", "CALL", "DO",
    "LOCK", "REFRESH", "IMPORT", "LOAD", "ATTACH", "DETACH", // ClickHouse
    "OPTIMIZE", "SYSTEM", "KILL", "EXCHANGE", "UNDROP", "MOVE", "BACKUP", "RESTORE",
];

pub fn is_write(stmt: &str, dialect: Dialect) -> bool {
    let kw = split::leading_keyword(stmt, dialect);
    if WRITE_KEYWORDS.contains(&kw.as_str()) {
        return true;
    }
    if kw == "WITH" {
        let lower = split::strip_comments(stmt, dialect).to_ascii_lowercase();
        return lower
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| matches!(w, "insert" | "update" | "delete" | "merge"));
    }
    false
}

pub struct ExecOptions {
    pub limit: usize,
    pub offset: usize,
    pub read_only: bool,
}

/// Runs one statement on a session connection and collects at most `limit` rows.
pub async fn execute(conn: &mut Conn, stmt: &split::Statement, opts: &ExecOptions) -> ResultSet {
    let dialect = match conn {
        Conn::Pg(_) => Dialect::Postgres,
        Conn::My(_) => Dialect::Mysql,
        Conn::Lite(_) => Dialect::Sqlite,
        Conn::Ch(_) => Dialect::Clickhouse,
    };
    let started = Instant::now();
    let mut rs = ResultSet {
        statement: stmt.text.clone(),
        start: stmt.start,
        end: stmt.end,
        columns: vec![],
        rows: vec![],
        rows_affected: None,
        truncated: false,
        offset: opts.offset,
        duration_ms: 0.0,
        error: None,
        is_query: false,
    };
    if opts.read_only && is_write(&stmt.text, dialect) {
        rs.error = Some(DbError {
            message: "Conexão somente leitura: este comando altera dados ou estrutura e não foi executado.".into(),
            ..Default::default()
        });
        return rs;
    }

    let wrapped = pageable(&stmt.text, dialect);
    let sql = if wrapped {
        wrap_page(&stmt.text, opts.limit, opts.offset)
    } else {
        stmt.text.clone()
    };
    if let Conn::Ch(s) = conn {
        let mut res = s.run(&sql, opts.limit, &mut rs).await;
        let syntax = matches!(&res, Err(e) if e.code.as_deref().is_some_and(|c| c.ends_with("SYNTAX_ERROR")));
        if syntax && wrapped {
            // FORMAT clauses and a few other forms can't sit in a subquery; the
            // retry also reports a syntax error at its place in the statement.
            // Other errors (a cancel above all) must not run the statement again.
            rs.rows.clear();
            rs.columns.clear();
            rs.is_query = false;
            res = s.run(&stmt.text, opts.limit, &mut rs).await;
        }
        if let Err(e) = res {
            rs.rows.clear();
            rs.error = Some(e);
        }
        rs.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
        return rs;
    }
    const WRAP_PREFIX: u32 = 16; // "SELECT * FROM (\n"
    let mut res = run(conn, &sql, opts.limit, &mut rs).await;
    let mut first_err: Option<DbError> = None;
    if res.is_err() && wrapped {
        first_err = res.as_ref().err().map(db_error);
        // Some valid statements cannot be used as a subquery; run them as written.
        rs.rows.clear();
        rs.columns.clear();
        res = run(conn, &stmt.text, opts.limit, &mut rs).await;
    }
    if let Err(e) = res {
        let mut err = db_error(&e);
        // Inside an explicit Postgres transaction the failed wrapped attempt aborts
        // the transaction, so the retry only says so; report the original error.
        if err.code.as_deref() == Some("25P02") {
            if let Some(mut f) = first_err {
                f.position = f
                    .position
                    .and_then(|p| p.checked_sub(WRAP_PREFIX as usize))
                    .filter(|p| *p > 0);
                err = f;
            }
        }
        rs.error = Some(err);
    } else if rs.is_query && rs.columns.is_empty() {
        // No rows came back, so ask the server for the column list.
        if let Ok(cols) = describe(conn, &sql).await {
            rs.columns = cols;
        }
    }
    if let Conn::Pg(c) = conn {
        for col in rs.columns.iter_mut() {
            if let Some(oid) = col
                .type_name
                .strip_prefix("oid:")
                .and_then(|o| o.parse::<i64>().ok())
            {
                let name: Option<String> =
                    sqlx::query_scalar("SELECT pg_catalog.format_type($1::int8::oid, NULL)")
                        .bind(oid)
                        .fetch_one(&mut **c)
                        .await
                        .ok();
                col.type_name = name.unwrap_or_else(|| "?".into()).to_uppercase();
                col.kind = kind_of(&col.type_name);
            }
        }
    }
    rs.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    rs
}

async fn describe(conn: &mut Conn, sql: &str) -> Result<Vec<ColumnInfo>, sqlx::Error> {
    fn cols<C: Column>(c: &[C]) -> Vec<ColumnInfo> {
        c.iter()
            .map(|c| {
                let t = c.type_info().name().to_string();
                ColumnInfo {
                    name: c.name().to_string(),
                    kind: kind_of(&t),
                    type_name: t,
                }
            })
            .collect()
    }
    Ok(match conn {
        Conn::Pg(c) => cols(c.describe(sql).await?.columns()),
        Conn::My(c) => cols(c.describe(sql).await?.columns()),
        Conn::Lite(c) => cols(c.describe(sql).await?.columns()),
        Conn::Ch(_) => vec![],
    })
}

async fn run(
    conn: &mut Conn,
    sql: &str,
    limit: usize,
    rs: &mut ResultSet,
) -> Result<(), sqlx::Error> {
    match conn {
        Conn::Pg(c) => {
            // The simple query protocol returns every value as text, exactly as
            // psql shows it, which covers arrays, ranges, enums and custom types.
            let mut stream = sqlx::raw_sql(sql).fetch_many(&mut **c);
            while let Some(item) = stream.try_next().await? {
                match item {
                    Either::Left(done) => {
                        if !rs.is_query {
                            rs.rows_affected =
                                Some(rs.rows_affected.unwrap_or(0) + done.rows_affected());
                        }
                    }
                    Either::Right(row) => {
                        rs.is_query = true;
                        rs.rows_affected = None;
                        if rs.columns.is_empty() {
                            rs.columns = row
                                .columns()
                                .iter()
                                .map(|c| {
                                    let ti = c.type_info();
                                    // Extension types (citext, hstore, PostGIS…) have no built-in name;
                                    // keep the oid so execute() can ask the server.
                                    let t = match (ti.name(), ti.oid()) {
                                        ("?", Some(oid)) => format!("oid:{}", oid.0),
                                        (n, _) => n.to_string(),
                                    };
                                    ColumnInfo {
                                        name: c.name().to_string(),
                                        kind: kind_of(&t),
                                        type_name: t,
                                    }
                                })
                                .collect();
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
        }
        Conn::My(c) => {
            let mut stream = sqlx::raw_sql(sql).fetch_many(&mut **c);
            while let Some(item) = stream.try_next().await? {
                match item {
                    Either::Left(done) => {
                        if !rs.is_query {
                            rs.rows_affected =
                                Some(rs.rows_affected.unwrap_or(0) + done.rows_affected());
                        }
                    }
                    Either::Right(row) => {
                        rs.is_query = true;
                        rs.rows_affected = None;
                        if rs.columns.is_empty() {
                            rs.columns = row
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
                            out.push(mysql_value(col, &bytes));
                        }
                        rs.rows.push(out);
                    }
                }
            }
        }
        Conn::Lite(c) => {
            let mut stream = sqlx::raw_sql(sql).fetch_many(&mut **c);
            while let Some(item) = stream.try_next().await? {
                match item {
                    Either::Left(done) => {
                        if !rs.is_query {
                            rs.rows_affected =
                                Some(rs.rows_affected.unwrap_or(0) + done.rows_affected());
                        }
                    }
                    Either::Right(row) => {
                        rs.is_query = true;
                        rs.rows_affected = None;
                        if rs.columns.is_empty() {
                            rs.columns = row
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
                        if rs.rows.len() >= limit {
                            rs.truncated = true;
                            break;
                        }
                        let mut out = Vec::with_capacity(rs.columns.len());
                        for i in 0..rs.columns.len() {
                            out.push(sqlite_value(&row, i)?);
                        }
                        rs.rows.push(out);
                    }
                }
            }
        }
        Conn::Ch(_) => unreachable!("ClickHouse runs through clickhouse::Session::run"),
    }
    if rs.truncated {
        return Ok(());
    }
    Ok(())
}

fn mysql_value(col: &ColumnInfo, bytes: &[u8]) -> serde_json::Value {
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

fn sqlite_value(row: &sqlx::sqlite::SqliteRow, i: usize) -> Result<serde_json::Value, sqlx::Error> {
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

/// Backend id of a session connection, used to cancel a running statement.
pub async fn backend_id(conn: &mut Conn) -> Option<i64> {
    match conn {
        Conn::Pg(c) => sqlx::query_scalar::<_, i32>("select pg_backend_pid()")
            .fetch_one(&mut **c)
            .await
            .ok()
            .map(i64::from),
        Conn::My(c) => sqlx::query_scalar::<_, u64>("select connection_id()")
            .fetch_one(&mut **c)
            .await
            .ok()
            .map(|v| v as i64),
        Conn::Lite(_) => None,
        Conn::Ch(s) => Some(s.tag()),
    }
}

pub async fn cancel(pool: &Pool, backend: i64) -> Result<()> {
    match pool {
        Pool::Pg(p) => {
            sqlx::query("select pg_cancel_backend($1)")
                .bind(backend as i32)
                .execute(p)
                .await?;
        }
        Pool::My(p) => {
            sqlx::raw_sql(&format!("KILL QUERY {backend}"))
                .execute(p)
                .await?;
        }
        Pool::Lite(_) => {
            return Err(anyhow!(
                "O SQLite não permite cancelar um comando em andamento"
            ))
        }
        Pool::Ch(c) => c.cancel(backend).await?,
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_rules() {
        assert!(pageable("select * from t", Dialect::Postgres));
        assert!(pageable(
            "with a as (select 1) select * from a",
            Dialect::Postgres
        ));
        assert!(!pageable(
            "with d as (delete from t returning *) select * from d",
            Dialect::Postgres
        ));
        assert!(!pageable("select * into x from t", Dialect::Postgres));
        assert!(!pageable("select * from t for update", Dialect::Postgres));
        assert!(!pageable("update t set a=1", Dialect::Postgres));
        assert!(wrap_page("select 1 -- c", 10, 0).contains("-- c\n)"));
    }

    #[test]
    fn write_detection() {
        assert!(is_write("delete from t", Dialect::Postgres));
        assert!(is_write("/* x */ DROP TABLE t", Dialect::Mysql));
        assert!(!is_write("select 1", Dialect::Sqlite));
        assert!(is_write(
            "with x as (select 1) insert into t select * from x",
            Dialect::Postgres
        ));
    }
}

pub fn mysql_value_pub(col: &ColumnInfo, bytes: &[u8]) -> serde_json::Value {
    mysql_value(col, bytes)
}

pub fn sqlite_value_pub(
    row: &sqlx::sqlite::SqliteRow,
    i: usize,
) -> Result<serde_json::Value, sqlx::Error> {
    sqlite_value(row, i)
}

/// Runs one internal statement on a session connection, ignoring rows.
pub async fn run_simple(conn: &mut Conn, sql: &str) -> Result<()> {
    match conn {
        Conn::Pg(c) => {
            sqlx::Executor::execute(&mut **c, sql).await?;
        }
        Conn::My(c) => {
            sqlx::Executor::execute(&mut **c, sql).await?;
        }
        Conn::Lite(c) => {
            sqlx::Executor::execute(&mut **c, sql).await?;
        }
        Conn::Ch(s) => s.run_simple(sql).await?,
    }
    Ok(())
}

impl Conn {
    /// Closes the connection when it is dropped instead of returning it to the pool.
    pub fn close_on_drop(&mut self) {
        match self {
            Conn::Pg(c) => c.close_on_drop(),
            Conn::My(c) => c.close_on_drop(),
            Conn::Lite(c) => c.close_on_drop(),
            // Each export gets a session of its own.
            Conn::Ch(_) => {}
        }
    }
}
