//! Error handling shared by the drivers built on sqlx (PostgreSQL, MySQL, SQLite).

use anyhow::anyhow;

use crate::domain::model::DbError;

/// A connection error in words the user can act on.
pub fn friendly(e: sqlx::Error) -> anyhow::Error {
    match &e {
        sqlx::Error::PoolTimedOut => {
            anyhow!(
                "{}",
                crate::trf!(
                    "Tempo esgotado ao conectar. Confira host, porta e firewall.",
                    "Timed out connecting. Check the host, port and firewall."
                )
            )
        }
        sqlx::Error::Io(io) => anyhow!(
            "{}",
            crate::trf!("Falha de rede: {io}", "Network failure: {io}")
        ),
        sqlx::Error::Database(d) => anyhow!("{}", d.message()),
        _ => anyhow!("{e}"),
    }
}

/// A statement error with the server's code and, for PostgreSQL, its detail,
/// hint and position.
pub fn db_error(e: sqlx::Error) -> DbError {
    match &e {
        sqlx::Error::Database(d) => {
            let mut out = DbError {
                message: d.message().to_string(),
                code: d.code().map(|c| c.to_string()),
                ..Default::default()
            };
            if let Some(pg) = d.try_downcast_ref::<sqlx::postgres::PgDatabaseError>() {
                out.detail = pg.detail().map(str::to_string);
                out.hint = pg.hint().map(str::to_string);
                if let Some(sqlx::postgres::PgErrorPosition::Original(p)) = pg.position() {
                    out.position = Some(p);
                }
            }
            out
        }
        other => DbError {
            message: other.to_string(),
            ..Default::default()
        },
    }
}

/// SQL that isn't fixed in Sonda: what the user wrote, or a statement of ours
/// whose names went through `quote_ident`.
pub fn ready(sql: impl Into<String>) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(sql.into())
}
