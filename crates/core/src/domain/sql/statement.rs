//! What a statement does, read from its text: whether it writes, only
//! reads, opens or ends a transaction, and whether it can be paged.

use crate::domain::model::DbError;
use crate::domain::sql::split::{self, Dialect};

pub fn may_return_rows(stmt: &str, dialect: Dialect) -> bool {
    let kw = split::leading_keyword(stmt, dialect);
    if matches!(
        kw.as_str(),
        "SELECT" | "WITH" | "VALUES" | "TABLE" | "SHOW" | "PRAGMA" | "DESCRIBE" | "DESC"
    ) {
        return true;
    }
    matches!(kw.as_str(), "INSERT" | "UPDATE" | "DELETE" | "MERGE")
        && split::strip_comments(stmt, dialect)
            .to_ascii_lowercase()
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| w == "returning")
}

/// Whether a statement can be wrapped to fetch only one page of rows.
pub fn pageable(stmt: &str, dialect: Dialect) -> bool {
    let kw = split::leading_keyword(stmt, dialect);
    if !matches!(kw.as_str(), "SELECT" | "WITH" | "VALUES" | "TABLE") {
        return false;
    }
    let lower = split::strip_comments(stmt, dialect).to_ascii_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .collect();
    let has = |w: &str| words.contains(&w);
    if has("into") || (has("for") && (has("update") || has("share"))) {
        return false;
    }
    if kw == "WITH" && (has("insert") || has("update") || has("delete") || has("merge")) {
        return false;
    }
    true
}

/// The statement was stopped from outside (a cancel, a killed session, a lost
/// connection). Running it again unwrapped would undo the stop.
pub fn interrupted(err: &DbError) -> bool {
    let code = err.code.as_deref().unwrap_or_default();
    // PostgreSQL: query_canceled, admin shutdown, connection errors.
    // MySQL: SQLSTATE 70100 is "query execution was interrupted".
    // SQLite: SQLITE_INTERRUPT.
    matches!(code, "57014" | "57P01" | "57P02" | "57P03" | "70100" | "9")
        || code.starts_with("08")
        || err.message.contains("Query execution was interrupted")
}

fn strip_trailing_semicolons(s: &str) -> &str {
    s.trim_end().trim_end_matches(';').trim_end()
}

/// Characters `wrap_page` puts before the statement.
pub const WRAP_PREFIX: usize = 16;

pub fn wrap_page(stmt: &str, limit: usize, offset: usize) -> String {
    // The newline before the closing parenthesis keeps a trailing `-- comment` harmless.
    let mut s = format!(
        "SELECT * FROM (\n{}\n) sonda_q LIMIT {}",
        strip_trailing_semicolons(stmt),
        limit + 1
    );
    if offset > 0 {
        s.push_str(&format!(" OFFSET {offset}"));
    }
    s
}

const WRITE_KEYWORDS: &[&str] = &[
    "INSERT", "UPDATE", "DELETE", "MERGE", "CREATE", "ALTER", "DROP", "TRUNCATE", "GRANT",
    "REVOKE", "COMMENT", "REPLACE", "RENAME", "VACUUM", "REINDEX", "CLUSTER", "COPY", "CALL", "DO",
    "LOCK", "REFRESH", "IMPORT", "LOAD", "ATTACH", "DETACH", // ClickHouse
    "OPTIMIZE", "SYSTEM", "KILL", "EXCHANGE", "UNDROP", "MOVE", "BACKUP", "RESTORE",
];

fn words(stmt: &str, dialect: Dialect) -> Vec<String> {
    split::strip_comments(stmt, dialect)
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn is_write(stmt: &str, dialect: Dialect) -> bool {
    let kw = split::leading_keyword(stmt, dialect);
    if WRITE_KEYWORDS.contains(&kw.as_str()) {
        return true;
    }
    // Procedural code can do anything.
    if dialect.over_jdbc()
        && (matches!(
            kw.as_str(),
            "EXEC" | "EXECUTE" | "DECLARE" | "IF" | "WHILE" | "UPSERT" | "MSCK"
        ) || (kw == "BEGIN" && transaction_control(stmt, dialect).is_none())
            || (dialect == Dialect::Sqlserver
                && matches!(kw.as_str(), "SELECT" | "WITH")
                && words(stmt, dialect).iter().any(|w| w == "into")))
    {
        return true;
    }
    if kw == "WITH" {
        let lower = split::strip_comments(stmt, dialect).to_ascii_lowercase();
        return lower
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .any(|w| matches!(w, "insert" | "update" | "delete" | "merge"));
    }
    false
}

/// Whether a statement certainly only reads. The MCP runs these without asking,
/// so anything not recognised counts as a change, the opposite of [`is_write`].
pub fn only_reads(stmt: &str, dialect: Dialect) -> bool {
    let text = split::strip_comments(stmt, dialect).to_ascii_lowercase();
    let words: Vec<&str> = text
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty())
        .collect();
    let has = |w: &str| words.contains(&w);
    if is_write(stmt, dialect) || has("into") {
        return false;
    }
    match words.first().copied().unwrap_or_default() {
        "select" | "with" | "values" | "table" => !(has("for") && (has("update") || has("share"))),
        "show" | "describe" | "desc" => true,
        // `PRAGMA name = value` changes the setting; some write with parentheses too.
        "pragma" => {
            !text.contains('=')
                && words.get(1).is_some_and(|w| {
                    w.ends_with("_info")
                        || w.ends_with("_xinfo")
                        || w.ends_with("_list")
                        || !text.contains('(')
                })
                && !has("optimize")
                && !has("incremental_vacuum")
                && !has("wal_checkpoint")
        }
        // EXPLAIN ANALYZE runs the statement, whatever it is.
        "explain" => !words
            .iter()
            .any(|w| WRITE_KEYWORDS.contains(&w.to_ascii_uppercase().as_str()) || *w == "execute"),
        _ => false,
    }
}

/// `Some(true)` for a statement that opens a transaction, `Some(false)` for
/// one that ends it (COMMIT, ROLLBACK), `None` for anything else.
pub fn transaction_control(stmt: &str, dialect: Dialect) -> Option<bool> {
    let text = split::strip_comments(stmt, dialect).to_ascii_uppercase();
    let mut words = text
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|w| !w.is_empty());
    match (words.next()?, words.next()) {
        ("BEGIN", None) if dialect == Dialect::Oracle => None,
        (
            "BEGIN",
            None
            | Some(
                "TRANSACTION" | "TRAN" | "WORK" | "DEFERRED" | "IMMEDIATE" | "EXCLUSIVE"
                | "ISOLATION" | "READ",
            ),
        ) => Some(true),
        ("START", Some("TRANSACTION")) => Some(true),
        ("END", _) if dialect.over_jdbc() => None,
        ("COMMIT" | "END" | "ABORT", _) => Some(false),
        // ROLLBACK TO SAVEPOINT keeps the transaction open.
        ("ROLLBACK", Some("TO")) => None,
        ("ROLLBACK", Some("WORK" | "TRANSACTION")) if words.next() == Some("TO") => None,
        ("ROLLBACK", _) => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paging_rules() {
        assert!(pageable("select * from t", Dialect::Postgres));
        assert!(pageable(
            "with a as (select 1) select * from a",
            Dialect::Postgres
        ));
        assert!(!pageable(
            "with d as (delete from t returning *) select * from d",
            Dialect::Postgres
        ));
        assert!(!pageable("select * into x from t", Dialect::Postgres));
        assert!(!pageable("select * from t for update", Dialect::Postgres));
        assert!(!pageable("update t set a=1", Dialect::Postgres));
        assert!(wrap_page("select 1 -- c", 10, 0).contains("-- c\n)"));
        assert!(wrap_page("x", 1, 0)[WRAP_PREFIX..].starts_with('x'));
    }

    #[test]
    fn transaction_statements() {
        let t = |s| transaction_control(s, Dialect::Postgres);
        assert_eq!(t("begin"), Some(true));
        assert_eq!(t("BEGIN ISOLATION LEVEL SERIALIZABLE"), Some(true));
        assert_eq!(t("start transaction read only"), Some(true));
        assert_eq!(t("-- fim\ncommit;"), Some(false));
        assert_eq!(t("rollback"), Some(false));
        assert_eq!(t("rollback to savepoint a"), None);
        assert_eq!(t("rollback work to a"), None);
        assert_eq!(t("end"), Some(false));
        assert_eq!(t("select 1"), None);
        assert_eq!(t("begin; select 1"), None);
    }

    #[test]
    fn write_detection() {
        assert!(is_write("delete from t", Dialect::Postgres));
        assert!(is_write("/* x */ DROP TABLE t", Dialect::Mysql));
        assert!(!is_write("select 1", Dialect::Sqlite));
        assert!(is_write(
            "with x as (select 1) insert into t select * from x",
            Dialect::Postgres
        ));
    }

    #[test]
    fn only_what_surely_reads_runs_without_asking() {
        use Dialect::*;
        let reads = |s| only_reads(s, Postgres);
        assert!(reads("select * from t"));
        assert!(reads("-- c\nWITH a AS (select 1) SELECT * FROM a"));
        assert!(reads("explain analyze select 1"));
        assert!(reads("show search_path"));
        for s in [
            "select * into x from t",
            "select * from t for update",
            "explain analyze delete from t",
            "explain analyze execute p",
            "set role admin",
            "begin",
            "commit",
            "with d as (delete from t returning *) select * from d",
            "execute p",
            "notify x",
            "",
        ] {
            assert!(!reads(s), "{s}");
        }
        assert!(only_reads("pragma table_info(t)", Sqlite));
        assert!(only_reads("pragma user_version", Sqlite));
        assert!(!only_reads("pragma user_version = 3", Sqlite));
        assert!(!only_reads("pragma wal_checkpoint(truncate)", Sqlite));
        assert!(!only_reads("select 1 into outfile '/tmp/x'", Mysql));
    }
}
