//! What the application needs from the outside, as traits. The drivers in
//! `infrastructure::db` implement them; the code here and in the use cases
//! never names a driver.

use anyhow::Result;
use async_trait::async_trait;
use serde_json::Value;

use crate::domain::flavor::Target;
use crate::domain::model::{
    ColumnInfo, DbError, ObjectInfo, ResultSet, SchemaInfo, ServerInfo, TableDetails,
};
use crate::domain::sql::split::{Dialect, Statement};

/// One open connection to a server (usually a pool).
#[async_trait]
pub trait Database: Send + Sync {
    fn dialect(&self) -> Dialect;
    /// Id of the JDBC driver, which says which database is behind a dialect
    /// that many share; empty for the native ones.
    fn product(&self) -> &str {
        ""
    }
    /// Where `CREATE` and `ALTER` statements will run.
    fn target(&self) -> Target<'_> {
        Target {
            d: self.dialect(),
            product: self.product(),
        }
    }
    /// A connection of its own, kept until it is dropped.
    async fn acquire(&self) -> Result<Session>;
    async fn server_info(&self) -> Result<ServerInfo>;
    async fn schemas(&self) -> Result<Vec<SchemaInfo>>;
    async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>>;
    async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails>;
    /// Table → column names for one schema, for the editor's autocomplete.
    async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>>;
}

/// A connection taken from a [`Database`].
pub type Session = Box<dyn DatabaseSession>;

/// One connection, where `USE`, `SET` and transactions carry over.
#[async_trait]
pub trait DatabaseSession: Send {
    fn dialect(&self) -> Dialect;
    /// Id used to cancel what this session is running, if the server can.
    async fn backend_id(&mut self) -> Option<i64>;
    /// Makes unqualified names resolve in `schema`. Returns whether it worked.
    async fn use_schema(&mut self, schema: &str) -> bool;
    /// Closes the connection when it is dropped instead of reusing it.
    fn close_on_drop(&mut self);
    /// Runs one statement and collects at most `opts.limit` rows.
    async fn execute(&mut self, stmt: &Statement, opts: &ExecOptions) -> ResultSet;
    /// Streams the whole result of `sql` to `sink`, without a row limit.
    async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64>;
    /// Runs a statement that returns no rows; gives the rows it changed.
    async fn run_statement(&mut self, sql: &str) -> Result<Option<u64>, DbError>;
    /// Runs one internal statement, ignoring rows.
    async fn run_simple(&mut self, sql: &str) -> Result<()>;
    /// Runs a statement and gives up to `limit` of its rows.
    async fn fetch(&mut self, sql: &str, limit: usize) -> Result<Vec<Vec<Value>>, DbError>;
    /// The server's own words for an error, without the driver's wrapping.
    fn plain_error(&self, e: &anyhow::Error) -> String {
        e.to_string()
    }
}

/// How [`DatabaseSession::execute`] runs a statement.
pub struct ExecOptions {
    pub limit: usize,
    pub offset: usize,
    pub read_only: bool,
    /// The session is inside a transaction the user opened.
    pub in_transaction: bool,
}

/// Receives the rows of an export (see `infrastructure::export` for the formats).
pub trait RowSink: Send {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()>;
    fn row(&mut self, cells: &[Value]) -> Result<()>;
}
