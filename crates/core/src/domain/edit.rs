//! Changes made in the data grid: turned into UPDATE, INSERT and DELETE
//! statements and saved in one transaction.
//!
//! Each UPDATE and DELETE names its row by the table's key. If one of them
//! would touch no row (someone changed it meanwhile) or more than one (the
//! "key" was not unique), nothing is saved. DBeaver does the same check; see
//! THIRD_PARTY.md.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::domain::model::{ColumnInfo, DbError};
use crate::domain::sql::literal::literal;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CellValue {
    pub column: String,
    #[ts(type = "string | number | boolean | null")]
    pub value: Value,
}

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase", tag = "kind")]
pub enum RowChange {
    /// `key` finds the row; `values` are the new cells.
    Update {
        key: Vec<CellValue>,
        values: Vec<CellValue>,
    },
    Insert {
        values: Vec<CellValue>,
    },
    Delete {
        key: Vec<CellValue>,
    },
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SaveResult {
    pub statements: Vec<String>,
    /// The changes are in the database.
    pub saved: bool,
    pub error: Option<DbError>,
    /// Which statement failed or matched the wrong number of rows.
    pub failed: Option<usize>,
}

/// One statement per change, in order. `columns` gives the column kinds, so
/// numbers stay numbers.
pub fn statements(
    dialect: Dialect,
    table: &str,
    columns: &[ColumnInfo],
    changes: &[RowChange],
) -> Vec<String> {
    let q = |c: &str| quote_ident(c, dialect);
    let lit = |cv: &CellValue| {
        let col = columns.iter().find(|c| c.name == cv.column);
        literal(&cv.value, col, dialect)
    };
    let cond = |key: &[CellValue]| {
        key.iter()
            .map(|k| {
                if k.value.is_null() {
                    format!("{} IS NULL", q(&k.column))
                } else {
                    format!("{} = {}", q(&k.column), lit(k))
                }
            })
            .collect::<Vec<_>>()
            .join(" AND ")
    };
    changes
        .iter()
        .map(|ch| match ch {
            RowChange::Update { key, values } => {
                let set: Vec<String> = values
                    .iter()
                    .map(|v| format!("{} = {}", q(&v.column), lit(v)))
                    .collect();
                format!("UPDATE {table} SET {} WHERE {}", set.join(", "), cond(key))
            }
            RowChange::Insert { values } if values.is_empty() => match dialect {
                Dialect::Mysql => format!("INSERT INTO {table} () VALUES ()"),
                _ => format!("INSERT INTO {table} DEFAULT VALUES"),
            },
            RowChange::Insert { values } => {
                let cols: Vec<String> = values.iter().map(|v| q(&v.column)).collect();
                let vals: Vec<String> = values.iter().map(lit).collect();
                format!(
                    "INSERT INTO {table} ({}) VALUES ({})",
                    cols.join(", "),
                    vals.join(", ")
                )
            }
            RowChange::Delete { key } => format!("DELETE FROM {table} WHERE {}", cond(key)),
        })
        .collect()
}

/// UPDATE and DELETE must change exactly one row.
pub fn needs_one_row(change: &RowChange) -> bool {
    !matches!(change, RowChange::Insert { .. })
}

pub fn begin(dialect: Dialect) -> &'static str {
    match dialect {
        Dialect::Mysql => "START TRANSACTION",
        _ => "BEGIN",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::ValueKind;
    use serde_json::json;

    fn cv(c: &str, v: Value) -> CellValue {
        CellValue {
            column: c.into(),
            value: v,
        }
    }

    #[test]
    fn statements_quote_names_and_values() {
        let cols = vec![
            ColumnInfo {
                name: "id".into(),
                type_name: "int4".into(),
                kind: ValueKind::Number,
            },
            ColumnInfo {
                name: "Nome".into(),
                type_name: "text".into(),
                kind: ValueKind::Text,
            },
        ];
        let changes = vec![
            RowChange::Update {
                key: vec![cv("id", json!(1))],
                values: vec![cv("Nome", json!("O'Hara"))],
            },
            RowChange::Insert {
                values: vec![cv("id", json!("2")), cv("Nome", json!(null))],
            },
            RowChange::Delete {
                key: vec![cv("id", json!(3)), cv("Nome", json!(null))],
            },
            RowChange::Insert { values: vec![] },
        ];
        assert_eq!(
            statements(Dialect::Postgres, "public.t", &cols, &changes),
            vec![
                "UPDATE public.t SET \"Nome\" = 'O''Hara' WHERE id = 1",
                "INSERT INTO public.t (id, \"Nome\") VALUES (2, NULL)",
                "DELETE FROM public.t WHERE id = 3 AND \"Nome\" IS NULL",
                "INSERT INTO public.t DEFAULT VALUES",
            ]
        );
        assert_eq!(
            statements(Dialect::Mysql, "`loja`.`t`", &cols, &changes[3..]),
            vec!["INSERT INTO `loja`.`t` () VALUES ()"]
        );
    }
}
