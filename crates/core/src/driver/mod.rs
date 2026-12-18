//! Database drivers.
//!
//! Each database lives in a file of its own and implements the same two
//! traits: [`Driver`] for what works on a whole connection (pool) and
//! [`DriverSession`] for what runs on one editor session. The rest of the
//! app talks to the [`Pool`] and [`Session`] enums below, which only route a
//! call to the right driver.
//!
//! Adding a database means one new file here, one variant in each enum, one
//! arm in each of the two routing macros and in [`connect`], and the new
//! [`Dialect`] in `split.rs`.

use std::io::Write;
use std::time::Instant;

use anyhow::Result;

use crate::model::*;
use crate::split::{self, Dialect};

pub mod clickhouse;
pub mod mysql;
pub mod postgres;
pub mod sqlite;
mod sqlx_util;

// ---------------------------------------------------------------- interface

/// One open connection to a server (usually a pool).
#[allow(async_fn_in_trait)]
pub trait Driver: Clone + Sized {
    type Session: DriverSession;

    async fn connect(cfg: &ConnectionConfig) -> Result<Self>;
    async fn close(&self);
    /// A connection kept for one editor tab, so `USE`, `SET` and open
    /// transactions carry over between runs.
    async fn session(&self) -> Result<Self::Session>;
    async fn server_info(&self) -> Result<ServerInfo>;
    /// Stops the statement running on the session whose id
    /// [`DriverSession::backend_id`] returned.
    async fn cancel(&self, backend: i64) -> Result<()>;

    async fn schemas(&self) -> Result<Vec<SchemaInfo>>;
    async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>>;
    async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails>;
    /// Table → column names for one schema, for the editor's autocomplete.
    async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>>;

    fn quote_ident(name: &str) -> String;
}

/// One editor session on a [`Driver`].
#[allow(async_fn_in_trait)]
pub trait DriverSession {
    /// Id used to cancel what this session is running, if the server can.
    async fn backend_id(&mut self) -> Option<i64>;
    /// Makes unqualified names resolve in `schema`. Returns whether it worked.
    async fn use_schema(&mut self, schema: &str) -> bool;

    /// Runs `sql` and collects at most `limit` rows into `rs`.
    async fn run(&mut self, sql: &str, limit: usize, rs: &mut ResultSet) -> Result<(), DbError>;
    /// Whether a statement whose paged form failed with `err` should run again
    /// as written (some valid statements can't sit in a subquery).
    fn retry_unwrapped(&self, _err: &DbError) -> bool {
        true
    }
    /// Which error to show when both the paged and the plain run failed.
    fn retry_error(&self, _first: DbError, retry: DbError) -> DbError {
        retry
    }
    /// Fills in what the run itself couldn't tell about the columns.
    async fn complete_columns(&mut self, _sql: &str, _rs: &mut ResultSet) {}

    /// Runs one internal statement, ignoring rows.
    async fn run_simple(&mut self, sql: &str) -> Result<()>;
    /// Writes every row of `sql` to `out`, header first. Returns the row count.
    async fn export_csv<W: Write + Send>(
        &mut self,
        sql: &str,
        out: &mut csv::Writer<W>,
    ) -> Result<u64>;
    /// Closes the connection when it is dropped instead of reusing it.
    fn close_on_drop(&mut self) {}
}

// ---------------------------------------------------------------- routing

#[derive(Clone)]
pub enum Pool {
    Postgres(postgres::Pool),
    Mysql(mysql::Pool),
    Sqlite(sqlite::Pool),
    Clickhouse(clickhouse::Pool),
}

pub enum Session {
    Postgres(postgres::Session),
    Mysql(mysql::Session),
    Sqlite(sqlite::Session),
    Clickhouse(clickhouse::Session),
}

macro_rules! each_pool {
    ($v:expr, $p:ident => $e:expr) => {
        match $v {
            Pool::Postgres($p) => $e,
            Pool::Mysql($p) => $e,
            Pool::Sqlite($p) => $e,
            Pool::Clickhouse($p) => $e,
        }
    };
}

macro_rules! each_session {
    ($v:expr, $s:ident => $e:expr) => {
        match $v {
            Session::Postgres($s) => $e,
            Session::Mysql($s) => $e,
            Session::Sqlite($s) => $e,
            Session::Clickhouse($s) => $e,
        }
    };
}

pub async fn connect(cfg: &ConnectionConfig) -> Result<Pool> {
    Ok(match cfg.dialect() {
        Dialect::Postgres => Pool::Postgres(postgres::Pool::connect(cfg).await?),
        Dialect::Mysql => Pool::Mysql(mysql::Pool::connect(cfg).await?),
        Dialect::Sqlite => Pool::Sqlite(sqlite::Pool::connect(cfg).await?),
        Dialect::Clickhouse => Pool::Clickhouse(clickhouse::Pool::connect(cfg).await?),
    })
}

pub fn quote_ident(name: &str, dialect: Dialect) -> String {
    match dialect {
        Dialect::Postgres => postgres::Pool::quote_ident(name),
        Dialect::Mysql => mysql::Pool::quote_ident(name),
        Dialect::Sqlite => sqlite::Pool::quote_ident(name),
        Dialect::Clickhouse => clickhouse::Pool::quote_ident(name),
    }
}

impl Pool {
    pub fn dialect(&self) -> Dialect {
        match self {
            Pool::Postgres(_) => Dialect::Postgres,
            Pool::Mysql(_) => Dialect::Mysql,
            Pool::Sqlite(_) => Dialect::Sqlite,
            Pool::Clickhouse(_) => Dialect::Clickhouse,
        }
    }

    pub async fn acquire(&self) -> Result<Session> {
        Ok(match self {
            Pool::Postgres(p) => Session::Postgres(p.session().await?),
            Pool::Mysql(p) => Session::Mysql(p.session().await?),
            Pool::Sqlite(p) => Session::Sqlite(p.session().await?),
            Pool::Clickhouse(p) => Session::Clickhouse(p.session().await?),
        })
    }

    pub async fn close(&self) {
        each_pool!(self, p => p.close().await)
    }

    pub async fn server_info(&self) -> Result<ServerInfo> {
        each_pool!(self, p => p.server_info().await)
    }

    pub async fn cancel(&self, backend: i64) -> Result<()> {
        each_pool!(self, p => p.cancel(backend).await)
    }

    pub async fn schemas(&self) -> Result<Vec<SchemaInfo>> {
        each_pool!(self, p => p.schemas().await)
    }

    pub async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>> {
        each_pool!(self, p => p.objects(schema).await)
    }

    pub async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails> {
        each_pool!(self, p => p.table_details(schema, name).await)
    }

    pub async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>> {
        each_pool!(self, p => p.completion(schema).await)
    }
}

impl Session {
    pub fn dialect(&self) -> Dialect {
        match self {
            Session::Postgres(_) => Dialect::Postgres,
            Session::Mysql(_) => Dialect::Mysql,
            Session::Sqlite(_) => Dialect::Sqlite,
            Session::Clickhouse(_) => Dialect::Clickhouse,
        }
    }

    pub async fn backend_id(&mut self) -> Option<i64> {
        each_session!(self, s => s.backend_id().await)
    }

    pub async fn use_schema(&mut self, schema: &str) -> bool {
        each_session!(self, s => s.use_schema(schema).await)
    }

    pub fn close_on_drop(&mut self) {
        each_session!(self, s => s.close_on_drop())
    }

    /// Runs one statement and collects at most `opts.limit` rows.
    pub async fn execute(&mut self, stmt: &split::Statement, opts: &ExecOptions) -> ResultSet {
        let dialect = self.dialect();
        each_session!(self, s => execute_on(s, dialect, stmt, opts).await)
    }

    /// Streams the whole result of `sql` to CSV, without a row limit.
    pub async fn export_csv<W: Write + Send>(&mut self, sql: &str, w: W) -> Result<u64> {
        let mut out = csv::WriterBuilder::new().from_writer(w);
        let n = each_session!(self, s => s.export_csv(sql, &mut out).await)?;
        out.flush()?;
        Ok(n)
    }
}

// ---------------------------------------------------------------- execution

pub struct ExecOptions {
    pub limit: usize,
    pub offset: usize,
    pub read_only: bool,
}

async fn execute_on<S: DriverSession>(
    s: &mut S,
    dialect: Dialect,
    stmt: &split::Statement,
    opts: &ExecOptions,
) -> ResultSet {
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

    let mut sql = if pageable(&stmt.text, dialect) {
        wrap_page(&stmt.text, opts.limit, opts.offset)
    } else {
        stmt.text.clone()
    };
    let mut res = s.run(&sql, opts.limit, &mut rs).await;
    if let Err(first) = &res {
        if sql != stmt.text && s.retry_unwrapped(first) {
            let first = first.clone();
            rs.rows.clear();
            rs.columns.clear();
            rs.is_query = false;
            sql = stmt.text.clone();
            res = s
                .run(&sql, opts.limit, &mut rs)
                .await
                .map_err(|e| s.retry_error(first, e));
        }
    }
    match res {
        Err(e) => rs.error = Some(e),
        Ok(()) => s.complete_columns(&sql, &mut rs).await,
    }
    rs.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    rs
}

/// Whether a statement can be wrapped to fetch only one page of rows.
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

/// Characters `wrap_page` puts before the statement.
const WRAP_PREFIX: usize = 16;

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

/// Groups (table, column) pairs that come sorted by table.
fn group_columns(pairs: impl IntoIterator<Item = (String, String)>) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = vec![];
    for (t, c) in pairs {
        match out.last_mut() {
            Some((lt, cols)) if *lt == t => cols.push(c),
            _ => out.push((t, vec![c])),
        }
    }
    out
}

/// A grid value as CSV text.
fn csv_cell(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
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
        assert!(wrap_page("x", 1, 0)[WRAP_PREFIX..].starts_with('x'));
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

    #[test]
    fn identifiers_are_quoted_only_when_needed() {
        use Dialect::*;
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
        assert_eq!(quote_ident("a`b\\c", Clickhouse), "`a\\`b\\\\c`");
    }
}
