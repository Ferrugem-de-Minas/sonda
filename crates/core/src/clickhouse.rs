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

use crate::model::*;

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
        return err(format!(
            "O certificado do servidor não foi aceito ({cause}). Se ele for próprio da empresa, escolha \"HTTPS sem verificar o certificado\" no SSL."
        ));
    }
    if e.is_connect() {
        return err(format!("Não consegui conectar ao ClickHouse: {cause}. Confira servidor, porta (8123 para HTTP, 8443 para HTTPS) e SSL."));
    }
    if e.is_timeout() {
        return err("Tempo esgotado ao falar com o ClickHouse.");
    }
    err(format!("Falha de rede: {cause}"))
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
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(10))
            .pool_idle_timeout(Duration::from_secs(8))
            .danger_accept_invalid_certs(ssl == "require")
            .user_agent("Sonda")
            .build()
            .map_err(|e| anyhow!("{e}"))?;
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
                return Err(err(format!("O ClickHouse respondeu {status}")));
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
    pub fn tag(&self) -> i64 {
        self.tag
    }

    pub fn set_database(&mut self, db: &str) {
        self.pending_db = Some(db.to_string());
    }

    async fn send(&self, sql: &str) -> Result<reqwest::Response, DbError> {
        let n = self.counter.fetch_add(1, Ordering::Relaxed);
        let params = [
            ("session_id", self.id.clone()),
            ("session_timeout", "3600".to_string()),
            ("query_id", format!("sonda-{}-{n}", self.tag)),
        ];
        self.client.send(sql, &params, None).await
    }

    async fn start(&mut self, sql: &str) -> Result<reqwest::Response, DbError> {
        // The `database` URL parameter lasts one request, so switch with USE,
        // which the session keeps.
        if let Some(db) = self.pending_db.take() {
            let use_db = format!(
                "USE {}",
                crate::meta::quote_ident(&db, crate::split::Dialect::Clickhouse)
            );
            if let Err(e) = self.send(&use_db).await {
                if sql.trim().is_empty() {
                    return Err(e);
                }
            }
        }
        self.send(sql).await
    }

    /// Runs a statement in the session, ignoring its result.
    pub async fn run_simple(&mut self, sql: &str) -> Result<()> {
        let resp = self.start(sql).await.map_err(ChError)?;
        let _ = resp.bytes().await;
        Ok(())
    }

    /// Runs one statement and collects at most `limit` rows into `rs`.
    pub async fn run(
        &mut self,
        sql: &str,
        limit: usize,
        rs: &mut ResultSet,
    ) -> Result<(), DbError> {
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

    /// Streams every row to a CSV writer.
    pub async fn export_csv<W: std::io::Write>(
        &mut self,
        sql: &str,
        out: &mut csv::Writer<W>,
    ) -> Result<u64> {
        let resp = self.start(sql).await.map_err(ChError)?;
        let mut lines = Lines::new(resp);
        let mut n = 0u64;
        let mut i = 0u64;
        while let Some(line) = lines.next().await.map_err(ChError)? {
            if let Some(e) = trailing_error(&line) {
                return Err(ChError(e).into());
            }
            i += 1;
            if i == 2 {
                continue; // types
            }
            let rec: Vec<String> = split_tabs(&line)
                .into_iter()
                .map(|f| unescape(f).unwrap_or_default())
                .collect();
            out.write_record(&rec)?;
            if i > 2 {
                n += 1;
            }
        }
        Ok(n)
    }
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
