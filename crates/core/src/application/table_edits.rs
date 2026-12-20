//! Saving the grid's changes and the table editor's design.

use anyhow::{anyhow, Result};
use serde::Deserialize;
use ts_rs::TS;

use crate::application::ports::Database;
use crate::domain::design;
use crate::domain::edit::{self, RowChange, SaveResult};
use crate::domain::model::{ColumnInfo, DbError};
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct SaveChangesArg {
    pub id: String,
    pub schema: String,
    pub table: String,
    /// Columns of the grid, for their kinds (numbers stay unquoted).
    pub columns: Vec<ColumnInfo>,
    pub changes: Vec<RowChange>,
    /// Only build the statements (the "show SQL" preview).
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

#[derive(Deserialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DesignArg {
    pub id: String,
    pub design: design::TableDesign,
    /// Only build the statements.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    pub dry_run: bool,
}

/// Saves the grid's changes in one transaction, or only lists the
/// statements when `dry_run` is set.
pub async fn save_changes(
    pool: &dyn Database,
    read_only: bool,
    a: SaveChangesArg,
) -> Result<SaveResult> {
    let dialect = pool.dialect();
    if read_only {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "Conexão somente leitura: as alterações não foram salvas.",
                "Read-only connection: the changes were not saved."
            )
        ));
    }
    if dialect == Dialect::Clickhouse {
        return Err(anyhow!(
            "{}", crate::trf!("O ClickHouse não altera linhas uma a uma; use INSERT ou ALTER TABLE … UPDATE no editor SQL.", "ClickHouse doesn't change rows one by one; use INSERT or ALTER TABLE … UPDATE in the SQL editor."
        )));
    }
    let table = format!(
        "{}.{}",
        quote_ident(&a.schema, dialect),
        quote_ident(&a.table, dialect)
    );
    let statements = edit::statements(dialect, &table, &a.columns, &a.changes);
    let mut result = SaveResult {
        statements: statements.clone(),
        saved: false,
        error: None,
        failed: None,
    };
    if a.dry_run || statements.is_empty() {
        return Ok(result);
    }
    let mut conn = pool.acquire().await?;
    conn.run_simple(edit::begin(dialect)).await?;
    for (i, (sql, change)) in statements.iter().zip(&a.changes).enumerate() {
        let problem = match conn.run_statement(sql).await {
            Err(e) => Some(e),
            Ok(n) if edit::needs_one_row(change) && n != Some(1) => Some(DbError {
                message: match n.unwrap_or(0) {
                    0 => crate::trf!("A linha da alteração {} não foi encontrada; ela pode ter sido mudada por outra pessoa. Nada foi salvo.", "The row for change {} was not found; someone else may have changed it. Nothing was saved.", i + 1),
                    n => crate::trf!("A alteração {} mudaria {n} linhas em vez de uma, porque a tabela não tem chave que identifique a linha. Nada foi salvo.", "Change {} would affect {n} rows instead of one, because the table has no key that identifies the row. Nothing was saved.", i + 1),
                },
                ..Default::default()
            }),
            Ok(_) => None,
        };
        if let Some(e) = problem {
            if conn.run_simple("ROLLBACK").await.is_err() {
                conn.close_on_drop();
            }
            result.error = Some(e);
            result.failed = Some(i);
            return Ok(result);
        }
    }
    if let Err(e) = conn.run_simple("COMMIT").await {
        conn.close_on_drop();
        result.error = Some(DbError {
            message: format!("{e:#}"),
            ..Default::default()
        });
        return Ok(result);
    }
    result.saved = true;
    Ok(result)
}

/// Creates or alters a table to match the editor's design.
pub async fn design_table(
    pool: &dyn Database,
    read_only: bool,
    a: DesignArg,
) -> Result<design::DesignResult> {
    let d = pool.dialect();
    if read_only {
        return Err(anyhow!(
            "{}",
            crate::trf!(
                "Conexão somente leitura: a tabela não foi alterada.",
                "Read-only connection: the table was not changed."
            )
        ));
    }
    let plan = match a.design.original.as_deref().filter(|o| !o.is_empty()) {
        Some(orig) => {
            let current = pool.table_details(&a.design.schema, orig).await?;
            design::alter(&current, &a.design, d)
        }
        None => design::create(&a.design, d),
    };
    let transactional = matches!(d, Dialect::Postgres | Dialect::Sqlite);
    let mut result = design::DesignResult {
        transactional,
        ..Default::default()
    };
    let plan = match plan {
        Ok(p) => p,
        Err(message) => {
            result.error = Some(DbError {
                message,
                ..Default::default()
            });
            return Ok(result);
        }
    };
    result.statements = plan.all();
    result.note = plan.note.clone().or_else(|| {
        (!transactional && plan.statements.len() > 1).then(|| {
            crate::i18n::tr("Este banco aplica cada comando na hora: se um falhar no meio, os anteriores já valeram.", "This database applies each command immediately: if one fails midway, the earlier ones have already taken effect.").to_string()
        })
    });
    if a.dry_run || plan.statements.is_empty() {
        return Ok(result);
    }
    let mut conn = pool.acquire().await?;
    let mut i = 0;
    let fail = |e: DbError, i: usize, r: &mut design::DesignResult| {
        r.error = Some(e);
        r.failed = Some(i);
    };
    for sql in &plan.before {
        if let Err(e) = conn.run_statement(sql).await {
            fail(e, i, &mut result);
            return Ok(result);
        }
        i += 1;
    }
    if transactional {
        conn.run_simple(edit::begin(d)).await?;
    }
    let mut ok = true;
    for sql in &plan.statements {
        let r = if sql.contains("foreign_key_check") {
            match conn.fetch(sql, 5).await {
                Ok(rows) if !rows.is_empty() => Err(DbError {
                    message: crate::i18n::tr("Algumas linhas apontam para registros que não existem nas tabelas de destino das chaves estrangeiras. Nada foi alterado.", "Some rows point to records that don't exist in the foreign keys' target tables. Nothing was changed.").into(),
                    ..Default::default()
                }),
                Ok(_) => Ok(None),
                Err(e) => Err(e),
            }
        } else {
            conn.run_statement(sql).await
        };
        if let Err(e) = r {
            fail(e, i, &mut result);
            ok = false;
            break;
        }
        i += 1;
    }
    if transactional {
        let end = if ok { "COMMIT" } else { "ROLLBACK" };
        if let Err(e) = conn.run_simple(end).await {
            conn.close_on_drop();
            if ok {
                fail(
                    DbError {
                        message: format!("{e:#}"),
                        ..Default::default()
                    },
                    i,
                    &mut result,
                );
                ok = false;
            }
        }
    }
    for sql in &plan.after {
        if conn.run_statement(sql).await.is_err() {
            conn.close_on_drop();
        }
    }
    result.saved = ok;
    Ok(result)
}
