//! Comparing two schemas, or the rows of one table in two places (DBeaver:
//! Compare/Migrate). The result lists what differs and, where it can, the
//! SQL that makes the target match the source. Nothing is applied here: the
//! script goes to the editor for the person to read and run.

use std::collections::{HashMap, HashSet};

use anyhow::{anyhow, Result};
use futures::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::application::ports::{Database, RowSink};
use crate::domain::design::{self, TableDesign};
use crate::domain::model::{ColumnInfo, TableDetails, ValueKind};
use crate::domain::sql::literal::literal;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

const TABLE_KINDS: [&str; 2] = ["table", "partitioned"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum DiffStatus {
    OnlySource,
    OnlyTarget,
    Changed,
    Same,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct TableDiff {
    pub name: String,
    pub status: DiffStatus,
    /// What differs, in words.
    pub changes: Vec<String>,
    /// SQL that makes the target table match the source.
    pub statements: Vec<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct SchemaDiff {
    pub tables: Vec<TableDiff>,
    /// Both sides are the same kind of database, so SQL can be written.
    pub same_dialect: bool,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct CompareArg {
    pub source_id: String,
    pub source_schema: String,
    pub target_id: String,
    pub target_schema: String,
    /// For a data comparison: the table, and an optional WHERE.
    pub table: Option<String>,
    pub filter: Option<String>,
}

fn norm_type(t: &str) -> String {
    let t = t.to_lowercase().replace(' ', "");
    // Synonyms that read differently but are the same type.
    match t.as_str() {
        "int" | "int4" | "integer" => "integer".into(),
        "int8" | "bigint" => "bigint".into(),
        "int2" | "smallint" => "smallint".into(),
        "bool" | "boolean" => "boolean".into(),
        "float8" | "doubleprecision" | "double" => "double".into(),
        "float4" | "real" => "real".into(),
        "varchar" | "charactervarying" => "varchar".into(),
        _ => t
            .replace("charactervarying", "varchar")
            .replace("timestampwithtimezone", "timestamptz")
            .replace("timestampwithouttimezone", "timestamp"),
    }
}

fn norm_default(d: &Option<String>) -> String {
    d.as_deref().unwrap_or("").trim().to_lowercase()
}

/// The words for what differs between two versions of a table.
fn describe(src: &TableDesign, dst: &TableDesign, types: bool) -> Vec<String> {
    let mut out = vec![];
    let dcols: HashMap<&str, _> = dst.columns.iter().map(|c| (c.name.as_str(), c)).collect();
    let scols: HashSet<&str> = src.columns.iter().map(|c| c.name.as_str()).collect();
    for c in &src.columns {
        match dcols.get(c.name.as_str()) {
            None => out.push(crate::trf!(
                "coluna {} ({}) falta no destino",
                "column {} ({}) is missing at the target",
                c.name,
                c.data_type
            )),
            Some(d) => {
                if types && norm_type(&c.data_type) != norm_type(&d.data_type) {
                    out.push(crate::trf!(
                        "coluna {}: tipo {} na origem, {} no destino",
                        "column {}: type {} at the source, {} at the target",
                        c.name,
                        c.data_type,
                        d.data_type
                    ));
                }
                if c.nullable != d.nullable {
                    out.push(crate::trf!(
                        "coluna {}: {} na origem, {} no destino",
                        "column {}: {} at the source, {} at the target",
                        c.name,
                        if c.nullable {
                            crate::i18n::tr("aceita NULL", "accepts NULL")
                        } else {
                            "NOT NULL"
                        },
                        if d.nullable {
                            crate::i18n::tr("aceita NULL", "accepts NULL")
                        } else {
                            "NOT NULL"
                        }
                    ));
                }
                if types && norm_default(&c.default) != norm_default(&d.default) {
                    out.push(crate::trf!(
                        "coluna {}: padrão {} na origem, {} no destino",
                        "column {}: default {} at the source, {} at the target",
                        c.name,
                        c.default
                            .as_deref()
                            .unwrap_or(crate::i18n::tr("nenhum", "none")),
                        d.default
                            .as_deref()
                            .unwrap_or(crate::i18n::tr("nenhum", "none"))
                    ));
                }
            }
        }
    }
    for c in &dst.columns {
        if !scols.contains(c.name.as_str()) {
            out.push(crate::trf!(
                "coluna {} só existe no destino",
                "column {} exists only at the target",
                c.name
            ));
        }
    }
    if src.primary_key != dst.primary_key {
        out.push(crate::trf!(
            "chave primária ({}) na origem, ({}) no destino",
            "primary key ({}) at the source, ({}) at the target",
            src.primary_key.join(", "),
            dst.primary_key.join(", ")
        ));
    }
    let idx = |t: &TableDesign| -> HashSet<String> {
        t.indexes
            .iter()
            .map(|i| {
                format!(
                    "{}{}",
                    if i.unique {
                        crate::i18n::tr("único ", "unique ")
                    } else {
                        ""
                    },
                    i.columns.join(", ")
                )
            })
            .collect()
    };
    let (si, di) = (idx(src), idx(dst));
    for i in si.difference(&di) {
        out.push(crate::trf!(
            "índice {i} falta no destino",
            "index {i} is missing at the target"
        ));
    }
    for i in di.difference(&si) {
        out.push(crate::trf!(
            "índice {i} só existe no destino",
            "index {i} exists only at the target"
        ));
    }
    let fk = |t: &TableDesign| -> HashSet<String> {
        t.foreign_keys
            .iter()
            .map(|f| {
                format!(
                    "({}) → {}({})",
                    f.columns.join(", "),
                    f.ref_table,
                    f.ref_columns.join(", ")
                )
            })
            .collect()
    };
    let (sf, df) = (fk(src), fk(dst));
    for f in sf.difference(&df) {
        out.push(crate::trf!(
            "chave estrangeira {f} falta no destino",
            "foreign key {f} is missing at the target"
        ));
    }
    for f in df.difference(&sf) {
        out.push(crate::trf!(
            "chave estrangeira {f} só existe no destino",
            "foreign key {f} exists only at the target"
        ));
    }
    out
}

/// The source design rewritten to change the target table in place: things
/// with the same name keep it, so the plan alters instead of re-creating.
fn desired(
    src: &TableDesign,
    dst: &TableDesign,
    src_schema: &str,
    dst_schema: &str,
) -> TableDesign {
    let mut want = src.clone();
    want.schema = dst.schema.clone();
    want.original = dst.original.clone();
    want.name = dst.name.clone();
    for c in &mut want.columns {
        c.original = dst
            .columns
            .iter()
            .find(|d| d.name == c.name)
            .and_then(|d| d.original.clone());
    }
    for i in &mut want.indexes {
        i.original = dst
            .indexes
            .iter()
            .find(|d| d.name == i.name)
            .and_then(|d| d.original.clone());
    }
    for f in &mut want.foreign_keys {
        if f.ref_schema == src_schema {
            f.ref_schema = dst_schema.to_string();
        }
        f.original = dst
            .foreign_keys
            .iter()
            .find(|d| d.name == f.name)
            .and_then(|d| d.original.clone());
    }
    want
}

async fn tables(pool: &dyn Database, schema: &str) -> Result<Vec<TableDetails>> {
    let objs = pool.objects(schema).await?;
    let names: Vec<String> = objs
        .into_iter()
        .filter(|o| TABLE_KINDS.contains(&o.kind.as_str()))
        .map(|o| o.name)
        .collect();
    let read: Vec<Result<TableDetails>> = stream::iter(names)
        .map(|n| async move { pool.table_details(schema, &n).await })
        .buffered(4)
        .collect()
        .await;
    read.into_iter().collect()
}

pub async fn schemas(src: &dyn Database, a: &CompareArg, dst: &dyn Database) -> Result<SchemaDiff> {
    let (ds, dd) = (src.dialect(), dst.dialect());
    let same_dialect = ds == dd;
    let (left, right) =
        futures::join!(tables(src, &a.source_schema), tables(dst, &a.target_schema));
    let (left, right) = (left?, right?);
    let rmap: HashMap<&str, &TableDetails> = right.iter().map(|t| (t.name.as_str(), t)).collect();
    let lnames: HashSet<&str> = left.iter().map(|t| t.name.as_str()).collect();
    let mut out = vec![];
    for t in &left {
        let sd = design::from_details(t, ds);
        match rmap.get(t.name.as_str()) {
            None => {
                let mut create = sd.clone();
                create.schema = a.target_schema.clone();
                create.original = None;
                for c in &mut create.columns {
                    c.original = None;
                }
                for i in &mut create.indexes {
                    i.original = None;
                }
                for f in &mut create.foreign_keys {
                    f.original = None;
                    if f.ref_schema == a.source_schema {
                        f.ref_schema = a.target_schema.clone();
                    }
                }
                let statements = if same_dialect {
                    design::create(&create, dd)
                        .map(|p| p.all())
                        .unwrap_or_default()
                } else {
                    vec![]
                };
                out.push(TableDiff {
                    name: t.name.clone(),
                    status: DiffStatus::OnlySource,
                    changes: vec![crate::trf!("{} colunas", "{} columns", t.columns.len())],
                    statements,
                });
            }
            Some(rt) => {
                let rd = design::from_details(rt, dd);
                let changes = describe(&sd, &rd, same_dialect);
                if changes.is_empty() {
                    out.push(TableDiff {
                        name: t.name.clone(),
                        status: DiffStatus::Same,
                        changes,
                        statements: vec![],
                    });
                    continue;
                }
                let statements = if same_dialect {
                    match design::alter(
                        rt,
                        &desired(&sd, &rd, &a.source_schema, &a.target_schema),
                        dd,
                    ) {
                        Ok(p) => p.all(),
                        Err(e) => vec![format!("-- {e}")],
                    }
                } else {
                    vec![]
                };
                out.push(TableDiff {
                    name: t.name.clone(),
                    status: DiffStatus::Changed,
                    changes,
                    statements,
                });
            }
        }
    }
    for t in &right {
        if !lnames.contains(t.name.as_str()) {
            let statements = if same_dialect {
                vec![format!(
                    "DROP TABLE {}.{}",
                    quote_ident(&a.target_schema, dd),
                    quote_ident(&t.name, dd)
                )]
            } else {
                vec![]
            };
            out.push(TableDiff {
                name: t.name.clone(),
                status: DiffStatus::OnlyTarget,
                changes: vec![crate::trf!("{} colunas", "{} columns", t.columns.len())],
                statements,
            });
        }
    }
    let order = |s: DiffStatus| match s {
        DiffStatus::Changed => 0,
        DiffStatus::OnlySource => 1,
        DiffStatus::OnlyTarget => 2,
        DiffStatus::Same => 3,
    };
    out.sort_by(|x, y| {
        order(x.status)
            .cmp(&order(y.status))
            .then_with(|| x.name.cmp(&y.name))
    });
    let mut notes = vec![];
    if !same_dialect {
        notes.push(crate::i18n::tr("Os bancos são de tipos diferentes: comparei nomes, colunas, chaves e índices, mas não os tipos, e não escrevo SQL. Para levar tabelas que faltam, use Copiar tabelas.", "The databases are of different types: I compared names, columns, keys and indexes, but not types, and I don't write SQL. To bring over missing tables, use Copy tables.").into());
    }
    notes.push(
        crate::i18n::tr(
            "Compara tabelas; views, funções e triggers ficam de fora.",
            "Compares tables; views, functions and triggers are left out.",
        )
        .into(),
    );
    Ok(SchemaDiff {
        tables: out,
        same_dialect,
        notes,
    })
}

// ------------------------------------------------------------------ data

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub enum RowStatus {
    OnlySource,
    OnlyTarget,
    Changed,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct RowDiff {
    pub status: RowStatus,
    #[ts(type = "Array<string | number | boolean | null>")]
    pub key: Vec<Value>,
    /// Columns whose values differ.
    pub columns: Vec<String>,
    #[ts(type = "Array<string | number | boolean | null> | null")]
    pub source: Option<Vec<Value>>,
    #[ts(type = "Array<string | number | boolean | null> | null")]
    pub target: Option<Vec<Value>>,
}

#[derive(Debug, Clone, Serialize, Default, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DataDiff {
    pub table: String,
    pub key: Vec<String>,
    pub columns: Vec<String>,
    #[ts(type = "number")]
    pub source_rows: u64,
    #[ts(type = "number")]
    pub target_rows: u64,
    #[ts(type = "number")]
    pub only_source: u64,
    #[ts(type = "number")]
    pub only_target: u64,
    #[ts(type = "number")]
    pub changed: u64,
    #[ts(type = "number")]
    pub same: u64,
    /// The first differences, to look at.
    pub samples: Vec<RowDiff>,
    /// INSERT, UPDATE and DELETE that make the target match.
    pub script: Option<String>,
    pub script_truncated: bool,
    /// Columns only one side has, left out of the comparison.
    pub skipped_columns: Vec<String>,
}

/// Rows kept in memory from the target, at most.
pub const MAX_ROWS: usize = 500_000;
const MAX_SAMPLES: usize = 200;
const MAX_STATEMENTS: usize = 20_000;

/// A value written the same way on both sides when it means the same.
fn canon(v: &Value, kind: &ValueKind) -> String {
    match v {
        Value::Null => "\u{0}NULL".into(),
        Value::Bool(b) => if *b { "t" } else { "f" }.into(),
        Value::Number(n) => canon_number(&n.to_string()),
        Value::String(s) => match kind {
            ValueKind::Number => canon_number(s),
            ValueKind::Bool => match s.to_ascii_lowercase().as_str() {
                "1" | "t" | "true" => "t".into(),
                "0" | "f" | "false" => "f".into(),
                _ => s.clone(),
            },
            _ => s.clone(),
        },
        other => other.to_string(),
    }
}

fn canon_number(s: &str) -> String {
    let t = s.trim();
    if let Some((i, f)) = t.split_once('.') {
        let f = f.trim_end_matches('0');
        if f.is_empty() {
            i.to_string()
        } else {
            format!("{i}.{f}")
        }
    } else {
        t.to_string()
    }
}

struct Collect {
    cols: Vec<ColumnInfo>,
    key: Vec<usize>,
    rows: HashMap<String, Vec<Value>>,
    count: u64,
}

impl RowSink for Collect {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        self.cols = columns.to_vec();
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        self.count += 1;
        if self.rows.len() >= MAX_ROWS {
            return Err(anyhow!(
                "{}", crate::trf!("O destino tem mais de {} mil linhas para comparar. Use um filtro para comparar uma parte.", "The target has more than {} thousand rows to compare. Use a filter to compare a part.",
                MAX_ROWS / 1000
            )));
        }
        let k = key_of(cells, &self.key, &self.cols);
        self.rows.insert(k, cells.to_vec());
        Ok(())
    }
}

fn key_of(cells: &[Value], key: &[usize], cols: &[ColumnInfo]) -> String {
    key.iter()
        .map(|&i| canon(&cells[i], &cols[i].kind))
        .collect::<Vec<_>>()
        .join("\u{1}")
}

/// Writes the statement that fixes one row: its status, the row, the columns that differ.
type WriteRow<'a> = dyn Fn(RowStatus, &[Value], &[usize]) -> String + Sync + 'a;

struct Compare<'a> {
    cols: Vec<ColumnInfo>,
    key: Vec<usize>,
    target: &'a mut HashMap<String, Vec<Value>>,
    out: &'a mut DataDiff,
    script: &'a mut Vec<String>,
    write: &'a WriteRow<'a>,
}

impl RowSink for Compare<'_> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        self.cols = columns.to_vec();
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        self.out.source_rows += 1;
        let k = key_of(cells, &self.key, &self.cols);
        let key: Vec<Value> = self.key.iter().map(|&i| cells[i].clone()).collect();
        match self.target.remove(&k) {
            None => {
                self.out.only_source += 1;
                if self.out.samples.len() < MAX_SAMPLES {
                    self.out.samples.push(RowDiff {
                        status: RowStatus::OnlySource,
                        key,
                        columns: vec![],
                        source: Some(cells.to_vec()),
                        target: None,
                    });
                }
                self.script
                    .push((self.write)(RowStatus::OnlySource, cells, &[]));
            }
            Some(t) => {
                let diff: Vec<usize> = (0..cells.len())
                    .filter(|&i| {
                        canon(&cells[i], &self.cols[i].kind) != canon(&t[i], &self.cols[i].kind)
                    })
                    .collect();
                if diff.is_empty() {
                    self.out.same += 1;
                } else {
                    self.out.changed += 1;
                    if self.out.samples.len() < MAX_SAMPLES {
                        self.out.samples.push(RowDiff {
                            status: RowStatus::Changed,
                            key,
                            columns: diff.iter().map(|&i| self.cols[i].name.clone()).collect(),
                            source: Some(cells.to_vec()),
                            target: Some(t.clone()),
                        });
                    }
                    self.script
                        .push((self.write)(RowStatus::Changed, cells, &diff));
                }
            }
        }
        if self.script.len() > MAX_STATEMENTS {
            self.script.truncate(MAX_STATEMENTS);
            self.out.script_truncated = true;
        }
        Ok(())
    }
}

/// Compares the rows of one table in two places, matched by the source's
/// primary key (or a unique index), on the columns both sides have.
pub async fn data(src: &dyn Database, a: &CompareArg, dst: &dyn Database) -> Result<DataDiff> {
    let table = a
        .table
        .clone()
        .ok_or_else(|| anyhow!("{}", crate::trf!("Escolha a tabela", "Choose the table")))?;
    let (ds, dd) = (src.dialect(), dst.dialect());
    let (l, r) = futures::join!(
        src.table_details(&a.source_schema, &table),
        dst.table_details(&a.target_schema, &table)
    );
    let (l, r) = (
        l?,
        r.map_err(|e| {
            anyhow!(
                "{}",
                crate::trf!(
                    "A tabela {table} não existe no destino: {e:#}",
                    "The table {table} doesn't exist at the target: {e:#}"
                )
            )
        })?,
    );
    let rnames: HashSet<&str> = r.columns.iter().map(|c| c.name.as_str()).collect();
    let lnames: HashSet<&str> = l.columns.iter().map(|c| c.name.as_str()).collect();
    let columns: Vec<String> = l
        .columns
        .iter()
        .filter(|c| rnames.contains(c.name.as_str()))
        .map(|c| c.name.clone())
        .collect();
    let mut key: Vec<String> = l
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.clone())
        .collect();
    if key.is_empty() {
        if let Some(i) = l.indexes.iter().find(|i| i.unique && !i.columns.is_empty()) {
            key = i.columns.clone();
        }
    }
    if key.is_empty() {
        return Err(anyhow!("{}", crate::trf!("{table} não tem chave primária nem índice único: não há como saber qual linha corresponde a qual.", "{table} has no primary key or unique index: there is no way to tell which row matches which.")));
    }
    if let Some(k) = key.iter().find(|k| !columns.contains(k)) {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "A coluna {k} da chave não existe no destino.",
                "The key column {k} doesn't exist at the target."
            )
        ));
    }
    let key_idx: Vec<usize> = key
        .iter()
        .map(|k| columns.iter().position(|c| c == k).unwrap())
        .collect();
    let mut skipped: Vec<String> = l
        .columns
        .iter()
        .filter(|c| !rnames.contains(c.name.as_str()))
        .map(|c| crate::trf!("{} (só na origem)", "{} (only at the source)", c.name))
        .collect();
    skipped.extend(
        r.columns
            .iter()
            .filter(|c| !lnames.contains(c.name.as_str()))
            .map(|c| crate::trf!("{} (só no destino)", "{} (only at the target)", c.name)),
    );

    let select = |d: Dialect, schema: &str| {
        let cols: Vec<String> = columns.iter().map(|c| quote_ident(c, d)).collect();
        let order: Vec<String> = key.iter().map(|c| quote_ident(c, d)).collect();
        let filter = a.filter.as_deref().map(str::trim).filter(|f| !f.is_empty());
        format!(
            "SELECT {} FROM {}.{}{} ORDER BY {}",
            cols.join(", "),
            quote_ident(schema, d),
            quote_ident(&table, d),
            filter.map(|f| format!(" WHERE {f}")).unwrap_or_default(),
            order.join(", ")
        )
    };

    let mut target = Collect {
        cols: vec![],
        key: key_idx.clone(),
        rows: HashMap::new(),
        count: 0,
    };
    {
        let mut conn = dst.acquire().await?;
        conn.export(&select(dd, &a.target_schema), &mut target)
            .await?;
    }
    let mut out = DataDiff {
        table: table.clone(),
        key: key.clone(),
        columns: columns.clone(),
        target_rows: target.count,
        skipped_columns: skipped,
        ..Default::default()
    };
    let tcols = target.cols.clone();
    let qtable = format!(
        "{}.{}",
        quote_ident(&a.target_schema, dd),
        quote_ident(&table, dd)
    );
    let qcols: Vec<String> = columns.iter().map(|c| quote_ident(c, dd)).collect();
    let lit = |v: &Value, i: usize| literal(v, tcols.get(i), dd);
    let where_key = |cells: &[Value]| -> String {
        key_idx
            .iter()
            .map(|&i| format!("{} = {}", qcols[i], lit(&cells[i], i)))
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    let write = |status: RowStatus, cells: &[Value], diff: &[usize]| -> String {
        match status {
            RowStatus::OnlySource => format!(
                "INSERT INTO {qtable} ({}) VALUES ({})",
                qcols.join(", "),
                cells
                    .iter()
                    .enumerate()
                    .map(|(i, v)| lit(v, i))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            RowStatus::Changed => format!(
                "UPDATE {qtable} SET {} WHERE {}",
                diff.iter()
                    .map(|&i| format!("{} = {}", qcols[i], lit(&cells[i], i)))
                    .collect::<Vec<_>>()
                    .join(", "),
                where_key(cells)
            ),
            RowStatus::OnlyTarget => format!("DELETE FROM {qtable} WHERE {}", where_key(cells)),
        }
    };
    let mut script: Vec<String> = vec![];
    {
        let mut cmp = Compare {
            cols: vec![],
            key: key_idx.clone(),
            target: &mut target.rows,
            out: &mut out,
            script: &mut script,
            write: &write,
        };
        let mut conn = src.acquire().await?;
        conn.export(&select(ds, &a.source_schema), &mut cmp).await?;
    }
    // What is left on the target side has no match in the source.
    let mut left: Vec<(String, Vec<Value>)> = target.rows.into_iter().collect();
    left.sort_by(|x, y| x.0.cmp(&y.0));
    for (_, cells) in left {
        out.only_target += 1;
        if out.samples.len() < MAX_SAMPLES {
            out.samples.push(RowDiff {
                status: RowStatus::OnlyTarget,
                key: key_idx.iter().map(|&i| cells[i].clone()).collect(),
                columns: vec![],
                source: None,
                target: Some(cells.clone()),
            });
        }
        if script.len() < MAX_STATEMENTS {
            script.push(write(RowStatus::OnlyTarget, &cells, &[]));
        } else {
            out.script_truncated = true;
        }
    }
    if !script.is_empty() {
        out.script = Some(format!("{};\n", script.join(";\n")));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::design::{ColumnDesign, ForeignKeyDesign, IndexDesign};

    fn col(n: &str, t: &str, null: bool) -> ColumnDesign {
        ColumnDesign {
            original: Some(n.into()),
            name: n.into(),
            data_type: t.into(),
            nullable: null,
            default: None,
            comment: None,
        }
    }

    #[test]
    fn differences_are_put_in_words() {
        let src = TableDesign {
            schema: "a".into(),
            original: Some("t".into()),
            name: "t".into(),
            comment: None,
            columns: vec![
                col("id", "int4", false),
                col("nome", "varchar(40)", true),
                col("novo", "text", true),
            ],
            primary_key: vec!["id".into()],
            indexes: vec![IndexDesign {
                original: None,
                name: "i".into(),
                columns: vec!["nome".into()],
                unique: false,
            }],
            foreign_keys: vec![ForeignKeyDesign {
                original: None,
                name: "f".into(),
                columns: vec!["id".into()],
                ref_schema: "a".into(),
                ref_table: "u".into(),
                ref_columns: vec!["id".into()],
                on_delete: None,
                on_update: None,
            }],
        };
        let mut dst = src.clone();
        dst.schema = "b".into();
        dst.columns = vec![
            col("id", "integer", false),
            col("nome", "varchar(20)", false),
            col("velho", "text", true),
        ];
        dst.indexes.clear();
        let d = describe(&src, &dst, true);
        assert!(
            !d.iter().any(|x| x.starts_with("coluna id")),
            "int4 and integer are the same: {d:?}"
        );
        assert!(
            d.contains(
                &"coluna nome: tipo varchar(40) na origem, varchar(20) no destino".to_string()
            ),
            "{d:?}"
        );
        assert!(d.contains(&"coluna nome: aceita NULL na origem, NOT NULL no destino".to_string()));
        assert!(d.contains(&"coluna novo (text) falta no destino".to_string()));
        assert!(d.contains(&"coluna velho só existe no destino".to_string()));
        assert!(d.contains(&"índice nome falta no destino".to_string()));

        let want = desired(&src, &dst, "a", "b");
        assert_eq!(want.schema, "b");
        assert_eq!(want.columns[0].original.as_deref(), Some("id"));
        assert_eq!(want.columns[2].original, None, "a new column");
        assert_eq!(
            want.foreign_keys[0].ref_schema, "b",
            "keys inside the schema follow it"
        );
    }

    #[test]
    fn values_compare_by_meaning() {
        assert_eq!(
            canon(&serde_json::json!("10.50"), &ValueKind::Number),
            canon(&serde_json::json!(10.5), &ValueKind::Number)
        );
        assert_eq!(
            canon(&serde_json::json!("1"), &ValueKind::Bool),
            canon(&serde_json::json!(true), &ValueKind::Bool)
        );
        assert_ne!(
            canon(&Value::Null, &ValueKind::Text),
            canon(&serde_json::json!(""), &ValueKind::Text)
        );
        assert_ne!(
            canon(&serde_json::json!("007"), &ValueKind::Text),
            canon(&serde_json::json!("7"), &ValueKind::Text)
        );
    }
}
