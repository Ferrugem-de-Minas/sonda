//! The application service: saved connections, open pools, editor sessions
//! and a single JSON entry point (`call`) shared by the desktop app and the
//! web server.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Mutex;
use ts_rs::TS;

use crate::driver::{self, ExecOptions, Pool, Session};
use crate::model::*;
use crate::split::{self, Dialect};

struct Open {
    pool: Pool,
    config: ConnectionConfig,
}

pub struct Service {
    store: PathBuf,
    open: Mutex<HashMap<String, Arc<Open>>>,
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
    backends: std::sync::Mutex<HashMap<String, i64>>,
    /// Schema each session was last switched to, so the switch runs only on change.
    session_schema: std::sync::Mutex<HashMap<String, String>>,
    /// Passwords typed for this run only (not saved).
    typed_passwords: std::sync::Mutex<HashMap<String, String>>,
}

// ------------------------------------------------------------ RPC types

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct NoArgs {}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct IdArg {
    pub id: String,
    /// Typed for this run only, when the connection keeps no password.
    pub password: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SchemaArg {
    pub id: String,
    pub schema: String,
    pub name: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SplitArg {
    pub sql: String,
    pub dialect: Dialect,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct QueryArg {
    pub id: String,
    pub session: String,
    pub sql: String,
    /// all | current | exact
    pub mode: String,
    #[serde(default)]
    #[ts(as = "Option<usize>", optional)]
    pub cursor: usize,
    /// UTF-16 offset of `sql` inside the editor (used for selections).
    #[serde(default)]
    #[ts(as = "Option<usize>", optional)]
    pub base: usize,
    pub limit: Option<usize>,
    #[serde(default)]
    #[ts(as = "Option<usize>", optional)]
    pub offset: usize,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub continue_on_error: bool,
    /// Schema picked in the editor's toolbar; unqualified names resolve there.
    #[serde(default)]
    pub schema: Option<String>,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SessionArg {
    pub id: String,
    pub session: String,
}

#[derive(Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub results: Vec<ResultSet>,
}

/// The server's own message, without sqlx's wrapper repeating it.
fn plain_error(e: anyhow::Error) -> anyhow::Error {
    if let Some(sqlx::Error::Database(d)) = e.downcast_ref::<sqlx::Error>() {
        return anyhow!("{}", d.message());
    }
    e
}

fn parse<T: for<'de> Deserialize<'de>>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|e| anyhow!("parâmetros inválidos: {e}"))
}

impl Service {
    pub fn new(store: Option<PathBuf>) -> Self {
        let store = store.unwrap_or_else(|| {
            dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("sonda")
                .join("connections.json")
        });
        Self {
            store,
            open: Mutex::default(),
            sessions: Mutex::default(),
            backends: Default::default(),
            session_schema: Default::default(),
            typed_passwords: Default::default(),
        }
    }

    // ------------------------------------------------------------ storage

    pub fn load(&self) -> Vec<ConnectionConfig> {
        std::fs::read_to_string(&self.store)
            .ok()
            .and_then(|s| ConnectionConfig::parse_saved(&s).ok())
            .unwrap_or_default()
    }

    fn save_all(&self, list: &[ConnectionConfig]) -> Result<()> {
        if let Some(dir) = self.store.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = self.store.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_string_pretty(list)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        std::fs::rename(&tmp, &self.store)?;
        Ok(())
    }

    fn find(&self, id: &str) -> Result<ConnectionConfig> {
        self.load()
            .into_iter()
            .find(|c| c.id == id)
            .ok_or_else(|| anyhow!("Conexão não encontrada"))
    }

    fn public(c: &ConnectionConfig) -> SavedConnection {
        let has_password = c.password.as_deref().is_some_and(|p| !p.is_empty());
        SavedConnection {
            config: ConnectionConfig {
                password: None,
                ..c.clone()
            },
            has_password,
        }
    }

    // ------------------------------------------------------------ pools

    async fn pool(&self, id: &str) -> Result<Arc<Open>> {
        if let Some(o) = self.open.lock().await.get(id) {
            return Ok(o.clone());
        }
        Err(anyhow!("A conexão não está aberta"))
    }

    async fn open(&self, id: &str, password: Option<String>) -> Result<ServerInfo> {
        let mut cfg = self.find(id)?;
        if let Some(p) = password.filter(|p| !p.is_empty()) {
            self.typed_passwords
                .lock()
                .unwrap()
                .insert(id.to_string(), p.clone());
            cfg.password = Some(p);
        } else if cfg.password.as_deref().unwrap_or("").is_empty() {
            cfg.password = self.typed_passwords.lock().unwrap().get(id).cloned();
        }
        self.close(id).await;
        let pool = driver::connect(&cfg).await?;
        let info = pool.server_info().await?;
        self.open
            .lock()
            .await
            .insert(id.to_string(), Arc::new(Open { pool, config: cfg }));
        Ok(info)
    }

    async fn close(&self, id: &str) {
        let prefix = format!("{id}\u{1}");
        self.sessions
            .lock()
            .await
            .retain(|k, _| !k.starts_with(&prefix));
        self.backends
            .lock()
            .unwrap()
            .retain(|k, _| !k.starts_with(&prefix));
        self.session_schema
            .lock()
            .unwrap()
            .retain(|k, _| !k.starts_with(&prefix));
        if let Some(o) = self.open.lock().await.remove(id) {
            // Closing waits for borrowed connections to come back; a query that
            // is still running must not hold up the caller.
            tokio::spawn(async move { o.pool.close().await });
        }
    }

    async fn session(&self, id: &str, session: &str) -> Result<Arc<Mutex<Session>>> {
        let key = format!("{id}\u{1}{session}");
        if let Some(s) = self.sessions.lock().await.get(&key) {
            return Ok(s.clone());
        }
        let open = self.pool(id).await?;
        let mut conn = open.pool.acquire().await?;
        if let Some(b) = conn.backend_id().await {
            self.backends.lock().unwrap().insert(key.clone(), b);
        }
        let s = Arc::new(Mutex::new(conn));
        self.sessions.lock().await.insert(key, s.clone());
        Ok(s)
    }

    // ------------------------------------------------------------ query

    pub async fn query(&self, a: QueryArg) -> Result<Vec<ResultSet>> {
        let open = self.pool(&a.id).await?;
        let dialect = open.pool.dialect();
        let stmts: Vec<split::Statement> = match a.mode.as_str() {
            "exact" => vec![split::Statement {
                text: a.sql.clone(),
                start: 0,
                end: a.sql.encode_utf16().count(),
            }],
            "current" => {
                let all = split::split(&a.sql, dialect);
                split::statement_at(&all, a.cursor)
                    .cloned()
                    .into_iter()
                    .collect()
            }
            _ => split::split(&a.sql, dialect),
        };
        if stmts.is_empty() {
            return Ok(vec![]);
        }
        let session = self.session(&a.id, &a.session).await?;
        let mut conn = session.lock().await;
        let key = format!("{}\u{1}{}", a.id, a.session);
        if let Some(schema) = a.schema.as_deref().filter(|s| !s.is_empty()) {
            let current = self.session_schema.lock().unwrap().get(&key).cloned();
            // A failure (for example inside an aborted transaction) is left
            // for the statement itself to report.
            if current.as_deref() != Some(schema) && conn.use_schema(schema).await {
                self.session_schema
                    .lock()
                    .unwrap()
                    .insert(key.clone(), schema.to_string());
            }
        }
        let opts = ExecOptions {
            limit: a.limit.unwrap_or(1000).clamp(1, 1_000_000),
            offset: a.offset,
            read_only: open.config.read_only,
        };
        let mut out = vec![];
        for s in stmts {
            let mut s = s;
            s.start += a.base;
            s.end += a.base;
            let rs = conn.execute(&s, &opts).await;
            let failed = rs.error.is_some();
            let broken = rs
                .error
                .as_ref()
                .map(|e| e.code.is_none() && looks_broken(&e.message))
                .unwrap_or(false);
            out.push(rs);
            if broken {
                // Drop the dead connection; the next run opens a fresh one.
                drop(conn);
                self.sessions.lock().await.remove(&key);
                self.session_schema.lock().unwrap().remove(&key);
                break;
            }
            if failed && !a.continue_on_error {
                break;
            }
        }
        Ok(out)
    }

    pub async fn export_csv<W: std::io::Write + Send>(
        &self,
        id: &str,
        sql: &str,
        schema: Option<&str>,
        w: W,
    ) -> Result<u64> {
        let open = self.pool(id).await?;
        let dialect = open.pool.dialect();
        if open.config.read_only && driver::is_write(sql, dialect) {
            return Err(anyhow!("Conexão somente leitura"));
        }
        let mut conn = open.pool.acquire().await?;
        if let Some(schema) = schema.filter(|s| !s.is_empty()) {
            // The connection goes back closed, so the switch can't leak into
            // other work that borrows it from the pool.
            conn.close_on_drop();
            conn.use_schema(schema).await;
        }
        conn.export_csv(sql, w).await.map_err(plain_error)
    }

    // ------------------------------------------------------------ dispatch

    /// Takes care of saving a connection's password as asked.
    fn save_connection(&self, mut cfg: ConnectionConfig) -> Result<SavedConnection> {
        let mut list = self.load();
        if cfg.id.is_empty() {
            cfg.id = uuid::Uuid::new_v4().to_string();
        }
        let previous = list.iter().find(|c| c.id == cfg.id).cloned();
        // An empty password field keeps the saved one.
        if cfg.password.as_deref().unwrap_or("").is_empty() {
            cfg.password = previous.and_then(|p| p.password);
        }
        if !cfg.save_password {
            if let Some(p) = cfg.password.take().filter(|p| !p.is_empty()) {
                self.typed_passwords
                    .lock()
                    .unwrap()
                    .insert(cfg.id.clone(), p);
            }
        }
        if let Some(i) = list.iter().position(|c| c.id == cfg.id) {
            list[i] = cfg.clone();
        } else {
            list.push(cfg.clone());
        }
        self.save_all(&list)?;
        Ok(Self::public(&cfg))
    }

    async fn test_connection(&self, mut cfg: ConnectionConfig) -> Result<ServerInfo> {
        if cfg.password.as_deref().unwrap_or("").is_empty() && !cfg.id.is_empty() {
            cfg.password = self
                .find(&cfg.id)
                .ok()
                .and_then(|c| c.password)
                .or_else(|| self.typed_passwords.lock().unwrap().get(&cfg.id).cloned());
        }
        let pool = driver::connect(&cfg).await?;
        let info = pool.server_info().await;
        pool.close().await;
        info
    }

    fn forget_session(&self, a: &SessionArg) {
        let key = format!("{}\u{1}{}", a.id, a.session);
        self.backends.lock().unwrap().remove(&key);
        self.session_schema.lock().unwrap().remove(&key);
    }
}

/// Declares every RPC method once. The same list makes `Service::call`, which
/// parses the parameters into `$P` and returns a `$R`, and `rpc_typescript`,
/// which writes those two types per method for the frontend (rpc.ts). So the
/// frontend can only call methods that exist, with the parameters they take.
macro_rules! rpc_methods {
    ($( $name:literal => |$svc:ident, $arg:ident : $P:ty| -> $R:ty $body:block )*) => {
        impl Service {
            /// The single entry point of the desktop app and the web server.
            pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
                match method {
                    $( $name => {
                        let $svc = self;
                        let $arg: $P = parse(params)?;
                        let out: $R = $body;
                        Ok(serde_json::to_value(out)?)
                    } )*
                    other => Err(anyhow!("método desconhecido: {other}")),
                }
            }
        }

        /// `export interface RpcMethods { method: { params; result } }` with
        /// the types `call` really uses.
        pub fn rpc_typescript() -> String {
            let cfg = ts_rs::Config::from_env();
            let methods: Vec<(&str, String, String)> = vec![
                $( ($name, <$P as TS>::name(&cfg), <$R as TS>::name(&cfg)), )*
            ];
            render_rpc(&methods)
        }
    };
}

rpc_methods! {
    "listConnections" => |s, _a: NoArgs| -> Vec<SavedConnection> {
        s.load().iter().map(Service::public).collect()
    }
    "saveConnection" => |s, cfg: ConnectionConfig| -> SavedConnection {
        s.save_connection(cfg)?
    }
    "deleteConnection" => |s, a: IdArg| -> () {
        s.close(&a.id).await;
        let list: Vec<_> = s.load().into_iter().filter(|c| c.id != a.id).collect();
        s.save_all(&list)?;
    }
    "testConnection" => |s, cfg: ConnectionConfig| -> ServerInfo {
        s.test_connection(cfg).await?
    }
    "connect" => |s, a: IdArg| -> ServerInfo {
        s.open(&a.id, a.password).await?
    }
    "disconnect" => |s, a: IdArg| -> () {
        s.close(&a.id).await;
    }
    "schemas" => |s, a: IdArg| -> Vec<SchemaInfo> {
        s.pool(&a.id).await?.pool.schemas().await?
    }
    "objects" => |s, a: SchemaArg| -> Vec<ObjectInfo> {
        s.pool(&a.id).await?.pool.objects(&a.schema).await?
    }
    "table" => |s, a: SchemaArg| -> TableDetails {
        let name = a.name.context("name")?;
        s.pool(&a.id).await?.pool.table_details(&a.schema, &name).await?
    }
    "completion" => |s, a: SchemaArg| -> BTreeMap<String, Vec<String>> {
        s.pool(&a.id).await?.pool.completion(&a.schema).await?.into_iter().collect()
    }
    "split" => |_s, a: SplitArg| -> Vec<split::Statement> {
        split::split(&a.sql, a.dialect)
    }
    "query" => |s, a: QueryArg| -> QueryResult {
        QueryResult { results: s.query(a).await? }
    }
    "cancel" => |s, a: SessionArg| -> () {
        let key = format!("{}\u{1}{}", a.id, a.session);
        let backend = s.backends.lock().unwrap().get(&key).copied();
        let backend = backend.ok_or_else(|| anyhow!("Nada para cancelar"))?;
        s.pool(&a.id).await?.pool.cancel(backend).await?;
    }
    "closeSession" => |s, a: SessionArg| -> () {
        let key = format!("{}\u{1}{}", a.id, a.session);
        s.sessions.lock().await.remove(&key);
        s.forget_session(&a);
    }
}

fn render_rpc(methods: &[(&str, String, String)]) -> String {
    let mut names: Vec<String> = vec![];
    for (_, p, r) in methods {
        for word in format!("{p} {r}").split(|c: char| !c.is_alphanumeric() && c != '_') {
            let builtin = matches!(word, "Array" | "Record" | "Partial");
            if word.starts_with(|c: char| c.is_ascii_uppercase())
                && !builtin
                && !names.iter().any(|n| n == word)
            {
                names.push(word.to_string());
            }
        }
    }
    names.sort();
    let mut out = String::from("// Gerado pelo Rust (crates/core/src/service.rs). Não edite: rode `cargo test -p sonda-core`.\n\n");
    for n in &names {
        out.push_str(&format!("import type {{ {n} }} from './{n}';\n"));
    }
    out.push_str("\nexport interface RpcMethods {\n");
    for (name, p, r) in methods {
        out.push_str(&format!("  {name}: {{ params: {p}; result: {r} }};\n"));
    }
    out.push_str("}\n");
    out
}

fn looks_broken(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("broken pipe")
        || m.contains("connection reset")
        || m.contains("connection closed")
        || m.contains("io error")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes rpc.ts next to the types ts-rs exports (`cargo test` runs it).
    #[test]
    fn export_rpc_typescript() {
        let dir = std::env::var("TS_RS_EXPORT_DIR").expect("TS_RS_EXPORT_DIR (.cargo/config.toml)");
        std::fs::create_dir_all(&dir).unwrap();
        let ts = rpc_typescript();
        assert!(ts.contains("  query: { params: QueryArg; result: QueryResult };"));
        assert!(ts.contains("import type { SavedConnection } from './SavedConnection';"));
        std::fs::write(std::path::Path::new(&dir).join("rpc.ts"), ts).unwrap();
    }

    #[tokio::test]
    async fn unknown_methods_and_bad_params_are_refused() {
        let s = Service::new(Some(std::env::temp_dir().join("sonda-rpc-test.json")));
        let e = s.call("nope", Value::Null).await.unwrap_err();
        assert!(e.to_string().contains("método desconhecido"));
        let e = s.call("schemas", serde_json::json!({})).await.unwrap_err();
        assert!(e.to_string().contains("parâmetros inválidos"));
    }
}
