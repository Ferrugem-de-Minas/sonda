//! Any database with a JDBC driver.
//!
//! The drivers run in a Java process of their own ([`bridge`]), started with
//! the connection and ended with it. What JDBC tells about the tables fills
//! the tree; [`catalog`] asks Oracle and SQL Server for what it leaves out,
//! such as the source of procedures.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use self::bridge::Bridge;
use super::{group_columns, pg_catalog, DriverSession};
use crate::application::ports::RowSink;
use crate::domain::model::*;
use crate::domain::sql::ddl::jdbc_table_ddl;
use crate::domain::sql::split::Dialect;
use crate::domain::sql::statement::transaction_control;

pub mod bridge;
mod catalog;
mod codec;
mod extras;

/// Rows in each message of the bridge.
const BATCH: usize = 1000;

/// Everything needed to open the connection.
pub struct Launch {
    pub java: String,
    /// Where the bridge's JAR and the drivers' own files go.
    pub folder: PathBuf,
    pub jars: Vec<PathBuf>,
    pub class: String,
    pub url: String,
    /// Account included.
    pub properties: BTreeMap<String, String>,
    pub kerberos: Option<KerberosConfig>,
    pub dialect: Dialect,
    /// Id of the driver.
    pub product: String,
    pub read_only: bool,
}

struct Inner {
    bridge: Bridge,
    launch: Launch,
    info: Value,
    next: AtomicI64,
}

#[derive(Clone)]
pub struct Pool(Arc<Inner>);

pub struct Session {
    inner: Arc<Inner>,
    id: i64,
}

/// The session that reads the tree.
const TREE: i64 = 0;

/// An error of a JDBC driver.
#[derive(Debug)]
pub struct JdbcError(pub DbError);

impl std::fmt::Display for JdbcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.message)
    }
}

impl std::error::Error for JdbcError {}

fn fail(e: DbError) -> anyhow::Error {
    anyhow::Error::new(JdbcError(e))
}

fn text(v: &Value) -> Option<String> {
    v.as_str().map(str::to_string)
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn strings(v: &Value) -> Vec<String> {
    list(v).iter().filter_map(text).collect()
}

/// Commands that make the session behave as the grid expects.
fn preparation(d: Dialect) -> &'static [&'static str] {
    match d {
        // Dates shown in the grid read back when they are edited.
        Dialect::Oracle => &[
            "ALTER SESSION SET NLS_DATE_FORMAT = 'YYYY-MM-DD HH24:MI:SS' NLS_TIMESTAMP_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF' NLS_TIMESTAMP_TZ_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF TZR' NLS_NUMERIC_CHARACTERS = '.,'",
        ],
        _ => &[],
    }
}

impl Inner {
    async fn open(&self, id: i64) -> Result<Value> {
        open(&self.bridge, &self.launch, id).await
    }
}

async fn open(bridge: &Bridge, l: &Launch, id: i64) -> Result<Value> {
    let jars: Vec<String> = l.jars.iter().map(|p| p.display().to_string()).collect();
    let info = bridge
        .call(
            "open",
            id,
            json!({ "jars": jars, "class": l.class, "url": l.url, "properties": l.properties, "kerberos": l.kerberos, "readOnly": l.read_only }),
        )
        .await
        .map_err(fail)?;
    for sql in preparation(l.dialect) {
        // Dameng and others that resemble Oracle don't know all of it.
        let _ = bridge
            .call(
                "run",
                id,
                json!({ "sql": sql, "skip": 0, "limit": 0, "batch": 1 }),
            )
            .await;
    }
    Ok(info)
}

impl Pool {
    pub async fn connect(launch: Launch) -> Result<Self> {
        let bridge = Bridge::start(&launch.java, &launch.folder)?;
        let info = open(&bridge, &launch, TREE).await?;
        Ok(Pool(Arc::new(Inner {
            bridge,
            launch,
            info,
            next: AtomicI64::new(TREE + 1),
        })))
    }

    pub fn dialect(&self) -> Dialect {
        self.0.launch.dialect
    }

    pub fn product(&self) -> &str {
        &self.0.launch.product
    }

    pub async fn close(&self) {
        // The process ends when the last session lets go of it.
        self.0.bridge.tell("close", TREE);
    }

    pub async fn session(&self) -> Result<Session> {
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        self.0.open(id).await?;
        Ok(Session {
            inner: self.0.clone(),
            id,
        })
    }

    pub async fn server_info(&self) -> Result<ServerInfo> {
        let i = &self.0.info;
        let product = text(&i["product"]).unwrap_or_default();
        let version = text(&i["version"]).unwrap_or_default();
        // Oracle's version has several lines, and may repeat the name.
        let version = version.lines().next().unwrap_or("").trim().to_string();
        Ok(ServerInfo {
            dialect: self.dialect(),
            version: if version.to_lowercase().contains(&product.to_lowercase()) {
                version
            } else {
                format!("{product} {version}")
            },
            // The schema new tabs start in.
            database: text(&i["schema"])
                .filter(|s| !s.is_empty())
                .or_else(|| text(&i["catalog"]))
                .unwrap_or_default(),
            user: text(&i["user"]).unwrap_or_default(),
        })
    }

    pub async fn cancel(&self, session: i64) -> Result<()> {
        self.0
            .bridge
            .call("cancel", session, json!({}))
            .await
            .map_err(fail)?;
        Ok(())
    }

    async fn ask(&self, op: &str, args: Value) -> Result<Value> {
        self.0.bridge.call(op, TREE, args).await.map_err(fail)
    }

    /// Runs a query of Sonda's own on the session of the tree.
    async fn rows(&self, sql: &str) -> Result<Vec<Vec<Value>>> {
        let mut rs = ResultSet::empty(sql);
        run(&self.0.bridge, TREE, sql, 1_000_000, &mut rs)
            .await
            .map_err(fail)?;
        Ok(rs.rows)
    }

    pub async fn schemas(&self) -> Result<Vec<SchemaInfo>> {
        let names = match catalog::schemas(self).await {
            Some(names) => names,
            None => strings(&self.ask("schemas", json!({})).await?),
        };
        let maintained = catalog::system_schemas(self).await;
        Ok(names
            .into_iter()
            .map(|name| SchemaInfo {
                system: catalog::is_system(self.dialect(), &name, &maintained),
                name,
                comment: None,
            })
            .collect())
    }

    pub async fn objects(&self, schema: &str) -> Result<Vec<ObjectInfo>> {
        if self.dialect() == Dialect::Postgres {
            return pg_catalog::objects(self, schema).await;
        }
        if let Some(list) = catalog::objects(self, schema).await {
            return Ok(list);
        }
        let found = self.ask("objects", json!({ "schema": schema })).await?;
        let mut out: Vec<ObjectInfo> = list(&found)
            .iter()
            .map(|o| ObjectInfo {
                name: text(&o[0]).unwrap_or_default(),
                kind: text(&o[1]).unwrap_or_default(),
                comment: text(&o[2]),
                detail: text(&o[3]),
                row_estimate: None,
            })
            .collect();
        for (name, kind, comment) in extras::list(self, schema).await {
            if !out.iter().any(|o| o.name == name && o.kind == kind) {
                out.push(ObjectInfo {
                    name,
                    kind,
                    comment,
                    detail: None,
                    row_estimate: None,
                });
            }
        }
        Ok(out)
    }

    pub async fn table_details(&self, schema: &str, name: &str) -> Result<TableDetails> {
        if self.dialect() == Dialect::Postgres {
            return pg_catalog::details(self, schema, name).await;
        }
        if let Some(code) = catalog::code(self, schema, name).await {
            return Ok(code);
        }
        let t = self
            .ask("table", json!({ "schema": schema, "name": name }))
            .await?;
        if t.is_null() {
            // Not a table: the code of a routine, when the database shows it.
            return catalog::routine(self, schema, name).await.ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!("Objeto {name} não encontrado", "Object {name} not found")
                )
            });
        }
        let mut out = details(schema, name, &t);
        catalog::finish(self, &mut out).await;
        if out.ddl.is_none() {
            out.ddl = Some(jdbc_table_ddl(&out, self.dialect()));
        }
        Ok(out)
    }

    pub async fn completion(&self, schema: &str) -> Result<Vec<(String, Vec<String>)>> {
        let pairs = self.ask("completion", json!({ "schema": schema })).await?;
        Ok(group_columns(list(&pairs).iter().map(|p| {
            (
                text(&p[0]).unwrap_or_default(),
                text(&p[1]).unwrap_or_default(),
            )
        })))
    }
}

impl pg_catalog::Ask for Pool {
    async fn ask(&self, sql: &str) -> Result<Vec<Vec<Value>>> {
        self.rows(sql).await
    }
}

/// What the driver told about a table, in Sonda's terms.
fn details(schema: &str, name: &str, t: &Value) -> TableDetails {
    let primary = strings(&t["primary"][1]);
    let mut out = TableDetails {
        schema: schema.into(),
        name: name.into(),
        kind: text(&t["kind"]).unwrap_or_else(|| "table".into()),
        comment: text(&t["comment"]).filter(|c| !c.trim().is_empty()),
        ..Default::default()
    };
    for (i, c) in list(&t["columns"]).iter().enumerate() {
        let column = text(&c[0]).unwrap_or_default();
        out.columns.push(ColumnMeta {
            position: i as i64 + 1,
            data_type: text(&c[1]).unwrap_or_default(),
            nullable: c[2].as_bool().unwrap_or(true),
            // Oracle keeps the spaces typed after the default.
            default: text(&c[3])
                .map(|d| d.trim().to_string())
                .filter(|d| !d.is_empty()),
            comment: text(&c[4]),
            extra: text(&c[5]),
            primary_key: primary.contains(&column),
            name: column,
        });
    }
    let key = text(&t["primary"][0]).filter(|k| !k.is_empty());
    if !primary.is_empty() {
        out.constraints.push(ConstraintMeta {
            name: key.clone().unwrap_or_else(|| "PRIMARY KEY".into()),
            kind: "primary".into(),
            columns: primary.clone(),
            ..Default::default()
        });
    }
    let mut own_primary = false;
    for i in list(&t["indexes"]) {
        let iname = text(&i["name"]).unwrap_or_default();
        let columns = strings(&i["columns"]);
        let unique = i["unique"].as_bool().unwrap_or(false);
        // The key's index has its name, or at least its columns.
        let is_key = !own_primary
            && !primary.is_empty()
            && (key.as_deref() == Some(&iname) || (unique && columns == primary));
        own_primary |= is_key;
        out.indexes.push(IndexMeta {
            primary: is_key,
            name: iname,
            columns,
            unique,
            method: None,
            definition: None,
        });
    }
    for f in list(&t["foreign"]) {
        out.constraints.push(ConstraintMeta {
            name: text(&f["name"]).unwrap_or_default(),
            kind: "foreign".into(),
            columns: strings(&f["columns"]),
            ref_schema: text(&f["schema"]),
            ref_table: text(&f["table"]),
            ref_columns: strings(&f["targets"]),
            on_update: text(&f["update"]),
            on_delete: text(&f["delete"]),
            definition: None,
        });
    }
    out
}

fn columns(v: &Value) -> Vec<ColumnInfo> {
    list(v)
        .iter()
        .map(|c| ColumnInfo {
            name: text(&c[0]).unwrap_or_default(),
            type_name: text(&c[1]).unwrap_or_default(),
            kind: serde_json::from_value(c[2].clone()).unwrap_or(ValueKind::Text),
        })
        .collect()
}

fn rows(mut v: Value) -> Vec<Vec<Value>> {
    let Value::Array(list) = v["rows"].take() else {
        return vec![];
    };
    list.into_iter()
        .map(|r| match r {
            Value::Array(cells) => cells,
            other => vec![other],
        })
        .collect()
}

async fn run(
    bridge: &Bridge,
    session: i64,
    sql: &str,
    limit: usize,
    rs: &mut ResultSet,
) -> Result<(), DbError> {
    let args = json!({ "sql": sql, "skip": rs.offset, "limit": limit, "batch": BATCH });
    let page = bridge.call("run", session, args).await?;
    let mut again = read(bridge, session, page, rs).await?;
    while again && rs.others.len() < 50 {
        let page = bridge
            .call("result", session, json!({ "limit": limit, "batch": BATCH }))
            .await?;
        if page.get("columns").is_none() && page["affected"].is_null() {
            rs.messages.extend(strings(&page["messages"]));
            break;
        }
        let mut other = ResultSet {
            start: rs.start,
            end: rs.end,
            ..ResultSet::empty(&rs.statement)
        };
        again = read(bridge, session, page, &mut other).await?;
        rs.others.push(other);
    }
    Ok(())
}

/// Reads one result, page by page; says whether the statement may have others.
async fn read(
    bridge: &Bridge,
    session: i64,
    mut page: Value,
    rs: &mut ResultSet,
) -> Result<bool, DbError> {
    rs.messages = strings(&page["messages"]);
    if page.get("columns").is_none() {
        rs.rows_affected = page["affected"].as_u64();
        return Ok(page["again"].as_bool().unwrap_or(false));
    }
    rs.is_query = true;
    rs.columns = columns(&page["columns"]);
    loop {
        let more = page["more"].as_bool().unwrap_or(false);
        let again = page["again"].as_bool().unwrap_or(false);
        rs.truncated = page["truncated"].as_bool().unwrap_or(false);
        rs.rows.extend(rows(page));
        if !more {
            return Ok(again);
        }
        page = bridge
            .call("next", session, json!({ "batch": BATCH }))
            .await?;
    }
}

impl Session {
    /// BEGIN, COMMIT and ROLLBACK are calls in JDBC, not statements.
    async fn transaction(&self, sql: &str) -> Option<Result<(), DbError>> {
        // In Oracle a lone BEGIN is only written by Sonda: PL/SQL needs an END.
        let begins = sql
            .trim()
            .trim_end_matches(';')
            .eq_ignore_ascii_case("begin");
        let control = if begins {
            Some(true)
        } else {
            transaction_control(sql, self.inner.launch.dialect)
        };
        let op = match control? {
            true => "begin",
            false
                if sql
                    .trim_start()
                    .to_ascii_lowercase()
                    .starts_with("rollback") =>
            {
                "rollback"
            }
            false => "commit",
        };
        Some(
            self.inner
                .bridge
                .call(op, self.id, json!({}))
                .await
                .map(|_| ()),
        )
    }
}

impl DriverSession for Session {
    async fn backend_id(&mut self) -> Option<i64> {
        Some(self.id)
    }

    async fn use_schema(&mut self, schema: &str) -> bool {
        self.inner
            .bridge
            .call("use", self.id, json!({ "schema": schema }))
            .await
            .is_ok()
    }

    /// The driver itself stops at the last row and skips the first ones.
    fn pages_by_itself(&self) -> bool {
        true
    }

    async fn run(&mut self, sql: &str, limit: usize, rs: &mut ResultSet) -> Result<(), DbError> {
        if let Some(done) = self.transaction(sql).await {
            return done;
        }
        run(&self.inner.bridge, self.id, sql, limit, rs).await
    }

    async fn run_simple(&mut self, sql: &str) -> Result<()> {
        if let Some(done) = self.transaction(sql).await {
            return done.map_err(fail);
        }
        let mut rs = ResultSet::empty(sql);
        run(&self.inner.bridge, self.id, sql, 0, &mut rs)
            .await
            .map_err(fail)
    }

    async fn export(&mut self, sql: &str, sink: &mut dyn RowSink) -> Result<u64> {
        let bridge = &self.inner.bridge;
        let args = json!({ "sql": sql, "skip": 0, "limit": -1, "batch": BATCH });
        let mut page = bridge.call("run", self.id, args).await.map_err(fail)?;
        if page.get("columns").is_none() {
            return Ok(0);
        }
        sink.header(&columns(&page["columns"]))?;
        let mut n = 0;
        loop {
            let more = page["more"].as_bool().unwrap_or(false);
            for row in rows(page) {
                if let Err(e) = sink.row(&row) {
                    bridge.tell("stop", self.id);
                    return Err(e);
                }
                n += 1;
            }
            if !more {
                return Ok(n);
            }
            page = bridge
                .call("next", self.id, json!({ "batch": BATCH }))
                .await
                .map_err(fail)?;
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.inner.bridge.tell("close", self.id);
    }
}

/// The driver classes inside JARs, for a driver the user is adding.
pub async fn classes(java: &str, folder: &std::path::Path, jars: &[String]) -> Result<Vec<String>> {
    let bridge = Bridge::start(java, folder)?;
    let found = bridge
        .call("classes", 0, json!({ "jars": jars }))
        .await
        .map_err(fail)?;
    Ok(strings(&found))
}

/// The settings a driver accepts.
pub async fn properties(
    java: &str,
    folder: &std::path::Path,
    jars: &[PathBuf],
    class: &str,
    url: &str,
) -> Result<Value> {
    let bridge = Bridge::start(java, folder)?;
    let jars: Vec<String> = jars.iter().map(|p| p.display().to_string()).collect();
    bridge
        .call(
            "properties",
            0,
            json!({ "jars": jars, "class": class, "url": url }),
        )
        .await
        .map_err(fail)
}
