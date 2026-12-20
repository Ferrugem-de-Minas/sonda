//! What the table diagram draws: the tables of one schema, their columns
//! and the foreign keys between them.

use futures::stream::{self, StreamExt};
use serde::Serialize;
use ts_rs::TS;

use crate::application::ports::Database;
use crate::domain::model::TableDetails;

/// More tables than this make a diagram nobody can read; the rest are counted.
pub const MAX_TABLES: usize = 250;

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ErModel {
    pub schema: String,
    pub tables: Vec<ErTable>,
    pub links: Vec<ErLink>,
    /// Tables left out past [`MAX_TABLES`].
    pub skipped: usize,
    /// Tables whose structure could not be read, with the reason.
    pub failed: Vec<(String, String)>,
    /// Foreign keys that point to another schema.
    pub outside: usize,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ErTable {
    pub name: String,
    pub kind: String,
    pub comment: Option<String>,
    pub row_estimate: Option<i64>,
    pub columns: Vec<ErColumn>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ErColumn {
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    pub primary_key: bool,
    pub foreign_key: bool,
    pub unique: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ErLink {
    pub name: String,
    pub from: String,
    pub from_columns: Vec<String>,
    pub to: String,
    pub to_columns: Vec<String>,
    /// Every column of the key accepts NULL: the row may point nowhere.
    pub optional: bool,
    /// The key columns are also unique: one to one.
    pub one_to_one: bool,
}

const TABLE_KINDS: &[&str] = &[
    "table",
    "partitioned",
    "foreign",
    "view",
    "matview",
    "dictionary",
];

pub async fn model(pool: &dyn Database, schema: &str, with_views: bool) -> anyhow::Result<ErModel> {
    let objects = pool.objects(schema).await?;
    let mut names: Vec<(String, String)> = objects
        .into_iter()
        .filter(|o| TABLE_KINDS.contains(&o.kind.as_str()))
        .filter(|o| with_views || !matches!(o.kind.as_str(), "view" | "matview"))
        .map(|o| (o.name, o.kind))
        .collect();
    let skipped = names.len().saturating_sub(MAX_TABLES);
    names.truncate(MAX_TABLES);

    let read: Vec<(String, anyhow::Result<TableDetails>)> = stream::iter(names.iter().cloned())
        .map(|(name, _)| async move {
            let d = pool.table_details(schema, &name).await;
            (name, d)
        })
        .buffered(6)
        .collect()
        .await;

    let mut tables = vec![];
    let mut details = vec![];
    let mut failed = vec![];
    for ((_, kind), (name, d)) in names.iter().zip(read) {
        match d {
            Ok(d) => details.push((kind.clone(), d)),
            Err(e) => failed.push((name, format!("{e:#}"))),
        }
    }
    let present = |n: &str| details.iter().any(|(_, d)| d.name == n);
    let mut links = vec![];
    let mut outside = 0;
    for (kind, d) in &details {
        let fk_cols: Vec<&str> = d
            .constraints
            .iter()
            .filter(|c| c.kind == "foreign")
            .flat_map(|c| c.columns.iter().map(String::as_str))
            .collect();
        let unique_sets: Vec<&Vec<String>> = d
            .constraints
            .iter()
            .filter(|c| c.kind == "unique" || c.kind == "primary")
            .map(|c| &c.columns)
            .chain(d.indexes.iter().filter(|i| i.unique).map(|i| &i.columns))
            .collect();
        tables.push(ErTable {
            name: d.name.clone(),
            kind: kind.clone(),
            comment: d.comment.clone(),
            row_estimate: d.row_estimate,
            columns: d
                .columns
                .iter()
                .map(|c| ErColumn {
                    name: c.name.clone(),
                    data_type: c.data_type.clone(),
                    nullable: c.nullable,
                    primary_key: c.primary_key,
                    foreign_key: fk_cols.contains(&c.name.as_str()),
                    unique: unique_sets.iter().any(|s| s.len() == 1 && s[0] == c.name),
                })
                .collect(),
        });
        for c in d.constraints.iter().filter(|c| c.kind == "foreign") {
            let Some(to) = c.ref_table.clone() else {
                continue;
            };
            let same_schema = c
                .ref_schema
                .as_deref()
                .is_none_or(|s| s == schema || s == "main");
            if !same_schema || !present(&to) {
                outside += 1;
                continue;
            }
            let optional = c.columns.iter().all(|n| {
                d.columns
                    .iter()
                    .find(|x| &x.name == n)
                    .is_some_and(|x| x.nullable)
            });
            let one_to_one = unique_sets.iter().any(|s| {
                let mut a = (*s).clone();
                let mut b = c.columns.clone();
                a.sort();
                b.sort();
                a == b
            });
            links.push(ErLink {
                name: c.name.clone(),
                from: d.name.clone(),
                from_columns: c.columns.clone(),
                to,
                to_columns: c.ref_columns.clone(),
                optional,
                one_to_one,
            });
        }
    }
    Ok(ErModel {
        schema: schema.to_string(),
        tables,
        links,
        skipped,
        failed,
        outside,
    })
}
