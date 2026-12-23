//! Database drivers.
//!
//! Each database lives in a file of its own and implements the same two
//! traits: [`Driver`] for what works on a whole connection (pool) and
//! [`DriverSession`] for what runs on one editor session. The [`Pool`] and
//! [`Connection`] enums below only route a call to the right driver, and they
//! implement the application's ports ([`Database`], [`DatabaseSession`]).
//!
//! Adding a database means one new file here, one variant in each enum, one
//! arm in each of the two routing macros and in [`connect`], and the new
//! [`Dialect`] in `domain/sql/split.rs`.

use std::sync::Arc;
use std::time::Instant;

use anyhow::Result;
use async_trait::async_trait;

use crate::application::ports::{Database, DatabaseSession, ExecOptions, RowSink};
use crate::domain::model::*;
use crate::domain::sql::split::{self, Dialect};
use crate::domain::sql::statement::{interrupted, is_write, may_return_rows, pageable, wrap_page};

pub mod clickhouse;
pub mod jdbc;
mod mysql;
pub mod notices;
mod pg_catalog;
pub mod postgres;
pub mod sqlite;
mod sqlx_util;
mod tls;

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
    /// The driver itself gives one page of the rows, so the statement runs as
    /// it was written. It then reads [`ResultSet::offset`].
    fn pages_by_itself(&self) -> bool {
        false
    }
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
    /// Sends every row of `sql` to `sink`, columns first. Returns the row count.
    /// Values are the ones the grid shows.
    async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64>;
    /// Closes the connection when it is dropped instead of reusing it.
    fn close_on_drop(&mut self) {}
}

// ---------------------------------------------------------------- routing

#[derive(Clone)]
pub struct Pool {
    kind: Kind,
    /// Statements that run when a connection is taken.
    init: Arc<Vec<String>>,
}

#[derive(Clone)]
enum Kind {
    Postgres(postgres::Pool),
    Mysql(mysql::Pool),
    Sqlite(sqlite::Pool),
    Clickhouse(clickhouse::Pool),
    Jdbc(jdbc::Pool),
}

pub enum Connection {
    Postgres(postgres::Session),
    Mysql(mysql::Session),
    Sqlite(sqlite::Session),
    Clickhouse(clickhouse::Session),
    Jdbc(jdbc::Session, Dialect),
}

macro_rules! each_pool {
    ($v:expr, $p:ident => $e:expr) => {
        match &$v.kind {
            Kind::Postgres($p) => $e,
            Kind::Mysql($p) => $e,
            Kind::Sqlite($p) => $e,
            Kind::Clickhouse($p) => $e,
            Kind::Jdbc($p) => $e,
        }
    };
}

macro_rules! each_session {
    ($v:expr, $s:ident => $e:expr) => {
        match $v {
            Connection::Postgres($s) => $e,
            Connection::Mysql($s) => $e,
            Connection::Sqlite($s) => $e,
            Connection::Clickhouse($s) => $e,
            Connection::Jdbc($s, _) => $e,
        }
    };
}

/// Opens a connection to one of the native databases.
pub async fn connect(cfg: &ConnectionConfig) -> Result<Pool> {
    let kind = match cfg.dialect() {
        Dialect::Postgres => Kind::Postgres(postgres::Pool::connect(cfg).await?),
        Dialect::Mysql => Kind::Mysql(mysql::Pool::connect(cfg).await?),
        Dialect::Sqlite => Kind::Sqlite(sqlite::Pool::connect(cfg).await?),
        Dialect::Clickhouse => Kind::Clickhouse(clickhouse::Pool::connect(cfg).await?),
        Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive => {
            anyhow::bail!(
                "{}",
                crate::trf!(
                    "Esta conexão não diz qual driver JDBC usar. Edite a conexão e escolha um.",
                    "This connection doesn't say which JDBC driver to use. Edit the connection and choose one."
                )
            )
        }
    };
    Ok(Pool::new(kind, cfg))
}

/// Opens a connection through a JDBC driver.
pub async fn connect_jdbc(cfg: &ConnectionConfig, launch: jdbc::Launch) -> Result<Pool> {
    let kind = Kind::Jdbc(jdbc::Pool::connect(launch).await?);
    Ok(Pool::new(kind, cfg))
}

impl Pool {
    fn new(kind: Kind, cfg: &ConnectionConfig) -> Self {
        let init = split::split(&cfg.init_sql, cfg.dialect());
        Pool {
            kind,
            init: Arc::new(init.into_iter().map(|s| s.text).collect()),
        }
    }

    pub fn dialect(&self) -> Dialect {
        match &self.kind {
            Kind::Postgres(_) => Dialect::Postgres,
            Kind::Mysql(_) => Dialect::Mysql,
            Kind::Sqlite(_) => Dialect::Sqlite,
            Kind::Clickhouse(_) => Dialect::Clickhouse,
            Kind::Jdbc(p) => p.dialect(),
        }
    }

    pub async fn acquire(&self) -> Result<Connection> {
        let mut c = match &self.kind {
            Kind::Postgres(p) => Connection::Postgres(p.session().await?),
            Kind::Mysql(p) => Connection::Mysql(p.session().await?),
            Kind::Sqlite(p) => Connection::Sqlite(p.session().await?),
            Kind::Clickhouse(p) => Connection::Clickhouse(p.session().await?),
            Kind::Jdbc(p) => Connection::Jdbc(p.session().await?, p.dialect()),
        };
        for sql in self.init.iter() {
            if let Err(e) = c.run_simple(sql).await {
                c.close_on_drop();
                return Err(e.context(crate::trf!(
                    "Um comando de início desta conexão falhou: {sql}",
                    "A startup statement of this connection failed: {sql}"
                )));
            }
        }
        Ok(c)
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

impl Connection {
    pub fn dialect(&self) -> Dialect {
        match self {
            Connection::Postgres(_) => Dialect::Postgres,
            Connection::Mysql(_) => Dialect::Mysql,
            Connection::Sqlite(_) => Dialect::Sqlite,
            Connection::Clickhouse(_) => Dialect::Clickhouse,
            Connection::Jdbc(_, d) => *d,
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
        if !matches!(self, Connection::Postgres(_)) {
            return each_session!(self, s => execute_on(s, dialect, stmt, opts).await);
        }
        let (mut rs, notices) =
            each_session!(self, s => notices::hearing(execute_on(s, dialect, stmt, opts)).await);
        rs.messages = notices;
        rs
    }

    /// Streams the whole result of `sql` to `sink`, without a row limit.
    pub async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64> {
        each_session!(self, s => s.export(sql, sink).await)
    }

    /// Runs a statement that returns no rows; gives the rows it changed.
    pub async fn run_statement(&mut self, sql: &str) -> Result<Option<u64>, DbError> {
        let mut rs = ResultSet::empty(sql);
        each_session!(self, s => s.run(sql, 0, &mut rs).await)?;
        Ok(rs.rows_affected)
    }

    pub async fn run_simple(&mut self, sql: &str) -> Result<()> {
        each_session!(self, s => s.run_simple(sql).await)
    }

    /// Runs a statement and gives up to `limit` of its rows.
    pub async fn fetch(
        &mut self,
        sql: &str,
        limit: usize,
    ) -> Result<Vec<Vec<serde_json::Value>>, DbError> {
        let mut rs = ResultSet {
            is_query: true,
            ..ResultSet::empty(sql)
        };
        each_session!(self, s => s.run(sql, limit, &mut rs).await)?;
        Ok(rs.rows)
    }
}

// ---------------------------------------------------------------- execution

async fn execute_on<S: DriverSession>(
    s: &mut S,
    dialect: Dialect,
    stmt: &split::Statement,
    opts: &ExecOptions,
) -> ResultSet {
    let started = Instant::now();
    let mut rs = ResultSet {
        start: stmt.start,
        end: stmt.end,
        offset: opts.offset,
        ..ResultSet::empty(&stmt.text)
    };
    if opts.read_only && is_write(&stmt.text, dialect) {
        rs.error = Some(DbError {
            message: crate::i18n::tr("Conexão somente leitura: este comando altera dados ou estrutura e não foi executado.", "Read-only connection: this command changes data or structure and was not run.").into(),
            ..Default::default()
        });
        return rs;
    }

    let mut sql = if !s.pages_by_itself() && pageable(&stmt.text, dialect) {
        wrap_page(&stmt.text, opts.limit, opts.offset)
    } else {
        stmt.text.clone()
    };
    // In PostgreSQL a failed statement spoils the whole transaction, so the
    // paged attempt gets a savepoint to fall back to before the plain run.
    let guard = sql != stmt.text && opts.in_transaction && dialect == Dialect::Postgres;
    if guard && s.run_simple("SAVEPOINT sonda_page").await.is_err() {
        sql = stmt.text.clone();
    }
    let guard = guard && sql != stmt.text;
    let mut res = s.run(&sql, opts.limit, &mut rs).await;
    if guard {
        let undo = if res.is_err() {
            "ROLLBACK TO SAVEPOINT sonda_page"
        } else {
            "RELEASE SAVEPOINT sonda_page"
        };
        let _ = s.run_simple(undo).await;
    }
    if let Err(first) = &res {
        if sql != stmt.text && !interrupted(first) && s.retry_unwrapped(first) {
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
        Ok(()) => {
            // A query that found nothing still has columns; ask for them so
            // the grid shows its header rather than "command done".
            let probe =
                !rs.is_query && rs.columns.is_empty() && may_return_rows(&stmt.text, dialect);
            if probe {
                rs.is_query = true;
            }
            s.complete_columns(&sql, &mut rs).await;
            if probe {
                if rs.columns.is_empty() {
                    rs.is_query = false;
                } else {
                    rs.rows_affected = None;
                }
            }
        }
    }
    rs.duration_ms = started.elapsed().as_secs_f64() * 1000.0;
    rs
}

/// Whether a statement may give rows back, so an empty answer still has columns to show.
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

// ---------------------------------------------------------------- ports

#[async_trait]
impl Database for Pool {
    fn dialect(&self) -> Dialect {
        Pool::dialect(self)
    }
    fn product(&self) -> &str {
        match &self.kind {
            Kind::Jdbc(p) => p.product(),
            _ => "",
        }
    }
    async fn acquire(&self) -> Result<crate::application::ports::Session> {
        Ok(Box::new(Pool::acquire(self).await?))
    }
    async fn server_info(&self) -> Result<ServerInfo> {
        Pool::server_info(self).await
    }
    async fn schemas(&self) -> Result<Vec<SchemaInfo>> {
        Pool::schemas(self).await
    }
    async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>> {
        Pool::objects(self, schema).await
    }
    async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails> {
        Pool::table_details(self, schema, name).await
    }
    async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>> {
        Pool::completion(self, schema).await
    }
}

#[async_trait]
impl DatabaseSession for Connection {
    fn dialect(&self) -> Dialect {
        Connection::dialect(self)
    }
    async fn backend_id(&mut self) -> Option<i64> {
        Connection::backend_id(self).await
    }
    async fn use_schema(&mut self, schema: &str) -> bool {
        Connection::use_schema(self, schema).await
    }
    fn close_on_drop(&mut self) {
        Connection::close_on_drop(self)
    }
    async fn execute(&mut self, stmt: &split::Statement, opts: &ExecOptions) -> ResultSet {
        Connection::execute(self, stmt, opts).await
    }
    async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64> {
        Connection::export(self, sql, sink).await
    }
    async fn run_statement(&mut self, sql: &str) -> Result<Option<u64>, DbError> {
        Connection::run_statement(self, sql).await
    }
    async fn run_simple(&mut self, sql: &str) -> Result<()> {
        Connection::run_simple(self, sql).await
    }
    async fn fetch(
        &mut self,
        sql: &str,
        limit: usize,
    ) -> Result<Vec<Vec<serde_json::Value>>, DbError> {
        Connection::fetch(self, sql, limit).await
    }
    fn plain_error(&self, e: &anyhow::Error) -> String {
        server_message(e)
    }
}

/// The server's own words for an error, without sqlx's wrapping.
pub fn server_message(e: &anyhow::Error) -> String {
    for cause in e.chain() {
        if let Some(sqlx::Error::Database(d)) = cause.downcast_ref::<sqlx::Error>() {
            return d.message().to_string();
        }
        if let Some(jdbc::JdbcError(d)) = cause.downcast_ref() {
            return d.message.clone();
        }
    }
    e.to_string()
}
