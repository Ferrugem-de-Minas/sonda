//! Importing CSV into a table and copying tables between connections.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::application::ports::{Database, RowSink};
use crate::domain::csv::*;
use crate::domain::design::{ColumnDesign, TableDesign};
use crate::domain::model::{ColumnInfo, DbError};
use crate::domain::sql::quote::{qualified, quote_ident};
use crate::domain::sql::split::Dialect;
use crate::domain::transfer::*;

// ------------------------------------------------------------ running

fn db_error(message: impl Into<String>) -> DbError {
    DbError {
        message: message.into(),
        ..Default::default()
    }
}

/// Whether a failure can undo the rows already written. MySQL undoes rows
/// but not a `CREATE TABLE`.
fn undoes_rows(d: Dialect) -> bool {
    !matches!(d, Dialect::Clickhouse | Dialect::Hive)
}

fn undoes_ddl(d: Dialect) -> bool {
    matches!(d, Dialect::Postgres | Dialect::Sqlite | Dialect::Sqlserver)
}

fn empty_table(table: &str, d: Dialect) -> String {
    match d {
        Dialect::Clickhouse | Dialect::Hive => format!("TRUNCATE TABLE {table}"),
        _ => format!("DELETE FROM {table}"),
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ImportColumn {
    /// Position of the column in the file.
    pub source: usize,
    /// Column of the table that receives it.
    pub target: String,
    /// Type for a new table.
    pub sql_type: Option<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ImportArg {
    pub id: String,
    pub schema: String,
    pub table: String,
    /// Make the table first.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub create: bool,
    /// Remove the table's rows first.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub replace: bool,
    pub text: String,
    #[serde(default)]
    #[ts(as = "Option<CsvOptions>", optional)]
    pub options: CsvOptions,
    pub columns: Vec<ImportColumn>,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, TS, Default)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct TransferResult {
    /// What runs (or ran), the data `INSERT`s shown by their first one.
    pub statements: Vec<String>,
    pub rows: u64,
    pub created: bool,
    pub error: Option<DbError>,
    /// Data rows (1-based, header not counted) of the batch that failed.
    pub failed_rows: Option<(usize, usize)>,
    /// The rows written before the error stay (ClickHouse).
    pub partial: bool,
    pub note: Option<String>,
}

/// Imports CSV text into a table, new or existing.
pub async fn import_csv(pool: &dyn Database, a: &ImportArg) -> Result<TransferResult> {
    let d = pool.dialect();
    let mut out = TransferResult::default();
    let (_, names, rows) = match parse_csv(&a.text, &a.options) {
        Ok(p) => p,
        Err(e) => {
            out.error = Some(db_error(e));
            return Ok(out);
        }
    };
    if a.columns.is_empty() {
        out.error = Some(db_error(crate::i18n::tr(
            "Escolha ao menos uma coluna para importar.",
            "Choose at least one column to import.",
        )));
        return Ok(out);
    }
    if let Some(c) = a.columns.iter().find(|c| c.source >= names.len()) {
        out.error = Some(db_error(crate::trf!(
            "O arquivo não tem a coluna {}.",
            "The file doesn't have the column {}.",
            c.source + 1
        )));
        return Ok(out);
    }
    let table = qualified(&a.schema, &a.table, d);
    let targets: Vec<String> = a.columns.iter().map(|c| c.target.clone()).collect();
    let (ddl, families) = if a.create {
        let design = TableDesign {
            schema: a.schema.clone(),
            name: a.table.clone(),
            columns: a
                .columns
                .iter()
                .map(|c| ColumnDesign {
                    name: c.target.clone(),
                    data_type: c
                        .sql_type
                        .clone()
                        .unwrap_or_else(|| sql_type(GuessedType::Text, 1, 0, 0, d)),
                    nullable: true,
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        };
        match crate::domain::design::create(&design, pool.target()) {
            Ok(p) => (
                p.all(),
                design
                    .columns
                    .iter()
                    .map(|c| family(&c.data_type))
                    .collect::<Vec<_>>(),
            ),
            Err(e) => {
                out.error = Some(db_error(e));
                return Ok(out);
            }
        }
    } else {
        let t = pool.table_details(&a.schema, &a.table).await?;
        let mut fams = vec![];
        for name in &targets {
            match t.columns.iter().find(|c| &c.name == name) {
                Some(c) => fams.push(family(&c.data_type)),
                None => {
                    out.error = Some(db_error(crate::trf!(
                        "A tabela {} não tem a coluna {name}.",
                        "The table {} doesn't have the column {name}.",
                        a.table
                    )));
                    return Ok(out);
                }
            }
        }
        (vec![], fams)
    };
    let values: Vec<Vec<Value>> = rows
        .into_iter()
        .map(|mut r| {
            a.columns
                .iter()
                .map(|c| r[c.source].take().map(Value::String).unwrap_or(Value::Null))
                .collect()
        })
        .collect();
    run_writes(
        pool, &table, &targets, families, ddl, a.replace, a.create, a.dry_run, values, &mut out,
    )
    .await?;
    Ok(out)
}

/// Whether the server takes a single row in each INSERT.
pub(super) async fn one_by_one(pool: &dyn Database) -> bool {
    pool.dialect().over_jdbc()
        && pool
            .server_info()
            .await
            .is_ok_and(|i| single_row_insert(&i.version))
}

/// Runs the table's DDL, empties it if asked, and writes `rows` in batches,
/// in one transaction where the database has them.
#[allow(clippy::too_many_arguments)]
async fn run_writes(
    pool: &dyn Database,
    table: &str,
    columns: &[String],
    families: Vec<Family>,
    ddl: Vec<String>,
    replace: bool,
    created: bool,
    dry_run: bool,
    rows: Vec<Vec<Value>>,
    out: &mut TransferResult,
) -> Result<()> {
    let d = pool.dialect();
    let single = one_by_one(pool).await;
    let mut batcher = Batcher::new(insert_head(table, columns, d), families, d, single);
    out.statements = ddl.clone();
    if replace && !created {
        out.statements.push(empty_table(table, d));
    }
    if dry_run {
        if let Some(first) = rows.first() {
            let mut b = Batcher::new(
                insert_head(table, columns, d),
                batcher.families.clone(),
                d,
                single,
            );
            b.push(first);
            if let Some((sql, _)) = b.flush() {
                out.statements.push(sql);
            }
        }
        return Ok(());
    }
    let mut conn = pool.acquire().await?;
    let undo_ddl = undoes_ddl(d);
    let undo_rows = undoes_rows(d);
    let mut done = 0usize;
    let result: Result<(), (DbError, Option<(usize, usize)>)> = async {
        if !undo_ddl {
            for sql in &ddl {
                conn.run_statement(sql).await.map_err(|e| (e, None))?;
            }
            out.created = created;
        }
        if undo_rows {
            conn.run_simple(crate::domain::edit::begin(d))
                .await
                .map_err(|e| (db_error(format!("{e:#}")), None))?;
        }
        if undo_ddl {
            for sql in &ddl {
                conn.run_statement(sql).await.map_err(|e| (e, None))?;
            }
        }
        if replace && !created {
            conn.run_statement(&empty_table(table, d))
                .await
                .map_err(|e| (e, None))?;
        }
        if let Some(sql) = identity_insert(table, columns, d, true) {
            conn.run_statement(&sql).await.map_err(|e| (e, None))?;
        }
        for row in &rows {
            if let Some((sql, n)) = batcher.push(row) {
                conn.run_statement(&sql)
                    .await
                    .map_err(|e| (e, Some((done + 1, done + n))))?;
                done += n;
            }
        }
        if let Some((sql, n)) = batcher.flush() {
            conn.run_statement(&sql)
                .await
                .map_err(|e| (e, Some((done + 1, done + n))))?;
            done += n;
        }
        Ok(())
    }
    .await;
    if let Some(sql) = identity_insert(table, columns, d, false) {
        let _ = conn.run_statement(&sql).await;
    }
    match result {
        Ok(()) => {
            if undo_rows {
                if let Err(e) = conn.run_simple("COMMIT").await {
                    conn.close_on_drop();
                    out.error = Some(db_error(format!("{e:#}")));
                    return Ok(());
                }
            }
            out.rows = done as u64;
            out.created = created;
        }
        Err((e, failed)) => {
            out.error = Some(e);
            out.failed_rows = failed;
            if undo_rows && conn.run_simple("ROLLBACK").await.is_err() {
                conn.close_on_drop();
            }
            if undo_rows {
                out.rows = 0;
            } else {
                out.rows = done as u64;
                out.partial = done > 0;
            }
            // A table this run made, and that the rollback didn't remove.
            if created && !undo_ddl && out.created {
                let _ = conn.run_statement(&format!("DROP TABLE {table}")).await;
                out.created = false;
                out.partial = false;
                out.rows = 0;
            }
            if undo_ddl {
                out.created = false;
            }
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, Default)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum CopyMode {
    /// Make the table on the target.
    #[default]
    Create,
    /// Add the rows to the table that is there.
    Append,
    /// Empty the table that is there, then add the rows.
    Replace,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CopyArg {
    pub source_id: String,
    pub source_schema: String,
    pub tables: Vec<String>,
    pub target_id: String,
    pub target_schema: String,
    #[serde(default)]
    #[ts(as = "Option<CopyMode>", optional)]
    pub mode: CopyMode,
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CopyTableResult {
    pub table: String,
    pub result: TransferResult,
}

enum Tx {
    Bounded(tokio::sync::mpsc::Sender<(String, usize)>),
    Unbounded(tokio::sync::mpsc::UnboundedSender<(String, usize)>),
}

/// Turns the rows of the source's export into `INSERT`s for a task that
/// runs them on the target, so a big table never sits in memory.
struct CopySink {
    batcher: Batcher,
    tx: Tx,
}

impl CopySink {
    fn send(&mut self, item: (String, usize)) -> Result<()> {
        let ok = match &self.tx {
            // The export calls the sink from inside the runtime; waiting
            // for room in the channel must not stall the task running the
            // inserts, which lives on another thread.
            Tx::Bounded(tx) => tokio::task::block_in_place(|| tx.blocking_send(item)).is_ok(),
            Tx::Unbounded(tx) => tx.send(item).is_ok(),
        };
        if ok {
            Ok(())
        } else {
            Err(anyhow!(
                "{}",
                crate::trf!("cópia interrompida", "copy interrupted")
            ))
        }
    }
}

impl RowSink for CopySink {
    fn header(&mut self, _columns: &[ColumnInfo]) -> Result<()> {
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        if let Some(b) = self.batcher.push(cells) {
            self.send(b)?;
        }
        Ok(())
    }
}

/// Copies one table between two open connections.
pub async fn copy_table(
    src: &dyn Database,
    dst: &dyn Database,
    a: &CopyArg,
    name: &str,
) -> TransferResult {
    let mut out = TransferResult::default();
    if let Err(e) = copy_table_inner(src, dst, a, name, &mut out).await {
        out.error = Some(db_error(format!("{e:#}")));
    }
    out
}

async fn copy_table_inner(
    src: &dyn Database,
    dst: &dyn Database,
    a: &CopyArg,
    name: &str,
    out: &mut TransferResult,
) -> Result<()> {
    let (from, to) = (src.dialect(), dst.dialect());
    let details = src.table_details(&a.source_schema, name).await?;
    let target = qualified(&a.target_schema, name, to);
    let (ddl, columns, families) = if a.mode == CopyMode::Create {
        let taken = dst
            .objects(&a.target_schema)
            .await
            .ok()
            .is_some_and(|list| {
                list.iter().any(|o| {
                    o.name.eq_ignore_ascii_case(name)
                        && !matches!(
                            o.kind.as_str(),
                            "function"
                                | "procedure"
                                | "sequence"
                                | "trigger"
                                | "event"
                                | "extension"
                        )
                })
            });
        if taken {
            return Err(anyhow!(
                "{}", crate::trf!("Já existe {name} em {} no destino. Escolha adicionar ou substituir as linhas, ou desmarque essa tabela.", "{name} already exists in {} at the target. Choose to add or replace the rows, or uncheck this table.",
                a.target_schema
            )));
        }
        let design = copy_design(&details, from, &a.target_schema, name, to);
        let plan = crate::domain::design::create(&design, dst.target()).map_err(|e| anyhow!(e))?;
        let cols: Vec<String> = design.columns.iter().map(|c| c.name.clone()).collect();
        let fams = design
            .columns
            .iter()
            .map(|c| family(&c.data_type))
            .collect();
        (plan.all(), cols, fams)
    } else {
        let t = dst.table_details(&a.target_schema, name).await.map_err(|e| {
            anyhow!("{}", crate::trf!("A tabela {name} não foi encontrada no destino ({e:#}). Escolha criar a tabela.", "The table {name} was not found at the target ({e:#}). Choose to create the table."))
        })?;
        let mut cols = vec![];
        let mut fams = vec![];
        for c in &details.columns {
            if let Some(tc) = t
                .columns
                .iter()
                .find(|x| x.name.eq_ignore_ascii_case(&c.name))
            {
                cols.push(tc.name.clone());
                fams.push(family(&tc.data_type));
            }
        }
        if cols.is_empty() {
            return Err(anyhow!(
                "{}",
                crate::trf!(
                    "Nenhuma coluna de {name} existe na tabela de destino.",
                    "None of the columns of {name} exist in the target table."
                )
            ));
        }
        (vec![], cols, fams)
    };
    let skipped: Vec<&str> = details
        .columns
        .iter()
        .filter(|c| !columns.iter().any(|x| x.eq_ignore_ascii_case(&c.name)))
        .map(|c| c.name.as_str())
        .collect();
    let mut notes = vec![];
    if !skipped.is_empty() {
        notes.push(crate::trf!(
            "Ficam de fora as colunas que o destino não tem: {}.",
            "Columns the target doesn't have are left out: {}.",
            skipped.join(", ")
        ));
    }
    let has_fk = details.constraints.iter().any(|c| c.kind == "foreign");
    if a.mode == CopyMode::Create && has_fk {
        notes.push(
            crate::i18n::tr(
                "As chaves estrangeiras não são copiadas.",
                "Foreign keys are not copied.",
            )
            .into(),
        );
    }
    out.note = (!notes.is_empty()).then(|| notes.join(" "));
    // Same order as the target columns.
    let select_cols: Vec<String> = columns
        .iter()
        .map(|t| {
            let c = details
                .columns
                .iter()
                .find(|c| c.name.eq_ignore_ascii_case(t))
                .expect("matched above");
            quote_ident(&c.name, from)
        })
        .collect();
    let select = format!(
        "SELECT {} FROM {}",
        select_cols.join(", "),
        qualified(&a.source_schema, name, from)
    );
    let replace = a.mode == CopyMode::Replace;
    if a.dry_run {
        out.statements = ddl;
        if replace {
            out.statements.push(empty_table(&target, to));
        }
        let head = insert_head(&target, &columns, to);
        out.statements.push(crate::trf!(
            "{head}…\n-- as linhas de: {select}{}",
            "{head}…\n-- the rows from: {select}{}",
            details
                .row_estimate
                .map(|n| crate::trf!(" (cerca de {n} linhas)", " (about {n} rows)"))
                .unwrap_or_default()
        ));
        return Ok(());
    }
    run_copy(
        src,
        dst,
        &target,
        &columns,
        families,
        ddl,
        replace,
        a.mode == CopyMode::Create,
        &select,
        out,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_copy(
    src: &dyn Database,
    dst: &dyn Database,
    table: &str,
    columns: &[String],
    families: Vec<Family>,
    ddl: Vec<String>,
    replace: bool,
    created: bool,
    select: &str,
    out: &mut TransferResult,
) -> Result<()> {
    let d = dst.dialect();
    let single = one_by_one(dst).await;
    out.statements = ddl.clone();
    if replace {
        out.statements.push(empty_table(table, d));
    }
    let mut conn = dst.acquire().await?;
    let (undo_ddl, undo_rows) = (undoes_ddl(d), undoes_rows(d));
    // Everything before the rows.
    let prep: Result<(), DbError> = async {
        if !undo_ddl {
            for sql in &ddl {
                conn.run_statement(sql).await?;
            }
            out.created = created;
        }
        if undo_rows {
            conn.run_simple(crate::domain::edit::begin(d))
                .await
                .map_err(|e| db_error(format!("{e:#}")))?;
        }
        if undo_ddl {
            for sql in &ddl {
                conn.run_statement(sql).await?;
            }
        }
        if replace {
            conn.run_statement(&empty_table(table, d)).await?;
        }
        if let Some(sql) = identity_insert(table, columns, d, true) {
            conn.run_statement(&sql).await?;
        }
        Ok(())
    }
    .await;
    let multi = tokio::runtime::Handle::current().runtime_flavor()
        == tokio::runtime::RuntimeFlavor::MultiThread;
    let (tx, mut rx_b, mut rx_u) = if multi {
        let (tx, rx) = tokio::sync::mpsc::channel(4);
        (Tx::Bounded(tx), Some(rx), None)
    } else {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (Tx::Unbounded(tx), None, Some(rx))
    };
    let mut result: Result<(), (DbError, Option<(usize, usize)>)> = prep.map_err(|e| (e, None));
    if result.is_ok() {
        // The task runs the inserts while this one reads the source.
        let writer = tokio::spawn(async move {
            let mut done = 0usize;
            loop {
                let next = match (&mut rx_b, &mut rx_u) {
                    (Some(rx), _) => rx.recv().await,
                    (_, Some(rx)) => rx.recv().await,
                    _ => None,
                };
                let Some((sql, n)) = next else { break };
                if let Err(e) = conn.run_statement(&sql).await {
                    return (conn, done, Err((e, Some((done + 1, done + n)))));
                }
                done += n;
            }
            (conn, done, Ok(()))
        });
        let mut sink = CopySink {
            batcher: Batcher::new(insert_head(table, columns, d), families, d, single),
            tx,
        };
        let read: Result<()> = async {
            let mut sconn = src.acquire().await?;
            sconn.export(select, &mut sink).await?;
            if let Some(b) = sink.batcher.flush() {
                sink.send(b)?;
            }
            Ok(())
        }
        .await;
        drop(sink);
        let (c, done, written) = writer.await.map_err(|e| anyhow!("{e}"))?;
        conn = c;
        out.rows = done as u64;
        result = match (written, read) {
            (Err(e), _) => Err(e),
            (Ok(()), Err(e)) => Err((
                db_error(crate::trf!(
                    "Erro ao ler a origem: {e:#}",
                    "Error reading the source: {e:#}"
                )),
                None,
            )),
            (Ok(()), Ok(())) => Ok(()),
        };
    } else {
        // The writer never started; get the connection back for cleanup.
        drop(tx);
    }
    if let Some(sql) = identity_insert(table, columns, d, false) {
        let _ = conn.run_statement(&sql).await;
    }
    match result {
        Ok(()) => {
            if undo_rows {
                if let Err(e) = conn.run_simple("COMMIT").await {
                    conn.close_on_drop();
                    out.error = Some(db_error(format!("{e:#}")));
                    out.rows = 0;
                    return Ok(());
                }
            }
            out.created = created;
        }
        Err((e, failed)) => {
            out.error = Some(e);
            out.failed_rows = failed;
            if undo_rows {
                if conn.run_simple("ROLLBACK").await.is_err() {
                    conn.close_on_drop();
                }
                out.rows = 0;
            } else {
                out.partial = out.rows > 0;
            }
            if undo_ddl {
                out.created = false;
            } else if created && out.created {
                let _ = conn.run_statement(&format!("DROP TABLE {table}")).await;
                out.created = false;
                out.partial = false;
                out.rows = 0;
            }
        }
    }
    Ok(())
}
