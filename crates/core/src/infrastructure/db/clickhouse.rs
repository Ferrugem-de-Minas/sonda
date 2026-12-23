//! ClickHouse over its HTTP interface.
//!
//! Results come back as `TabSeparatedWithNamesAndTypes`, which carries every
//! value in the same text form `clickhouse-client` prints (arrays, maps,
//! tuples, 128/256-bit integers and decimals keep their exact text). Editor
//! tabs use an HTTP session (`session_id`) so `USE` and `SET` stick between
//! runs, and every statement gets a query id that `KILL QUERY` can target.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{anyhow, Result};

use super::{group_columns, tls, Driver, DriverSession};
use crate::application::ports::RowSink;
use crate::domain::model::*;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

pub struct Client {
    http: reqwest::Client,
    url: String,
    user: String,
    password: String,
    /// Database picked in the connection form; the default for new sessions.
    database: String,
    read_only: bool,
}

/// One editor tab: an HTTP session plus the tag used in its query ids.
pub struct Session {
    client: Arc<Client>,
    id: String,
    tag: i64,
    counter: AtomicU64,
    /// Database to switch to (with USE) before the next statement: the
    /// connection's database at first, then a change picked in the toolbar.
    pending_db: Option<String>,
}

/// An error as ClickHouse reports it.
#[derive(Debug)]
pub struct ChError(pub DbError);

impl std::fmt::Display for ChError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.message)
    }
}

impl std::error::Error for ChError {}

/// Reads `Code: 60. DB::Exception: Unknown table … (UNKNOWN_TABLE) (version …)`.
pub fn parse_error(text: &str) -> DbError {
    let mut msg = text.trim().to_string();
    if let Some(i) = msg.find("Stack trace:") {
        msg.truncate(i);
        msg = msg.trim_end().to_string();
    }
    let mut number = None;
    if let Some(rest) = msg.strip_prefix("Code: ") {
        if let Some(dot) = rest.find(". ") {
            if rest[..dot].chars().all(|c| c.is_ascii_digit()) {
                number = Some(rest[..dot].to_string());
                msg = rest[dot + 2..].to_string();
            }
        }
    }
    if let Some(r) = msg.strip_prefix("DB::Exception: ") {
        msg = r.to_string();
    }
    if let Some(i) = msg.rfind(" (version ") {
        if msg.ends_with(')') {
            msg.truncate(i);
        }
    }
    let mut name = None;
    if msg.ends_with(')') {
        if let Some(i) = msg.rfind(" (") {
            let inner = &msg[i + 2..msg.len() - 1];
            if !inner.is_empty()
                && inner
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            {
                name = Some(inner.to_string());
                msg.truncate(i);
            }
        }
    }
    if msg.ends_with('.') && !msg.ends_with("..") {
        msg.pop();
    }
    let position = msg.find("failed at position ").and_then(|i| {
        msg[i + 19..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .and_then(|n| n.parse().ok())
    });
    let code = match (name, number) {
        (Some(n), Some(c)) => Some(format!("{c} {n}")),
        (n, c) => n.or(c),
    };
    DbError {
        message: msg,
        code,
        position,
        ..Default::default()
    }
}

fn err(message: impl Into<String>) -> DbError {
    DbError {
        message: message.into(),
        ..Default::default()
    }
}

fn network_error(e: reqwest::Error) -> DbError {
    // The innermost cause says what went wrong; the outer ones repeat the URL.
    let mut cause = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(s) = src {
        cause = s.to_string();
        src = s.source();
    }
    if cause.contains("certificate") {
        return err(crate::trf!(
            "O certificado do servidor não foi aceito ({cause}). Se ele for próprio da empresa, escolha \"HTTPS sem verificar o certificado\" no SSL.", "The server certificate was not accepted ({cause}). If it is your company's own certificate, choose \"HTTPS without verifying the certificate\" under SSL."
        ));
    }
    if e.is_connect() {
        return err(crate::trf!("Não consegui conectar ao ClickHouse: {cause}. Confira servidor, porta (8123 para HTTP, 8443 para HTTPS) e SSL.", "Couldn't connect to ClickHouse: {cause}. Check the server, port (8123 for HTTP, 8443 for HTTPS) and SSL."));
    }
    if e.is_timeout() {
        return err(crate::i18n::tr(
            "Tempo esgotado ao falar com o ClickHouse.",
            "Timed out talking to ClickHouse.",
        ));
    }
    err(crate::trf!(
        "Falha de rede: {cause}",
        "Network failure: {cause}"
    ))
}

/// Undoes TabSeparated escaping. `\N` alone is NULL.
pub fn unescape(field: &[u8]) -> Option<String> {
    if field == b"\\N" {
        return None;
    }
    if !field.contains(&b'\\') {
        return Some(String::from_utf8_lossy(field).into_owned());
    }
    let mut out = Vec::with_capacity(field.len());
    let mut i = 0;
    while i < field.len() {
        let b = field[i];
        if b == b'\\' && i + 1 < field.len() {
            let n = field[i + 1];
            out.push(match n {
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                b'b' => 8,
                b'f' => 12,
                b'0' => 0,
                b'a' => 7,
                b'v' => 11,
                other => other,
            });
            i += 2;
        } else {
            out.push(b);
            i += 1;
        }
    }
    Some(String::from_utf8_lossy(&out).into_owned())
}

/// The type a value is shown as: `Nullable(T)` and `LowCardinality(T)` are T.
pub fn base_type(t: &str) -> &str {
    let mut t = t.trim();
    loop {
        let inner = ["Nullable(", "LowCardinality("]
            .iter()
            .find_map(|p| t.strip_prefix(p).and_then(|r| r.strip_suffix(')')));
        match inner {
            Some(i) => t = i.trim(),
            None => return t,
        }
    }
}

/// Reads a response body line by line.
struct Lines {
    resp: reqwest::Response,
    buf: Vec<u8>,
    done: bool,
}

impl Lines {
    fn new(resp: reqwest::Response) -> Self {
        Self {
            resp,
            buf: Vec::new(),
            done: false,
        }
    }

    async fn next(&mut self) -> Result<Option<Vec<u8>>, DbError> {
        loop {
            if let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
                let line: Vec<u8> = self.buf.drain(..=i).collect();
                return Ok(Some(line[..line.len() - 1].to_vec()));
            }
            if self.done {
                if self.buf.is_empty() {
                    return Ok(None);
                }
                return Ok(Some(std::mem::take(&mut self.buf)));
            }
            match self.resp.chunk().await.map_err(network_error)? {
                Some(c) => self.buf.extend_from_slice(&c),
                None => self.done = true,
            }
        }
    }

    /// The rest of the body as text, up to `max` bytes.
    async fn rest(&mut self, max: usize) -> Result<(String, bool), DbError> {
        while !self.done && self.buf.len() <= max {
            match self.resp.chunk().await.map_err(network_error)? {
                Some(c) => self.buf.extend_from_slice(&c),
                None => self.done = true,
            }
        }
        let cut = self.buf.len() > max;
        self.buf.truncate(max);
        Ok((String::from_utf8_lossy(&self.buf).into_owned(), cut))
    }
}

/// A ClickHouse error printed into the body after rows were already sent.
fn trailing_error(line: &[u8]) -> Option<DbError> {
    let s = std::str::from_utf8(line).ok()?;
    let rest = s.strip_prefix("Code: ")?;
    let digits = rest.split('.').next()?;
    if digits.is_empty()
        || !digits.chars().all(|c| c.is_ascii_digit())
        || !s.contains("DB::Exception")
    {
        return None;
    }
    Some(parse_error(s))
}

fn split_tabs(line: &[u8]) -> Vec<&[u8]> {
    line.split(|b| *b == b'\t').collect()
}

const FORMAT: &str = "TabSeparatedWithNamesAndTypes";

impl Client {
    pub async fn connect(cfg: &ConnectionConfig) -> Result<Arc<Client>> {
        // One process-wide TLS provider (ring, as sqlx uses); ignored when one
        // is already installed.
        #[allow(deprecated)]
        let _ = rustls::crypto::ring::default_provider().install_default();
        let host = if cfg.host.trim().is_empty() {
            "localhost"
        } else {
            cfg.host.trim()
        };
        let ssl = cfg.ssl_mode.as_deref().unwrap_or("disable");
        let url = if host.starts_with("http://") || host.starts_with("https://") {
            let mut u = host.trim_end_matches('/').to_string();
            let after_scheme = &u[u.find("//").map(|i| i + 2).unwrap_or(0)..];
            if !after_scheme.contains(':') {
                if let Some(p) = cfg.port {
                    u = format!("{u}:{p}");
                }
            }
            format!("{u}/")
        } else {
            let https = matches!(ssl, "require" | "verify-ca" | "verify-full");
            let port = cfg.port.unwrap_or(if https { 8443 } else { 8123 });
            let host = if host.contains(':') && !host.starts_with('[') {
                format!("[{host}]")
            } else {
                host.to_string()
            };
            format!("{}://{host}:{port}/", if https { "https" } else { "http" })
        };
        let mut http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(8))
            .danger_accept_invalid_certs(ssl == "require")
            .user_agent("Sonda");
        if let Some(files) = &cfg.ssl {
            let pem = tls::read(files)?;
            if let Some(ca) = pem.ca {
                let list = reqwest::Certificate::from_pem_bundle(&ca)?;
                // Another host name is only accepted from one's own authority;
                // from the public ones, it would accept anybody's certificate.
                http = http
                    .tls_certs_only(list)
                    .tls_danger_accept_invalid_hostnames(ssl == "verify-ca");
            }
            if let Some((cert, key)) = pem.identity {
                let both = [cert, b"\n".to_vec(), key].concat();
                http = http.identity(reqwest::Identity::from_pem(&both)?);
            }
        }
        let http = http.build().map_err(|e| anyhow!("{e}"))?;
        Ok(Arc::new(Client {
            http,
            url,
            user: if cfg.user.is_empty() {
                "default".into()
            } else {
                cfg.user.clone()
            },
            password: cfg.password.clone().unwrap_or_default(),
            database: cfg.database.clone(),
            read_only: cfg.read_only,
        }))
    }

    async fn send(
        &self,
        sql: &str,
        params: &[(&str, String)],
        database: Option<&str>,
    ) -> Result<reqwest::Response, DbError> {
        let mut q: Vec<(&str, String)> = vec![
            ("default_format", FORMAT.into()),
            ("output_format_tsv_crlf_end_of_line", "0".into()),
            ("cancel_http_readonly_queries_on_client_close", "1".into()),
        ];
        if let Some(db) = database.filter(|d| !d.is_empty()) {
            q.push(("database", db.to_string()));
        }
        if self.read_only {
            q.push(("readonly", "2".into()));
        }
        q.extend(params.iter().cloned());
        let resp = self
            .http
            .post(&self.url)
            .query(&q)
            .header("X-ClickHouse-User", &self.user)
            .header("X-ClickHouse-Key", &self.password)
            .body(sql.to_string())
            .send()
            .await
            .map_err(network_error)?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            if text.trim().is_empty() {
                return Err(err(crate::trf!(
                    "O ClickHouse respondeu {status}",
                    "ClickHouse responded {status}"
                )));
            }
            return Err(parse_error(&text));
        }
        Ok(resp)
    }

    /// Runs a query outside any session and returns all rows as text.
    /// `params` become ClickHouse query parameters: `{name:String}` in `sql`.
    pub async fn select(
        &self,
        sql: &str,
        params: &[(&str, &str)],
    ) -> Result<Vec<Vec<Option<String>>>> {
        let p: Vec<(String, String)> = params
            .iter()
            .map(|(k, v)| (format!("param_{k}"), v.to_string()))
            .collect();
        let p: Vec<(&str, String)> = p.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
        let resp = self
            .send(sql, &p, Some(&self.database))
            .await
            .map_err(ChError)?;
        let mut lines = Lines::new(resp);
        let mut out = vec![];
        let mut n = 0;
        while let Some(line) = lines.next().await.map_err(ChError)? {
            n += 1;
            if n <= 2 {
                continue;
            }
            if let Some(e) = trailing_error(&line) {
                return Err(ChError(e).into());
            }
            out.push(split_tabs(&line).into_iter().map(unescape).collect());
        }
        Ok(out)
    }

    /// Runs one statement and ignores its result.
    pub async fn execute(&self, sql: &str) -> Result<()> {
        let resp = self
            .send(sql, &[], Some(&self.database))
            .await
            .map_err(ChError)?;
        let _ = resp.bytes().await;
        Ok(())
    }

    pub fn session(self: &Arc<Self>) -> Session {
        let tag = (uuid::Uuid::new_v4().as_u128() & 0x7fff_ffff) as i64;
        Session {
            client: self.clone(),
            id: format!("sonda-{}", uuid::Uuid::new_v4()),
            tag,
            counter: AtomicU64::new(0),
            pending_db: Some(self.database.clone()).filter(|d| !d.is_empty()),
        }
    }

    /// Stops every query a session started.
    pub async fn cancel(&self, tag: i64) -> Result<()> {
        self.execute(&format!(
            "KILL QUERY WHERE query_id LIKE 'sonda-{tag}-%' ASYNC"
        ))
        .await
    }
}

impl Session {
    async fn send(&self, sql: &str) -> Result<reqwest::Response, DbError> {
        // A query whose rows we stopped reading (only the first page was
        // needed) keeps the session busy until the server notices; wait for
        // it instead of failing the next statement.
        let mut wait = std::time::Duration::from_millis(25);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let n = self.counter.fetch_add(1, Ordering::Relaxed);
            let params = [
                ("session_id", self.id.clone()),
                ("session_timeout", "3600".to_string()),
                ("query_id", format!("sonda-{}-{n}", self.tag)),
            ];
            match self.client.send(sql, &params, None).await {
                Err(e)
                    if e.code
                        .as_deref()
                        .is_some_and(|c| c.ends_with("SESSION_IS_LOCKED"))
                        && std::time::Instant::now() < deadline =>
                {
                    tokio::time::sleep(wait).await;
                    wait = (wait * 2).min(std::time::Duration::from_millis(400));
                }
                other => return other,
            }
        }
    }

    async fn start(&mut self, sql: &str) -> Result<reqwest::Response, DbError> {
        // The `database` URL parameter lasts one request, so switch with USE,
        // which the session keeps.
        if let Some(db) = self.pending_db.take() {
            let use_db = format!("USE {}", quote_ident(&db, Dialect::Clickhouse));
            if let Err(e) = self.send(&use_db).await {
                if sql.trim().is_empty() {
                    return Err(e);
                }
            }
        }
        self.send(sql).await
    }

    /// Runs a statement in the session, ignoring its result.
    async fn command(&mut self, sql: &str) -> Result<()> {
        let resp = self.start(sql).await.map_err(ChError)?;
        let _ = resp.bytes().await;
        Ok(())
    }

    /// Runs one statement and collects at most `limit` rows into `rs`.
    async fn query(&mut self, sql: &str, limit: usize, rs: &mut ResultSet) -> Result<(), DbError> {
        let resp = self.start(sql).await?;
        let format = resp
            .headers()
            .get("X-ClickHouse-Format")
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let written: Option<u64> = resp
            .headers()
            .get("X-ClickHouse-Summary")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok())
            .and_then(|v| v["written_rows"].as_str().and_then(|n| n.parse().ok()));
        let mut lines = Lines::new(resp);

        // A statement with its own FORMAT clause: show the text as it came.
        if format.as_deref().is_some_and(|f| f != FORMAT) {
            let (text, cut) = lines.rest(8 << 20).await?;
            if text.is_empty() {
                rs.rows_affected = Some(written.unwrap_or(0));
                return Ok(());
            }
            rs.is_query = true;
            rs.truncated = cut;
            rs.columns = vec![ColumnInfo {
                name: format.unwrap_or_default(),
                type_name: "String".into(),
                kind: ValueKind::Text,
            }];
            rs.rows = vec![vec![serde_json::Value::String(text)]];
            return Ok(());
        }

        let Some(names) = lines.next().await? else {
            // Statements that return nothing (INSERT, CREATE, SET …).
            rs.rows_affected = Some(written.unwrap_or(0));
            return Ok(());
        };
        if let Some(e) = trailing_error(&names) {
            return Err(e);
        }
        let types = lines.next().await?.unwrap_or_default();
        let names: Vec<String> = split_tabs(&names)
            .into_iter()
            .map(|f| unescape(f).unwrap_or_default())
            .collect();
        let types: Vec<String> = split_tabs(&types)
            .into_iter()
            .map(|f| unescape(f).unwrap_or_default())
            .collect();
        rs.is_query = true;
        rs.rows_affected = None;
        rs.columns = names
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                let t = types.get(i).cloned().unwrap_or_default();
                ColumnInfo {
                    name,
                    kind: kind_of(base_type(&t)),
                    type_name: t,
                }
            })
            .collect();
        let bases: Vec<String> = rs
            .columns
            .iter()
            .map(|c| base_type(&c.type_name).to_string())
            .collect();
        while let Some(line) = lines.next().await? {
            if let Some(e) = trailing_error(&line) {
                return Err(e);
            }
            if rs.rows.len() >= limit {
                rs.truncated = true;
                break;
            }
            let fields = split_tabs(&line);
            let mut row = Vec::with_capacity(rs.columns.len());
            for (i, col) in rs.columns.iter().enumerate() {
                row.push(match fields.get(i).and_then(|f| unescape(f)) {
                    None => serde_json::Value::Null,
                    Some(s) => text_to_json(&col.kind, &bases[i], &s),
                });
            }
            rs.rows.push(row);
        }
        Ok(())
    }

    /// Streams every row to `sink`, with the same values as the grid.
    async fn write_rows(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64> {
        let resp = self.start(sql).await.map_err(ChError)?;
        let mut lines = Lines::new(resp);
        let Some(names) = lines.next().await.map_err(ChError)? else {
            return Ok(0);
        };
        if let Some(e) = trailing_error(&names) {
            return Err(ChError(e).into());
        }
        let types = lines.next().await.map_err(ChError)?.unwrap_or_default();
        let field = |f: &[u8]| unescape(f).unwrap_or_default();
        let types: Vec<String> = split_tabs(&types).into_iter().map(field).collect();
        let cols: Vec<ColumnInfo> = split_tabs(&names)
            .into_iter()
            .map(field)
            .enumerate()
            .map(|(i, name)| {
                let t = types.get(i).cloned().unwrap_or_default();
                ColumnInfo {
                    name,
                    kind: kind_of(base_type(&t)),
                    type_name: t,
                }
            })
            .collect();
        sink.header(&cols)?;
        let bases: Vec<String> = cols
            .iter()
            .map(|c| base_type(&c.type_name).to_string())
            .collect();
        let mut n = 0u64;
        while let Some(line) = lines.next().await.map_err(ChError)? {
            if let Some(e) = trailing_error(&line) {
                return Err(ChError(e).into());
            }
            let fields = split_tabs(&line);
            let row: Vec<serde_json::Value> = cols
                .iter()
                .enumerate()
                .map(|(i, col)| match fields.get(i).and_then(|f| unescape(f)) {
                    None => serde_json::Value::Null,
                    Some(s) => text_to_json(&col.kind, &bases[i], &s),
                })
                .collect();
            sink.row(&row)?;
            n += 1;
        }
        Ok(n)
    }
}

// ---------------------------------------------------------------- driver

#[derive(Clone)]
pub struct Pool(Arc<Client>);

impl Driver for Pool {
    type Session = Session;

    async fn connect(cfg: &ConnectionConfig) -> Result<Self> {
        Ok(Pool(Client::connect(cfg).await?))
    }

    async fn close(&self) {}

    async fn session(&self) -> Result<Session> {
        Ok(self.0.session())
    }

    async fn server_info(&self) -> Result<ServerInfo> {
        let rows = self
            .0
            .select("SELECT version(), currentDatabase(), currentUser()", &[])
            .await?;
        let r = rows.into_iter().next().unwrap_or_default();
        Ok(ServerInfo {
            dialect: Dialect::Clickhouse,
            version: format!("ClickHouse {}", col(&r, 0)),
            database: col(&r, 1),
            user: col(&r, 2),
        })
    }

    async fn cancel(&self, backend: i64) -> Result<()> {
        self.0.cancel(backend).await
    }

    async fn schemas(&self) -> Result<Vec<SchemaInfo>> {
        let rows = self
            .0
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

    async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>> {
        ch_objects(&self.0, schema).await
    }

    async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails> {
        ch_details(&self.0, schema, name).await
    }

    async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>> {
        let rows = self
            .0
            .select(
                "SELECT table, name FROM system.columns WHERE database = {db:String} ORDER BY table, position LIMIT 50000",
                &[("db", schema)],
            )
            .await?;
        Ok(group_columns(rows.iter().map(|r| (col(r, 0), col(r, 1)))))
    }
}

impl DriverSession for Session {
    async fn backend_id(&mut self) -> Option<i64> {
        Some(self.tag)
    }

    async fn use_schema(&mut self, schema: &str) -> bool {
        // Applied with USE before the next statement, in the same session.
        self.pending_db = Some(schema.to_string());
        true
    }

    async fn run(&mut self, sql: &str, limit: usize, rs: &mut ResultSet) -> Result<(), DbError> {
        let res = self.query(sql, limit, rs).await;
        if res.is_err() {
            rs.rows.clear();
        }
        res
    }

    fn retry_unwrapped(&self, err: &DbError) -> bool {
        // FORMAT clauses and a few other forms can't sit in a subquery; the
        // retry also reports a syntax error at its place in the statement.
        // Other errors (a cancel above all) must not run the statement again.
        err.code
            .as_deref()
            .is_some_and(|c| c.ends_with("SYNTAX_ERROR"))
    }

    async fn run_simple(&mut self, sql: &str) -> Result<()> {
        self.command(sql).await
    }

    async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64> {
        self.write_rows(sql, sink).await
    }

    // Each export gets a session of its own, so nothing to close.
}

// ---------------------------------------------------------------- catalog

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

async fn ch_objects(c: &Client, schema: &str) -> Result<Vec<ObjectInfo>> {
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

async fn ch_details(c: &Client, schema: &str, name: &str) -> Result<TableDetails> {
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
            .ok_or_else(|| anyhow!("{}", crate::trf!("Objeto {schema}.{name} não encontrado", "Object {schema}.{name} not found")))?;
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
        quote_ident(schema, crate::domain::sql::split::Dialect::Clickhouse),
        quote_ident(name, crate::domain::sql::split::Dialect::Clickhouse)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors() {
        let e = parse_error("Code: 60. DB::Exception: Unknown table expression identifier 'x' in scope SELECT * FROM x. (UNKNOWN_TABLE) (version 24.8.14.39 (official build))\n");
        assert_eq!(
            e.message,
            "Unknown table expression identifier 'x' in scope SELECT * FROM x"
        );
        assert_eq!(e.code.as_deref(), Some("60 UNKNOWN_TABLE"));
        let e = parse_error("Code: 62. DB::Exception: Syntax error: failed at position 15 ('x'): x. Expected one of: FROM, end of query. (SYNTAX_ERROR) (version 24.8.14.39 (official build))");
        assert_eq!(e.position, Some(15));
        assert_eq!(e.code.as_deref(), Some("62 SYNTAX_ERROR"));
    }

    #[test]
    fn tsv_values() {
        assert_eq!(unescape(b"\\N"), None);
        assert_eq!(unescape(b"a\\nb\\tc\\\\d\\'"), Some("a\nb\tc\\d'".into()));
        assert_eq!(base_type("LowCardinality(Nullable(String))"), "String");
        assert_eq!(base_type("Nullable(Decimal(18, 2))"), "Decimal(18, 2)");
    }
}
