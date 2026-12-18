//! The application service: saved connections, open pools, editor sessions
//! and a single JSON entry point (`call`) shared by the desktop app and the
//! web server.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::Mutex;

use crate::db::{self, Conn, ExecOptions, Pool};
use crate::meta;
use crate::model::*;
use crate::split::{self, Dialect};

struct Open {
    pool: Pool,
    config: ConnectionConfig,
}

pub struct Service {
    store: PathBuf,
    open: Mutex<HashMap<String, Arc<Open>>>,
    sessions: Mutex<HashMap<String, Arc<Mutex<Conn>>>>,
    backends: std::sync::Mutex<HashMap<String, i64>>,
    /// Schema each session was last switched to, so the switch runs only on change.
    session_schema: std::sync::Mutex<HashMap<String, String>>,
    /// Passwords typed for this run only (not saved).
    typed_passwords: std::sync::Mutex<HashMap<String, String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdArg {
    id: String,
    password: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SchemaArg {
    id: String,
    schema: String,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryArg {
    pub id: String,
    pub session: String,
    pub sql: String,
    /// all | current | exact
    pub mode: String,
    #[serde(default)]
    pub cursor: usize,
    /// UTF-16 offset of `sql` inside the editor (used for selections).
    #[serde(default)]
    pub base: usize,
    pub limit: Option<usize>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub continue_on_error: bool,
    /// Schema picked in the editor's toolbar; unqualified names resolve there.
    #[serde(default)]
    pub schema: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionArg {
    id: String,
    session: String,
}

/// Makes unqualified names resolve in `schema`. Returns whether it worked.
async fn use_schema(conn: &mut Conn, dialect: split::Dialect, schema: &str) -> bool {
    let sql = match dialect {
        split::Dialect::Postgres if schema == "public" => "SET search_path TO public".to_string(),
        split::Dialect::Postgres => format!(
            "SET search_path TO {}, public",
            crate::meta::quote_ident(schema, dialect)
        ),
        split::Dialect::Mysql => format!("USE {}", crate::meta::quote_ident(schema, dialect)),
        split::Dialect::Clickhouse => {
            if let Conn::Ch(s) = conn {
                s.set_database(schema);
            }
            return true;
        }
        // SQLite resolves unqualified names across attached files.
        _ => return true,
    };
    db::run_simple(conn, &sql).await.is_ok()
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
            .and_then(|s| serde_json::from_str(&s).ok())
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

    fn public(c: &ConnectionConfig) -> Value {
        let mut v = serde_json::to_value(c).unwrap_or(Value::Null);
        let has = c
            .password
            .as_deref()
            .map(|p| !p.is_empty())
            .unwrap_or(false);
        v["password"] = Value::Null;
        v["hasPassword"] = Value::Bool(has);
        v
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
        let pool = db::connect(&cfg).await?;
        let info = db::server_info(&pool).await?;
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

    async fn session(&self, id: &str, session: &str) -> Result<Arc<Mutex<Conn>>> {
        let key = format!("{id}\u{1}{session}");
        if let Some(s) = self.sessions.lock().await.get(&key) {
            return Ok(s.clone());
        }
        let open = self.pool(id).await?;
        let mut conn = open.pool.acquire().await?;
        if let Some(b) = db::backend_id(&mut conn).await {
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
            if current.as_deref() != Some(schema) && use_schema(&mut conn, dialect, schema).await {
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
            let rs = db::execute(&mut conn, &s, &opts).await;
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
        if open.config.read_only && db::is_write(sql, dialect) {
            return Err(anyhow!("Conexão somente leitura"));
        }
        let mut conn = open.pool.acquire().await?;
        if let Some(schema) = schema.filter(|s| !s.is_empty()) {
            // The connection goes back closed, so the switch can't leak into
            // other work that borrows it from the pool.
            conn.close_on_drop();
            use_schema(&mut conn, dialect, schema).await;
        }
        crate::export::csv(&mut conn, sql, w)
            .await
            .map_err(plain_error)
    }

    // ------------------------------------------------------------ dispatch

    pub async fn call(&self, method: &str, params: Value) -> Result<Value> {
        Ok(match method {
            "listConnections" => Value::Array(self.load().iter().map(Self::public).collect()),
            "saveConnection" => {
                let mut cfg: ConnectionConfig = parse(params)?;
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
                Self::public(&cfg)
            }
            "deleteConnection" => {
                let a: IdArg = parse(params)?;
                self.close(&a.id).await;
                let list: Vec<_> = self.load().into_iter().filter(|c| c.id != a.id).collect();
                self.save_all(&list)?;
                Value::Null
            }
            "testConnection" => {
                let mut cfg: ConnectionConfig = parse(params)?;
                if cfg.password.as_deref().unwrap_or("").is_empty() && !cfg.id.is_empty() {
                    cfg.password = self
                        .find(&cfg.id)
                        .ok()
                        .and_then(|c| c.password)
                        .or_else(|| self.typed_passwords.lock().unwrap().get(&cfg.id).cloned());
                }
                let pool = db::connect(&cfg).await?;
                let info = db::server_info(&pool).await;
                pool.close().await;
                serde_json::to_value(info?)?
            }
            "connect" => {
                let a: IdArg = parse(params)?;
                serde_json::to_value(self.open(&a.id, a.password).await?)?
            }
            "disconnect" => {
                let a: IdArg = parse(params)?;
                self.close(&a.id).await;
                Value::Null
            }
            "schemas" => {
                let a: IdArg = parse(params)?;
                serde_json::to_value(meta::schemas(&self.pool(&a.id).await?.pool).await?)?
            }
            "objects" => {
                let a: SchemaArg = parse(params)?;
                serde_json::to_value(
                    meta::objects(&self.pool(&a.id).await?.pool, &a.schema).await?,
                )?
            }
            "table" => {
                let a: SchemaArg = parse(params)?;
                let name = a.name.context("name")?;
                serde_json::to_value(
                    meta::table_details(&self.pool(&a.id).await?.pool, &a.schema, &name).await?,
                )?
            }
            "completion" => {
                let a: SchemaArg = parse(params)?;
                let tables =
                    meta::completion_schema(&self.pool(&a.id).await?.pool, &a.schema).await?;
                let map: serde_json::Map<String, Value> =
                    tables.into_iter().map(|(t, c)| (t, json!(c))).collect();
                Value::Object(map)
            }
            "split" => {
                #[derive(Deserialize)]
                struct A {
                    sql: String,
                    dialect: Dialect,
                }
                let a: A = parse(params)?;
                serde_json::to_value(split::split(&a.sql, a.dialect))?
            }
            "query" => {
                let a: QueryArg = parse(params)?;
                json!({ "results": self.query(a).await? })
            }
            "cancel" => {
                let a: SessionArg = parse(params)?;
                let key = format!("{}\u{1}{}", a.id, a.session);
                let backend = self.backends.lock().unwrap().get(&key).copied();
                let backend = backend.ok_or_else(|| anyhow!("Nada para cancelar"))?;
                db::cancel(&self.pool(&a.id).await?.pool, backend).await?;
                Value::Null
            }
            "closeSession" => {
                let a: SessionArg = parse(params)?;
                let key = format!("{}\u{1}{}", a.id, a.session);
                self.sessions.lock().await.remove(&key);
                self.backends.lock().unwrap().remove(&key);
                Value::Null
            }
            other => return Err(anyhow!("método desconhecido: {other}")),
        })
    }
}

fn looks_broken(msg: &str) -> bool {
    let m = msg.to_ascii_lowercase();
    m.contains("broken pipe")
        || m.contains("connection reset")
        || m.contains("connection closed")
        || m.contains("io error")
}
