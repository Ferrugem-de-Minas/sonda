//! A small MCP server (JSON-RPC over stdin/stdout) that lets the assistant
//! look at one connection: list tables, describe one, run a query and read
//! a query plan. Everything runs read-only: the connection is opened as
//! read-only, write statements are refused before they reach the server, and
//! PostgreSQL and MySQL run each query inside a read-only transaction that
//! is rolled back.
//!
//! The desktop app and `sonda-server` start it as `<exe> --mcp-db <id>` for
//! the Claude Code process the assistant runs.

use std::path::PathBuf;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

use crate::domain::sql::split::Dialect;
use crate::domain::sql::{split, statement};
use crate::Service;

/// Rows a query returns to the assistant at most.
const MAX_ROWS: usize = 200;
/// Characters kept of one value.
const MAX_CELL: usize = 300;

pub struct McpDb {
    svc: Service,
    id: String,
    password: Option<String>,
    connected: bool,
}

impl McpDb {
    /// `store` is the connections file; `keychain` says whether saved
    /// passwords live in the system keychain.
    pub fn new(store: PathBuf, keychain: bool, id: String, password: Option<String>) -> Self {
        let mut svc = Service::new(Some(store)).read_only_everywhere();
        if keychain {
            svc = svc.with_vault(crate::infrastructure::vault::Vault::system());
        }
        McpDb {
            svc,
            id,
            password,
            connected: false,
        }
    }

    /// The folder of what came in Sonda's installer.
    pub fn with_bundled(mut self, folder: &std::path::Path) -> Self {
        self.svc = self.svc.with_bundled(folder);
        self
    }

    /// Reads requests from stdin and answers on stdout until stdin closes.
    pub async fn serve_stdio(mut self) -> Result<()> {
        let mut lines = BufReader::new(tokio::io::stdin()).lines();
        let mut out = tokio::io::stdout();
        while let Some(line) = lines.next_line().await? {
            if line.trim().is_empty() {
                continue;
            }
            let Ok(req) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let Some(reply) = self.handle(&req).await {
                let mut text = serde_json::to_string(&reply)?;
                text.push('\n');
                out.write_all(text.as_bytes()).await?;
                out.flush().await?;
            }
        }
        Ok(())
    }

    /// Answers one JSON-RPC message; `None` for notifications.
    pub async fn handle(&mut self, req: &Value) -> Option<Value> {
        let id = req.get("id").cloned()?;
        let method = req["method"].as_str().unwrap_or("");
        let result = match method {
            "initialize" => Ok(json!({
                "protocolVersion": req["params"]["protocolVersion"].as_str().unwrap_or("2025-06-18"),
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "sonda", "version": env!("CARGO_PKG_VERSION") },
                "instructions": "Tools to read the database open in Sonda. Everything runs read-only."
            })),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({ "tools": tools() })),
            "tools/call" => {
                let name = req["params"]["name"].as_str().unwrap_or("");
                let args = req["params"]["arguments"].clone();
                Ok(match self.call(name, &args).await {
                    Ok(text) => json!({ "content": [{ "type": "text", "text": text }] }),
                    Err(e) => {
                        json!({ "content": [{ "type": "text", "text": format!("{e:#}") }], "isError": true })
                    }
                })
            }
            _ => Err(json!({ "code": -32601, "message": format!("unknown method: {method}") })),
        };
        Some(match result {
            Ok(r) => json!({ "jsonrpc": "2.0", "id": id, "result": r }),
            Err(e) => json!({ "jsonrpc": "2.0", "id": id, "error": e }),
        })
    }

    async fn connect(&mut self) -> Result<Dialect> {
        if !self.connected {
            self.svc
                .call(
                    "connect",
                    json!({ "id": self.id, "password": self.password }),
                )
                .await
                .context("Could not connect to the database")?;
            self.connected = true;
        }
        let list = self.svc.call("listConnections", json!({})).await?;
        let dialect = list
            .as_array()
            .and_then(|l| l.iter().find(|c| c["id"] == self.id.as_str()))
            .and_then(|c| serde_json::from_value(c["driver"].clone()).ok())
            .unwrap_or_default();
        Ok(dialect)
    }

    async fn call(&mut self, name: &str, args: &Value) -> Result<String> {
        let dialect = self.connect().await?;
        let id = self.id.clone();
        match name {
            "list_tables" => {
                let schemas = self.svc.call("schemas", json!({ "id": id })).await?;
                let wanted = args["schema"].as_str();
                let mut out = String::new();
                for s in schemas.as_array().into_iter().flatten() {
                    let sname = s["name"].as_str().unwrap_or("");
                    if s["system"] == true && wanted != Some(sname) {
                        continue;
                    }
                    if wanted.is_some_and(|w| w != sname) {
                        continue;
                    }
                    let objs = self
                        .svc
                        .call("objects", json!({ "id": id, "schema": sname }))
                        .await?;
                    out.push_str(&format!("## {sname}\n"));
                    for o in objs.as_array().into_iter().flatten() {
                        let mut line = format!(
                            "- {} ({})",
                            o["name"].as_str().unwrap_or(""),
                            o["kind"].as_str().unwrap_or("")
                        );
                        if let Some(n) = o["rowEstimate"].as_i64() {
                            line.push_str(&format!(", ~{n} rows"));
                        }
                        if let Some(c) = o["comment"].as_str().filter(|c| !c.is_empty()) {
                            line.push_str(&format!(" — {c}"));
                        }
                        out.push_str(&line);
                        out.push('\n');
                    }
                }
                Ok(if out.is_empty() {
                    "No schema found.".into()
                } else {
                    out
                })
            }
            "describe_table" => {
                let schema = args["schema"].as_str().context("missing schema")?;
                let table = args["table"].as_str().context("missing table")?;
                let d = self
                    .svc
                    .call(
                        "table",
                        json!({ "id": id, "schema": schema, "name": table }),
                    )
                    .await?;
                Ok(describe(&d))
            }
            "run_query" => {
                let sql = args["sql"].as_str().context("missing sql")?;
                let limit = args["limit"]
                    .as_u64()
                    .map(|n| n as usize)
                    .unwrap_or(50)
                    .clamp(1, MAX_ROWS);
                let schema = args["schema"].as_str();
                self.read_only_query(dialect, sql, schema, limit).await
            }
            "explain_query" => {
                let sql = args["sql"].as_str().context("missing sql")?;
                let schema = args["schema"].as_str();
                let body = sql.trim().trim_end_matches(';');
                let plan = match dialect {
                    Dialect::Postgres => format!("EXPLAIN {body}"),
                    Dialect::Mysql => format!("EXPLAIN FORMAT=TREE {body}"),
                    Dialect::Sqlite => format!("EXPLAIN QUERY PLAN {body}"),
                    Dialect::Clickhouse => format!("EXPLAIN indexes = 1 {body}"),
                    Dialect::Ansi | Dialect::Hive => format!("EXPLAIN {body}"),
                    Dialect::Oracle | Dialect::Sqlserver => {
                        bail!("The plan of this database is only available in the Sonda window.")
                    }
                };
                // EXPLAIN without ANALYZE doesn't run the statement, but the
                // statement itself still has to be one that only reads.
                self.read_only_query_raw(dialect, body, &plan, schema, MAX_ROWS)
                    .await
            }
            other => bail!("unknown tool: {other}"),
        }
    }

    async fn read_only_query(
        &mut self,
        dialect: Dialect,
        sql: &str,
        schema: Option<&str>,
        limit: usize,
    ) -> Result<String> {
        self.read_only_query_raw(dialect, sql, sql, schema, limit)
            .await
    }

    /// Checks `check` (the user's statement) and runs `run` inside a
    /// read-only transaction.
    async fn read_only_query_raw(
        &mut self,
        dialect: Dialect,
        check: &str,
        run: &str,
        schema: Option<&str>,
        limit: usize,
    ) -> Result<String> {
        let stmts = split::split(check, dialect);
        if stmts.len() != 1 {
            bail!("Send one statement at a time.");
        }
        let text = stmts[0].text.trim().trim_end_matches(';').to_string();
        if statement::is_write(&text, dialect)
            || statement::transaction_control(&text, dialect).is_some()
        {
            bail!("Only statements that read can run. This one changes data, structure or transactions; suggest the SQL for the person to run.");
        }
        let run = if run == check {
            text.clone()
        } else {
            run.trim().trim_end_matches(';').to_string()
        };
        let (before, after): (&[&str], &[&str]) = match dialect {
            Dialect::Postgres => (
                &["BEGIN READ ONLY", "SET LOCAL statement_timeout = '60s'"],
                &["ROLLBACK"],
            ),
            Dialect::Mysql => (
                &[
                    "SET SESSION MAX_EXECUTION_TIME = 60000",
                    "START TRANSACTION READ ONLY",
                ],
                &["ROLLBACK"],
            ),
            _ => (&[], &[]),
        };
        let mut sql = String::new();
        for s in before {
            sql.push_str(s);
            sql.push_str(";\n");
        }
        sql.push_str(&run);
        sql.push_str(";\n");
        for s in after {
            sql.push_str(s);
            sql.push_str(";\n");
        }
        let r = self
            .svc
            .call(
                "query",
                json!({ "id": self.id, "session": "assistente", "sql": sql, "mode": "all", "limit": limit,
                        "continueOnError": true, "schema": schema }),
            )
            .await?;
        let results = r["results"].as_array().cloned().unwrap_or_default();
        for rs in &results[..before.len().min(results.len())] {
            if let Some(m) = rs["error"]["message"].as_str() {
                return Err(anyhow!("Could not open the read-only transaction: {m}"));
            }
        }
        let rs = results
            .get(before.len())
            .context("the database did not respond")?;
        if let Some(m) = rs["error"]["message"].as_str() {
            bail!("Database error: {m}");
        }
        Ok(table_text(rs))
    }
}

/// The tools offered to the assistant.
fn tools() -> Value {
    json!([
        {
            "name": "list_tables",
            "description": "Lists the database's tables, views and other objects, by schema, with the approximate number of rows and the comments.",
            "inputSchema": { "type": "object", "properties": {
                "schema": { "type": "string", "description": "Only this schema (optional)." }
            }}
        },
        {
            "name": "describe_table",
            "description": "Shows a table's columns (type, nullability, default, comment), primary key, indexes and foreign keys.",
            "inputSchema": { "type": "object", "required": ["schema", "table"], "properties": {
                "schema": { "type": "string" },
                "table": { "type": "string" }
            }}
        },
        {
            "name": "run_query",
            "description": "Runs ONE SQL statement that reads (SELECT, SHOW, DESCRIBE...) and returns up to 200 rows. Statements that change data or structure are refused. Use LIMIT and aggregations; avoid fetching whole tables.",
            "inputSchema": { "type": "object", "required": ["sql"], "properties": {
                "sql": { "type": "string" },
                "schema": { "type": "string", "description": "Schema where names without a schema are looked up." },
                "limit": { "type": "integer", "description": "Rows to return, up to 200 (default 50)." }
            }}
        },
        {
            "name": "explain_query",
            "description": "Shows the execution plan of a statement that reads, without running it.",
            "inputSchema": { "type": "object", "required": ["sql"], "properties": {
                "sql": { "type": "string" },
                "schema": { "type": "string" }
            }}
        }
    ])
}

fn cell(v: &Value) -> String {
    let s = match v {
        Value::Null => "NULL".to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let s = s.replace(['\n', '\t'], " ");
    if s.chars().count() > MAX_CELL {
        let cut: String = s.chars().take(MAX_CELL).collect();
        format!("{cut}…")
    } else {
        s
    }
}

fn table_text(rs: &Value) -> String {
    let cols: Vec<String> = rs["columns"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| {
            format!(
                "{} ({})",
                c["name"].as_str().unwrap_or(""),
                c["typeName"].as_str().unwrap_or("")
            )
        })
        .collect();
    if cols.is_empty() {
        return match rs["rowsAffected"].as_u64() {
            Some(n) => format!("Statement executed ({n} rows)."),
            None => "Statement executed, no rows.".into(),
        };
    }
    let rows = rs["rows"].as_array().cloned().unwrap_or_default();
    let mut out = cols.join("\t");
    out.push('\n');
    for r in &rows {
        let line: Vec<String> = r.as_array().into_iter().flatten().map(cell).collect();
        out.push_str(&line.join("\t"));
        out.push('\n');
    }
    out.push_str(&format!("({} rows", rows.len()));
    if rs["truncated"] == true {
        out.push_str("; there are more rows that were not returned");
    }
    out.push(')');
    out
}

fn describe(d: &Value) -> String {
    let mut out = String::new();
    for c in d["columns"].as_array().into_iter().flatten() {
        let mut line = format!(
            "- {} {}{}",
            c["name"].as_str().unwrap_or(""),
            c["dataType"]
                .as_str()
                .or(c["typeName"].as_str())
                .unwrap_or(""),
            if c["nullable"] == false {
                " NOT NULL"
            } else {
                ""
            }
        );
        if c["primaryKey"] == true {
            line.push_str(" (primary key)");
        }
        if let Some(v) = c["extra"].as_str().filter(|s| !s.is_empty()) {
            line.push_str(&format!(" [{v}]"));
        }
        if let Some(v) = c["default"].as_str().filter(|s| !s.is_empty()) {
            line.push_str(&format!(" DEFAULT {v}"));
        }
        if let Some(v) = c["comment"].as_str().filter(|s| !s.is_empty()) {
            line.push_str(&format!(" — {v}"));
        }
        out.push_str(&line);
        out.push('\n');
    }
    // Keys, indexes and anything else the details carry, as compact JSON.
    let mut rest = d.clone();
    if let Some(o) = rest.as_object_mut() {
        o.remove("columns");
        o.remove("schema");
        o.remove("name");
        o.retain(|_, v| !v.is_null() && v != &json!([]) && v != &json!(""));
    }
    if rest.as_object().is_some_and(|o| !o.is_empty()) {
        out.push_str("\nOther details: ");
        out.push_str(&rest.to_string());
    }
    out
}

/// What the binaries do with `--mcp-db <id>`: serve until stdin closes.
/// The password, when the connection doesn't save one, comes in a file the
/// app wrote for this run (`SONDA_MCP_SECRET_FILE`), deleted once read.
pub async fn run_from_env(store: PathBuf, bundled: Option<PathBuf>, id: String) -> Result<()> {
    let keychain = std::env::var("SONDA_MCP_KEYCHAIN").is_ok_and(|v| v == "1");
    let password = match std::env::var("SONDA_MCP_SECRET_FILE") {
        Ok(path) if !path.is_empty() => {
            let p = std::fs::read_to_string(&path).ok();
            let _ = std::fs::remove_file(&path);
            p
        }
        _ => None,
    };
    let mut server = McpDb::new(store, keychain, id, password);
    if let Some(folder) = bundled {
        server = server.with_bundled(&folder);
    }
    server.serve_stdio().await
}
