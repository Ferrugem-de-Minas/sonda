//! PL/pgSQL debugger over the pldbgapi extension (DBeaver: the PostgreSQL
//! debugger; pgAdmin uses the same protocol).
//!
//! Two connections take part. The target runs the function; a global
//! breakpoint tied to its backend pid stops it at the first line, so no one
//! else's session is caught. The proxy connection steps it, reads the stack,
//! the variables and the source, and sets breakpoints.
//!
//! The server needs `shared_preload_libraries = 'plugin_debugger'` and
//! `CREATE EXTENSION pldbgapi`, and the pldbg functions are for superusers.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::JoinHandle;
use ts_rs::TS;

use crate::driver::{Pool, RowSink, Session};
use crate::export::string_literal;
use crate::model::ColumnInfo;
use crate::split::Dialect;

/// Whether the server can debug, and if not, why.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DebugSupport {
    pub ok: bool,
    /// What is missing, in words.
    pub missing: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DebugArgInfo {
    pub name: String,
    pub data_type: String,
    /// in, out, inout or variadic.
    pub mode: String,
}

/// One PL/pgSQL function or procedure that can be debugged.
#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DebugTarget {
    pub oid: u32,
    pub name: String,
    pub signature: String,
    pub procedure: bool,
    pub args: Vec<DebugArgInfo>,
    pub returns: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DebugFrame {
    pub level: i32,
    pub name: String,
    pub oid: u32,
    pub line: i32,
    pub args: String,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DebugVar {
    pub name: String,
    /// A argument, L local, P parameter of the frame.
    pub class: String,
    pub data_type: String,
    pub value: Option<String>,
}

/// Where the function is, after a start or a step.
#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DebugState {
    pub debug_id: String,
    /// The function ran to the end (or failed); nothing more to step.
    pub finished: bool,
    pub oid: u32,
    pub line: i32,
    pub source: String,
    pub stack: Vec<DebugFrame>,
    pub variables: Vec<DebugVar>,
    pub breakpoints: Vec<i32>,
    /// The function's answer once it finished.
    pub columns: Vec<String>,
    #[ts(type = "Array<Array<string | number | boolean | null>>")]
    pub rows: Vec<Vec<Value>>,
    /// The error the function ended with.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum DebugStep {
    Into,
    Over,
    Continue,
}

type TargetResult = Result<(Vec<String>, Vec<Vec<Value>>), String>;

/// A debugging run: the proxy session, the target running in the background.
pub struct Debugger {
    proxy: Session,
    session: i64,
    target: Option<JoinHandle<TargetResult>>,
    oid: u32,
    sources: std::collections::HashMap<u32, String>,
    breakpoints: BTreeSet<i32>,
    finished: bool,
    outcome: Option<TargetResult>,
}

fn int(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn text(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

async fn one(s: &mut Session, sql: &str) -> Result<Vec<Value>> {
    let rows = s
        .fetch(sql, 1)
        .await
        .map_err(|e| anyhow!("{}", e.message))?;
    rows.into_iter()
        .next()
        .ok_or_else(|| anyhow!("{}", crate::trf!("sem resposta", "no response")))
}

pub async fn support(pool: &Pool) -> Result<DebugSupport> {
    if pool.dialect() != Dialect::Postgres {
        return Ok(DebugSupport {
            ok: false,
            missing: vec![crate::i18n::tr(
                "O depurador é só para PostgreSQL.",
                "The debugger is only for PostgreSQL.",
            )
            .into()],
        });
    }
    let mut s = pool.acquire().await?;
    let row = one(
        &mut s,
        "SELECT current_setting('shared_preload_libraries'),
                EXISTS (SELECT 1 FROM pg_catalog.pg_extension WHERE extname = 'pldbgapi'),
                EXISTS (SELECT 1 FROM pg_catalog.pg_available_extensions WHERE name = 'pldbgapi'),
                (SELECT rolsuper FROM pg_catalog.pg_roles WHERE rolname = current_user)",
    )
    .await?;
    let preload = text(&row[0]).unwrap_or_default();
    let installed = row[1] == Value::Bool(true) || text(&row[1]).as_deref() == Some("t");
    let available = row[2] == Value::Bool(true) || text(&row[2]).as_deref() == Some("t");
    let superuser = row[3] == Value::Bool(true) || text(&row[3]).as_deref() == Some("t");
    let mut missing = vec![];
    if !available {
        missing.push(
            crate::i18n::tr("O servidor não tem a extensão pldebugger instalada (pacote postgresql-NN-pldebugger).", "The server doesn't have the pldebugger extension installed (package postgresql-NN-pldebugger).")
                .into(),
        );
    }
    if !preload
        .split(',')
        .any(|x| x.trim().trim_matches('"').ends_with("plugin_debugger"))
    {
        missing.push(crate::i18n::tr("Falta shared_preload_libraries = 'plugin_debugger' no postgresql.conf, e reiniciar o servidor.", "shared_preload_libraries = 'plugin_debugger' is missing from postgresql.conf, and the server must be restarted.").into());
    }
    if available && !installed {
        missing.push(
            crate::i18n::tr(
                "Falta rodar CREATE EXTENSION pldbgapi neste banco.",
                "CREATE EXTENSION pldbgapi has not been run in this database.",
            )
            .into(),
        );
    }
    if !superuser {
        missing.push(
            crate::i18n::tr(
                "As funções do depurador pedem um usuário superusuário.",
                "The debugger functions require a superuser.",
            )
            .into(),
        );
    }
    Ok(DebugSupport {
        ok: missing.is_empty(),
        missing,
    })
}

/// The PL/pgSQL functions and procedures of that name in the schema.
pub async fn targets(pool: &Pool, schema: &str, name: &str) -> Result<Vec<DebugTarget>> {
    let mut s = pool.acquire().await?;
    let sql = format!(
        "SELECT p.oid::bigint, p.proname::text, pg_catalog.pg_get_function_identity_arguments(p.oid)::text,
                (p.prokind = 'p'), pg_catalog.pg_get_function_result(p.oid)::text,
                COALESCE((SELECT json_agg(json_build_object(
                    'name', COALESCE(p.proargnames[i], ''),
                    'type', pg_catalog.format_type(COALESCE(p.proallargtypes[i], p.proargtypes[i - 1]), NULL),
                    'mode', COALESCE(p.proargmodes[i]::text, 'i')) ORDER BY i)
                  FROM generate_series(1, COALESCE(array_length(p.proallargtypes, 1), p.pronargs)) i), '[]'::json)::text
         FROM pg_catalog.pg_proc p
         JOIN pg_catalog.pg_namespace n ON n.oid = p.pronamespace
         JOIN pg_catalog.pg_language l ON l.oid = p.prolang
         WHERE n.nspname = {} AND p.proname = {} AND l.lanname = 'plpgsql'
         ORDER BY 3",
        string_literal(schema, Dialect::Postgres),
        string_literal(name, Dialect::Postgres)
    );
    let rows = s
        .fetch(&sql, 100)
        .await
        .map_err(|e| anyhow!("{}", e.message))?;
    let mut out = vec![];
    for r in rows {
        let args: Vec<Value> =
            serde_json::from_str(&text(&r[5]).unwrap_or_default()).unwrap_or_default();
        out.push(DebugTarget {
            oid: int(&r[0]).unwrap_or(0) as u32,
            name: text(&r[1]).unwrap_or_default(),
            signature: text(&r[2]).unwrap_or_default(),
            procedure: r[3] == Value::Bool(true) || text(&r[3]).as_deref() == Some("t"),
            returns: text(&r[4]),
            args: args
                .iter()
                .map(|a| DebugArgInfo {
                    name: a["name"].as_str().unwrap_or("").to_string(),
                    data_type: a["type"].as_str().unwrap_or("").to_string(),
                    mode: match a["mode"].as_str().unwrap_or("i") {
                        "o" => "out",
                        "b" => "inout",
                        "v" => "variadic",
                        "t" => "table",
                        _ => "in",
                    }
                    .to_string(),
                })
                .collect(),
        });
    }
    Ok(out)
}

/// The call that runs the function: the argument values are SQL
/// expressions as typed (`42`, `'abc'`, `NULL`, `now()`).
pub fn call_sql(schema: &str, t: &DebugTarget, values: &[String]) -> Result<String> {
    let inputs: Vec<&DebugArgInfo> = t
        .args
        .iter()
        .filter(|a| a.mode != "out" && a.mode != "table")
        .collect();
    if values.len() != inputs.len() {
        bail!(
            "{}",
            crate::trf!(
                "A função pede {} valores e vieram {}.",
                "The function takes {} values and got {}.",
                inputs.len(),
                values.len()
            )
        );
    }
    let mut args = vec![];
    for (a, v) in inputs.iter().zip(values) {
        let v = v.trim();
        if v.contains(';') && !v.starts_with('\'') {
            bail!(
                "{}",
                crate::trf!(
                    "Valor de {} inválido: use uma expressão SQL simples.",
                    "Invalid value for {}: use a simple SQL expression.",
                    a.name
                )
            );
        }
        let v = if v.is_empty() { "NULL" } else { v };
        args.push(format!("({v})::{}", a.data_type));
    }
    // Procedures take NULL for their OUT arguments.
    if t.procedure {
        let mut all = vec![];
        let mut it = args.into_iter();
        for a in &t.args {
            if a.mode == "out" {
                all.push(format!("NULL::{}", a.data_type));
            } else {
                all.push(it.next().unwrap_or_else(|| "NULL".into()));
            }
        }
        args = all;
    }
    let q = |s: &str| crate::driver::quote_ident(s, Dialect::Postgres);
    Ok(if t.procedure {
        format!("CALL {}.{}({})", q(schema), q(&t.name), args.join(", "))
    } else {
        format!(
            "SELECT * FROM {}.{}({})",
            q(schema),
            q(&t.name),
            args.join(", ")
        )
    })
}

struct Collect {
    cols: Vec<String>,
    rows: Vec<Vec<Value>>,
}
impl RowSink for Collect {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        self.cols = columns.iter().map(|c| c.name.clone()).collect();
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        if self.rows.len() < 1000 {
            self.rows.push(cells.to_vec());
        }
        Ok(())
    }
}

impl Debugger {
    /// Starts the function on its own connection and waits until it stops at
    /// its first line.
    /// With `keep` false the run is undone at the end (ROLLBACK).
    pub async fn start(pool: &Pool, call: String, oid: u32, keep: bool) -> Result<Debugger> {
        let mut proxy = pool.acquire().await?;
        proxy.close_on_drop();
        let mut target = pool.acquire().await?;
        target.close_on_drop();
        let pid = target.backend_id().await.ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!(
                    "Não deu para saber o processo da conexão",
                    "Couldn't find out the connection's process"
                )
            )
        })?;
        let session = int(&one(&mut proxy, "SELECT pldbg_create_listener()").await?[0])
            .ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "pldbg_create_listener não respondeu",
                        "pldbg_create_listener didn't respond"
                    )
                )
            })?;
        one(
            &mut proxy,
            &format!("SELECT pldbg_set_global_breakpoint({session}, {oid}, -1, {pid})"),
        )
        .await?;
        let handle = tokio::spawn(async move {
            let mut sink = Collect {
                cols: vec![],
                rows: vec![],
            };
            target.run_simple("BEGIN").await.map_err(|e| plain(&e))?;
            let r = target.export(&call, &mut sink).await;
            let end = if keep && r.is_ok() {
                "COMMIT"
            } else {
                "ROLLBACK"
            };
            let _ = target.run_simple(end).await;
            match r {
                Ok(_) => Ok((sink.cols, sink.rows)),
                Err(e) => Err(plain(&e)),
            }
        });
        let mut d = Debugger {
            proxy,
            session,
            target: Some(handle),
            oid,
            sources: Default::default(),
            breakpoints: BTreeSet::new(),
            finished: false,
            outcome: None,
        };
        // The target attaches when it reaches the function, unless it fails first.
        let wait = format!("SELECT pldbg_wait_for_target({session})");
        match d.proxy_wait(&wait).await? {
            Waited::Target(r) => {
                d.finish(r);
                return Ok(d);
            }
            Waited::Row(_) => {}
        }
        // Then the first stop, at the top of the function.
        let first =
            format!("SELECT func::bigint, linenumber FROM pldbg_wait_for_breakpoint({session})");
        if let Waited::Target(r) = d.proxy_wait(&first).await? {
            d.finish(r);
        }
        Ok(d)
    }

    fn finish(&mut self, r: TargetResult) {
        self.finished = true;
        self.outcome = Some(r);
    }

    pub fn is_finished(&self) -> bool {
        self.finished
    }

    /// The state of a run that ended before stopping anywhere (an error in
    /// the arguments, or the breakpoint never reached).
    pub fn final_state(&mut self, id: &str) -> DebugState {
        let r = self.outcome.take().unwrap_or_else(|| {
            Err(crate::i18n::tr("a função terminou", "the function ended").into())
        });
        let mut st = DebugState {
            debug_id: id.into(),
            finished: true,
            oid: self.oid,
            ..Default::default()
        };
        match r {
            Ok((c, rows)) => {
                st.columns = c;
                st.rows = rows;
                st.error = Some(
                    crate::i18n::tr(
                        "A função terminou sem parar no depurador: o servidor não ligou a parada nela.",
                        "The function ended without stopping in the debugger: the server didn't set the breakpoint on it.",
                    )
                    .into(),
                );
            }
            Err(e) => st.error = Some(e),
        }
        st
    }

    /// Runs a proxy call that blocks until the target stops again, unless
    /// the target ends first.
    async fn proxy_wait(&mut self, sql: &str) -> Result<Waited> {
        let target = self.target.as_mut().ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!("a função já terminou", "the function has already ended")
            )
        })?;
        tokio::select! {
            r = self.proxy.fetch(sql, 1) => {
                let rows = r.map_err(|e| anyhow!("{}", e.message))?;
                Ok(Waited::Row(rows.into_iter().next().unwrap_or_default()))
            }
            done = target => {
                self.target = None;
                Ok(Waited::Target(done.unwrap_or_else(|e| Err(e.to_string()))))
            }
        }
    }

    /// Steps or continues, then reads where it stopped.
    pub async fn step(&mut self, id: &str, how: DebugStep) -> Result<DebugState> {
        if self.finished {
            bail!(
                "{}",
                crate::trf!("A função já terminou.", "The function has already ended.")
            );
        }
        let f = match how {
            DebugStep::Into => "pldbg_step_into",
            DebugStep::Over => "pldbg_step_over",
            DebugStep::Continue => "pldbg_continue",
        };
        let sql = format!("SELECT func::bigint, linenumber FROM {f}({})", self.session);
        let mut waited = self.proxy_wait(&sql).await?;
        // pldebugger keeps a caller in stepping mode after a step into, so
        // "continue" would stop on the caller's next line. Continue means
        // "to a breakpoint or the end": go on until it is one.
        if how == DebugStep::Continue {
            for _ in 0..10_000 {
                if !matches!(waited, Waited::Row(ref r) if !r.is_empty() && !r[0].is_null()) {
                    break;
                }
                // The answer's line number is off by one; the stack's is not.
                let top = one(
                    &mut self.proxy,
                    &format!(
                        "SELECT func::bigint, linenumber FROM pldbg_get_stack({}) ORDER BY level LIMIT 1",
                        self.session
                    ),
                )
                .await?;
                let (Some(oid), Some(line)) = (top.first().and_then(int), top.get(1).and_then(int))
                else {
                    break;
                };
                if oid == i64::from(self.oid) && self.breakpoints.contains(&(line as i32)) {
                    break;
                }
                waited = self.proxy_wait(&sql).await?;
            }
        }
        match waited {
            Waited::Target(r) => Ok(self.ended(id, r).await),
            Waited::Row(row) if row.is_empty() || row[0].is_null() => {
                // The proxy answered nothing: the target ended; collect it.
                let r = match self.target.take() {
                    Some(h) => tokio::time::timeout(Duration::from_secs(30), h)
                        .await
                        .map_err(|_| {
                            crate::i18n::tr("a função não terminou", "the function didn't end")
                                .to_string()
                        })
                        .and_then(|j| j.unwrap_or_else(|e| Err(e.to_string()))),
                    None => Err(crate::i18n::tr("a função terminou", "the function ended").into()),
                };
                Ok(self.ended(id, r).await)
            }
            Waited::Row(_) => self.state(id).await,
        }
    }

    async fn ended(&mut self, id: &str, r: TargetResult) -> DebugState {
        self.finished = true;
        let mut st = DebugState {
            debug_id: id.into(),
            finished: true,
            oid: self.oid,
            ..Default::default()
        };
        st.source = self.sources.get(&self.oid).cloned().unwrap_or_default();
        match r {
            Ok((cols, rows)) => {
                st.columns = cols;
                st.rows = rows;
            }
            Err(e) => st.error = Some(e),
        }
        st
    }

    /// Where the target is now: stack, variables, source of the top frame.
    pub async fn state(&mut self, id: &str) -> Result<DebugState> {
        if self.finished {
            bail!(
                "{}",
                crate::trf!("A função já terminou.", "The function has already ended.")
            );
        }
        let s = self.session;
        let frames = self
            .proxy
            .fetch(&format!("SELECT level, targetname, func::bigint, linenumber, args FROM pldbg_get_stack({s})"), 200)
            .await
            .map_err(|e| anyhow!("{}", e.message))?;
        let stack: Vec<DebugFrame> = frames
            .iter()
            .map(|r| DebugFrame {
                level: int(&r[0]).unwrap_or(0) as i32,
                name: text(&r[1]).unwrap_or_default(),
                oid: int(&r[2]).unwrap_or(0) as u32,
                line: int(&r[3]).unwrap_or(0) as i32,
                args: text(&r[4]).unwrap_or_default(),
            })
            .collect();
        let top = stack.first().cloned();
        let oid = top.as_ref().map(|f| f.oid).unwrap_or(self.oid);
        if !self.sources.contains_key(&oid) {
            let src = one(
                &mut self.proxy,
                &format!("SELECT pldbg_get_source({s}, {oid})"),
            )
            .await?;
            self.sources.insert(oid, text(&src[0]).unwrap_or_default());
        }
        let vars = self
            .proxy
            .fetch(&format!("SELECT name, varclass::text, pg_catalog.format_type(dtype, NULL), value FROM pldbg_get_variables({s})"), 500)
            .await
            .map_err(|e| anyhow!("{}", e.message))?;
        Ok(DebugState {
            debug_id: id.into(),
            finished: false,
            oid,
            line: top.as_ref().map(|f| f.line).unwrap_or(0),
            source: self.sources[&oid].clone(),
            stack,
            variables: vars
                .iter()
                .map(|r| DebugVar {
                    name: text(&r[0]).unwrap_or_default(),
                    class: text(&r[1]).unwrap_or_default(),
                    data_type: text(&r[2]).unwrap_or_default(),
                    value: text(&r[3]),
                })
                .collect(),
            breakpoints: if oid == self.oid {
                self.breakpoints.iter().copied().collect()
            } else {
                vec![]
            },
            ..Default::default()
        })
    }

    /// Sets or removes a breakpoint on a line of the debugged function.
    pub async fn breakpoint(&mut self, line: i32, on: bool) -> Result<Vec<i32>> {
        let (s, oid) = (self.session, self.oid);
        let f = if on {
            "pldbg_set_breakpoint"
        } else {
            "pldbg_drop_breakpoint"
        };
        one(&mut self.proxy, &format!("SELECT {f}({s}, {oid}, {line})")).await?;
        if on {
            self.breakpoints.insert(line);
        } else {
            self.breakpoints.remove(&line);
        }
        Ok(self.breakpoints.iter().copied().collect())
    }

    /// Changes a variable's value in the current frame.
    pub async fn set_value(&mut self, name: &str, value: &str) -> Result<()> {
        let s = self.session;
        let r = one(
            &mut self.proxy,
            &format!(
                "SELECT pldbg_deposit_value({s}, {}, -1, {})",
                string_literal(name, Dialect::Postgres),
                string_literal(value, Dialect::Postgres)
            ),
        )
        .await?;
        if r.first() == Some(&Value::Bool(false)) || text(&r[0]).as_deref() == Some("f") {
            bail!(
                "{}",
                crate::trf!(
                    "O servidor não aceitou o valor para {name}.",
                    "The server didn't accept the value for {name}."
                )
            );
        }
        Ok(())
    }

    /// Stops the run; the function's transaction is rolled back.
    pub async fn stop(mut self) {
        if !self.finished {
            let _ = tokio::time::timeout(
                Duration::from_secs(5),
                self.proxy.fetch(
                    &format!("SELECT * FROM pldbg_abort_target({})", self.session),
                    1,
                ),
            )
            .await;
        }
        if let Some(h) = self.target.take() {
            h.abort();
        }
    }
}

enum Waited {
    Row(Vec<Value>),
    Target(TargetResult),
}

/// The server's own words for an error, without the driver's wrapping.
fn plain(e: &anyhow::Error) -> String {
    for cause in e.chain() {
        if let Some(sqlx::Error::Database(d)) = cause.downcast_ref::<sqlx::Error>() {
            return d.message().to_string();
        }
    }
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(procedure: bool) -> DebugTarget {
        DebugTarget {
            oid: 1,
            name: "total cliente".into(),
            signature: String::new(),
            procedure,
            returns: None,
            args: vec![
                DebugArgInfo {
                    name: "p".into(),
                    data_type: "bigint".into(),
                    mode: "in".into(),
                },
                DebugArgInfo {
                    name: "r".into(),
                    data_type: "numeric".into(),
                    mode: "out".into(),
                },
                DebugArgInfo {
                    name: "t".into(),
                    data_type: "text".into(),
                    mode: "in".into(),
                },
            ],
        }
    }

    #[test]
    fn calls_cast_each_value_to_its_type() {
        assert_eq!(
            call_sql("loja", &target(false), &["42".into(), "'a'".into()]).unwrap(),
            r#"SELECT * FROM loja."total cliente"((42)::bigint, ('a')::text)"#
        );
        assert_eq!(
            call_sql("loja", &target(true), &["".into(), "'a'".into()]).unwrap(),
            r#"CALL loja."total cliente"((NULL)::bigint, NULL::numeric, ('a')::text)"#
        );
        assert!(call_sql("loja", &target(false), &["1".into()]).is_err());
        assert!(call_sql(
            "loja",
            &target(false),
            &["1); drop table x; --".into(), "1".into()]
        )
        .is_err());
    }
}
