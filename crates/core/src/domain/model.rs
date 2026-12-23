use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::domain::sql::split::Dialect;

/// A saved connection profile.
#[derive(Debug, Clone, Serialize, Deserialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct ConnectionConfig {
    pub id: String,
    pub name: String,
    /// Older files may hold `null` here, which meant PostgreSQL;
    /// [`ConnectionConfig::parse_saved`] reads those.
    pub driver: Dialect,
    pub host: String,
    pub port: Option<u16>,
    pub database: String,
    pub user: String,
    /// Only kept on disk when `save_password` is true.
    pub password: Option<String>,
    pub save_password: bool,
    /// The user logs in without a password: an empty one is sent, and none
    /// saved or typed earlier is used.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub no_password: bool,
    /// disable | prefer | require | verify-ca | verify-full
    pub ssl_mode: Option<String>,
    /// Certificates of its own for SSL.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub ssl: Option<SslFiles>,
    /// Go out through a SOCKS or HTTP proxy.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub proxy: Option<ProxyConfig>,
    /// SQLite file path.
    pub file: Option<String>,
    /// Accent colour shown next to the connection (e.g. red for production).
    pub color: Option<String>,
    /// Refuse statements that change data or schema.
    pub read_only: bool,
    /// Reach the database through an SSH server.
    pub ssh: Option<SshConfig>,
    /// Set when the database is reached through a JDBC driver.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub jdbc: Option<JdbcConfig>,
    /// The project it belongs to; empty is none.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[ts(as = "Option<String>", optional)]
    pub project: String,
    /// Folder of the connection list; `/` separates the levels.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[ts(as = "Option<String>", optional)]
    pub folder: String,
    #[serde(skip_serializing_if = "Environment::is_none")]
    #[ts(as = "Option<Environment>", optional)]
    pub environment: Environment,
    /// Statements that run at the start of every connection.
    #[serde(skip_serializing_if = "String::is_empty")]
    #[ts(as = "Option<String>", optional)]
    pub init_sql: String,
    /// Speak to the server every minute, for networks that cut quiet connections.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(as = "Option<bool>", optional)]
    pub keep_alive: bool,
    /// New editors wait for a commit; the preference of the app when absent.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub manual_commit: Option<bool>,
}

/// Certificate files in PEM, for servers that ask for one or that use an
/// authority the computer doesn't know. Empty means none.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct SslFiles {
    /// The authority that signed the server's certificate.
    pub ca: String,
    /// The client's own certificate, and its private key.
    pub cert: String,
    pub key: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum ProxyKind {
    #[default]
    Socks5,
    /// The CONNECT method.
    Http,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct ProxyConfig {
    pub kind: ProxyKind,
    pub host: String,
    pub port: Option<u16>,
    /// Empty when the proxy asks for no account.
    pub user: String,
    /// Kept on disk only when the connection saves passwords.
    pub password: Option<String>,
}

/// Logging in with Kerberos through a JDBC driver.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct KerberosConfig {
    /// `ana@COMPANY.COM`; empty uses the ticket of who is logged in.
    pub principal: String,
    /// File with the key, instead of a ticket.
    pub keytab: String,
    /// `krb5.conf`; empty uses the one of the system.
    pub conf: String,
}

impl KerberosConfig {
    /// `ana` of `ana@COMPANY.COM` or `ana/admin@COMPANY.COM`.
    pub fn user(&self) -> Option<&str> {
        let name = self.principal.trim().split(['@', '/']).next()?;
        (!name.is_empty()).then_some(name)
    }
}

/// What the database is used for. In production, statements that change data
/// or structure wait for a confirmation.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum Environment {
    #[default]
    None,
    Development,
    Test,
    Production,
}

impl Environment {
    pub fn is_none(&self) -> bool {
        *self == Environment::None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct JdbcConfig {
    /// Id of the driver: one of the catalogue, one the user added, or `trevo`.
    pub driver: String,
    /// The whole address, when the driver's own format is not enough.
    #[ts(optional = nullable)]
    pub url: Option<String>,
    pub properties: std::collections::BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub kerberos: Option<KerberosConfig>,
    /// The connections that Trevo puts together.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[ts(as = "Option<Vec<JoinedConnection>>", optional)]
    pub sources: Vec<JoinedConnection>,
}

/// A saved connection seen as one of the databases of a joined one.
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct JoinedConnection {
    /// Name used in the SQL: `alias.table`.
    pub alias: String,
    pub connection_id: String,
    /// INSERT, UPDATE and DELETE may run on it.
    pub writable: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct SshConfig {
    pub host: String,
    pub port: Option<u16>,
    /// Empty means the database user.
    pub user: String,
    /// Kept on disk only when the connection saves passwords.
    pub password: Option<String>,
    /// Private key file; when set, the key is used instead of the password.
    pub key_file: Option<String>,
    pub passphrase: Option<String>,
    /// SHA256 fingerprint of the server key, saved the first time it worked.
    pub host_key: Option<String>,
    /// Log in with the keys of the SSH agent.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub agent: bool,
    /// Another SSH server to go through first, with the same password or key.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional = nullable)]
    pub jump: Option<SshJump>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct SshJump {
    pub host: String,
    pub port: Option<u16>,
    /// Empty means the same user as the other server.
    pub user: String,
    pub host_key: Option<String>,
}

impl ConnectionConfig {
    pub fn dialect(&self) -> Dialect {
        self.driver
    }

    /// The proxy, when one is filled in and the database is on the network.
    pub fn active_proxy(&self) -> Option<&ProxyConfig> {
        self.proxy
            .as_ref()
            .filter(|p| !p.host.trim().is_empty() && self.driver != Dialect::Sqlite)
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub dialect: Dialect,
    pub version: String,
    pub database: String,
    pub user: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum ValueKind {
    Number,
    Bool,
    Text,
    Json,
    Date,
    Binary,
    Array,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ColumnInfo {
    pub name: String,
    pub type_name: String,
    pub kind: ValueKind,
}

#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct DbError {
    pub message: String,
    pub code: Option<String>,
    /// 1-based character position inside the statement (PostgreSQL).
    pub position: Option<usize>,
    pub detail: Option<String>,
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ResultSet {
    pub statement: String,
    /// UTF-16 offsets of the statement in the editor text.
    pub start: usize,
    pub end: usize,
    pub columns: Vec<ColumnInfo>,
    #[ts(type = "Array<Array<string | number | boolean | null>>")]
    pub rows: Vec<Vec<serde_json::Value>>,
    /// Set for statements that do not return rows.
    pub rows_affected: Option<u64>,
    /// More rows are available than were fetched.
    pub truncated: bool,
    pub offset: usize,
    pub duration_ms: f64,
    pub error: Option<DbError>,
    /// The statement returned rows (even if zero).
    pub is_query: bool,
    /// What the server printed meanwhile: PRINT, RAISE NOTICE, warnings.
    pub messages: Vec<String>,
    /// The other results of a statement that gives several, such as a call to
    /// a procedure; the service puts them after this one.
    #[serde(skip)]
    #[ts(skip)]
    pub others: Vec<ResultSet>,
}

impl ResultSet {
    /// Where a statement's answer goes.
    pub fn empty(sql: &str) -> Self {
        ResultSet {
            statement: sql.to_string(),
            start: 0,
            end: sql.encode_utf16().count(),
            columns: vec![],
            rows: vec![],
            rows_affected: None,
            truncated: false,
            offset: 0,
            duration_ms: 0.0,
            error: None,
            is_query: false,
            messages: vec![],
            others: vec![],
        }
    }

    /// A statement that failed before it reached the server.
    pub fn failed(stmt: &crate::domain::sql::split::Statement, message: String) -> Self {
        ResultSet {
            statement: stmt.text.clone(),
            start: stmt.start,
            end: stmt.end,
            columns: vec![],
            rows: vec![],
            rows_affected: None,
            truncated: false,
            offset: 0,
            duration_ms: 0.0,
            error: Some(DbError {
                message,
                ..Default::default()
            }),
            is_query: false,
            messages: vec![],
            others: vec![],
        }
    }
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SchemaInfo {
    pub name: String,
    pub system: bool,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ObjectInfo {
    pub name: String,
    /// table | partitioned | view | matview | foreign | sequence | function | procedure | trigger
    pub kind: String,
    pub comment: Option<String>,
    pub row_estimate: Option<i64>,
    /// Extra text shown next to the name (e.g. function arguments).
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ColumnMeta {
    pub name: String,
    pub position: i64,
    pub data_type: String,
    pub nullable: bool,
    pub default: Option<String>,
    pub comment: Option<String>,
    pub primary_key: bool,
    /// identity / generated / auto_increment
    pub extra: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct IndexMeta {
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
    pub primary: bool,
    pub method: Option<String>,
    pub definition: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ConstraintMeta {
    pub name: String,
    /// primary | unique | foreign | check | exclude
    pub kind: String,
    pub columns: Vec<String>,
    pub ref_schema: Option<String>,
    pub ref_table: Option<String>,
    pub ref_columns: Vec<String>,
    pub on_update: Option<String>,
    pub on_delete: Option<String>,
    pub definition: Option<String>,
}

#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct TableDetails {
    pub schema: String,
    pub name: String,
    pub kind: String,
    pub comment: Option<String>,
    pub columns: Vec<ColumnMeta>,
    pub indexes: Vec<IndexMeta>,
    pub constraints: Vec<ConstraintMeta>,
    pub ddl: Option<String>,
    pub row_estimate: Option<i64>,
    pub size_bytes: Option<i64>,
    /// Storage engine (MySQL, ClickHouse).
    pub engine: Option<String>,
}

/// A saved connection as the connection list shows it: the password is
/// never sent back, only whether one is saved.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SavedConnection {
    #[serde(flatten)]
    pub config: ConnectionConfig,
    pub has_password: bool,
    /// An SSH password or key passphrase is saved.
    pub has_ssh_secret: bool,
    pub has_proxy_secret: bool,
}

/// Classifies a database type name into a display kind.
pub fn kind_of(type_name: &str) -> ValueKind {
    let t = type_name.to_ascii_uppercase();
    let t = t.trim();
    if t.starts_with('_') || t.ends_with("[]") {
        return ValueKind::Array;
    }
    let base = t.split(['(', ' ']).next().unwrap_or("");
    match base {
        "INT2" | "INT4" | "INT8" | "SMALLINT" | "INTEGER" | "INT" | "BIGINT" | "TINYINT"
        | "MEDIUMINT" | "FLOAT4" | "FLOAT8" | "REAL" | "DOUBLE" | "FLOAT" | "NUMERIC"
        | "DECIMAL" | "MONEY" | "OID" | "YEAR" | "SERIAL" | "BIGSERIAL" | "NUMBER" => {
            ValueKind::Number
        }
        // ClickHouse
        "UINT8" | "UINT16" | "UINT32" | "UINT64" | "UINT128" | "UINT256" | "INT16" | "INT32"
        | "INT64" | "INT128" | "INT256" | "FLOAT32" | "FLOAT64" | "BFLOAT16" | "DECIMAL32"
        | "DECIMAL64" | "DECIMAL128" | "DECIMAL256" => ValueKind::Number,
        "BOOL" | "BOOLEAN" => ValueKind::Bool,
        "JSON" | "JSONB" => ValueKind::Json,
        "DATE" | "TIME" | "TIMESTAMP" | "TIMESTAMPTZ" | "TIMETZ" | "DATETIME" | "INTERVAL"
        | "DATE32" | "DATETIME64" | "TIME64" => ValueKind::Date,
        "ARRAY" => ValueKind::Array,
        "BYTEA" | "BLOB" | "BINARY" | "VARBINARY" | "LONGBLOB" | "MEDIUMBLOB" | "TINYBLOB"
        | "BIT" => ValueKind::Binary,
        _ => ValueKind::Text,
    }
}

/// Converts a value in text form into JSON, keeping precision: integers that
/// fit in a JS number become numbers, everything else stays a string.
pub fn text_to_json(kind: &ValueKind, type_name: &str, s: &str) -> serde_json::Value {
    use serde_json::Value;
    match kind {
        ValueKind::Bool => match s {
            "t" | "true" | "1" => Value::Bool(true),
            "f" | "false" | "0" => Value::Bool(false),
            _ => Value::String(s.to_string()),
        },
        ValueKind::Number => {
            let up = type_name.to_ascii_uppercase();
            let exact_decimal =
                up.starts_with("NUMERIC") || up.starts_with("DECIMAL") || up.starts_with("MONEY");
            if !exact_decimal {
                if let Ok(i) = s.parse::<i64>() {
                    if i.unsigned_abs() <= (1u64 << 53) {
                        return Value::from(i);
                    }
                    return Value::String(s.to_string());
                }
                if let Ok(f) = s.parse::<f64>() {
                    if let Some(n) = serde_json::Number::from_f64(f) {
                        // Only when the round trip is exact; otherwise keep the text.
                        if n.to_string() == s {
                            return Value::Number(n);
                        }
                    }
                }
            }
            Value::String(s.to_string())
        }
        _ => Value::String(s.to_string()),
    }
}

impl ConnectionConfig {
    /// Reads the saved connections file, including older files whose
    /// `driver` is `null` (which meant PostgreSQL).
    pub fn parse_saved(raw: &str) -> serde_json::Result<Vec<Self>> {
        let mut list: Vec<serde_json::Value> = serde_json::from_str(raw)?;
        for item in &mut list {
            if let Some(obj) = item.as_object_mut() {
                if obj.get("driver").is_some_and(|d| d.is_null()) {
                    obj.remove("driver");
                }
            }
        }
        list.into_iter().map(serde_json::from_value).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_files_without_a_driver_still_load() {
        let raw = r#"[{"name":"a","driver":null},{"name":"b"},{"driver":"clickhouse"}]"#;
        let list = ConnectionConfig::parse_saved(raw).unwrap();
        let drivers: Vec<_> = list.iter().map(|c| c.driver).collect();
        assert_eq!(
            drivers,
            [Dialect::Postgres, Dialect::Postgres, Dialect::Clickhouse]
        );
    }
}
