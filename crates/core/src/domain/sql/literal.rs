//! Values written as SQL literals.

use serde_json::Value;

use crate::domain::model::{ColumnInfo, ValueKind};
use crate::domain::sql::split::Dialect;

/// Writes a value as an SQL literal for `dialect`.
///
/// Numbers stay bare only when they really are numbers; everything else is
/// quoted, and the server converts the quoted text to the column's type, as
/// it does for text typed by hand (dates, json, arrays, uuid, inet…).
pub fn literal(v: &Value, col: Option<&ColumnInfo>, dialect: Dialect) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Bool(b) => match dialect {
            Dialect::Postgres | Dialect::Clickhouse | Dialect::Ansi | Dialect::Hive => {
                if *b { "TRUE" } else { "FALSE" }.into()
            }
            Dialect::Mysql | Dialect::Sqlite | Dialect::Oracle | Dialect::Sqlserver => {
                if *b { "1" } else { "0" }.into()
            }
        },
        Value::Number(n) => n.to_string(),
        Value::String(s) => {
            let numeric = col.is_some_and(|c| c.kind == ValueKind::Number);
            if numeric && is_plain_number(s) {
                s.clone()
            } else {
                string_literal(s, dialect)
            }
        }
        other => string_literal(&other.to_string(), dialect),
    }
}

/// `-12`, `3.5`, `1e10`; not `NaN`, `Infinity` or `1_000`, which need quotes.
pub fn is_plain_number(s: &str) -> bool {
    let t = s.strip_prefix('-').unwrap_or(s);
    !t.is_empty()
        && t.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && t.parse::<f64>().is_ok_and(f64::is_finite)
        && t.bytes()
            .all(|b| b.is_ascii_digit() || b"eE.+-".contains(&b))
}

pub fn string_literal(s: &str, dialect: Dialect) -> String {
    match dialect {
        // With standard_conforming_strings off a backslash would escape the
        // next character; E'' reads the same either way.
        Dialect::Postgres if s.contains('\\') => {
            format!("E'{}'", s.replace('\\', "\\\\").replace('\'', "''"))
        }
        // Oracle takes at most 4000 bytes in one literal.
        Dialect::Oracle if s.len() > 4000 => {
            let chars: Vec<char> = s.chars().collect();
            let parts: Vec<String> = chars
                .chunks(1000)
                .map(|c| {
                    let part: String = c.iter().collect();
                    format!("TO_CLOB('{}')", part.replace('\'', "''"))
                })
                .collect();
            parts.join(" || ")
        }
        // Without the N, letters outside the server's code page become `?`.
        Dialect::Sqlserver if !s.is_ascii() => format!("N'{}'", s.replace('\'', "''")),
        Dialect::Postgres
        | Dialect::Sqlite
        | Dialect::Oracle
        | Dialect::Sqlserver
        | Dialect::Ansi => format!("'{}'", s.replace('\'', "''")),
        // Under NO_BACKSLASH_ESCAPES '\\' would keep both backslashes; hex
        // text reads the same in every sql_mode.
        Dialect::Mysql if s.contains('\\') || s.contains('\0') => {
            let hex: String = s.bytes().map(|b| format!("{b:02X}")).collect();
            format!("CONVERT(X'{hex}' USING utf8mb4)")
        }
        Dialect::Mysql => format!("'{}'", s.replace('\'', "''")),
        Dialect::Clickhouse | Dialect::Hive => {
            format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::ValueKind;
    use serde_json::json;

    fn col(kind: ValueKind) -> ColumnInfo {
        ColumnInfo {
            name: "c".into(),
            type_name: "t".into(),
            kind,
        }
    }

    #[test]
    fn literals_quote_text_and_keep_numbers() {
        let n = col(ValueKind::Number);
        let t = col(ValueKind::Text);
        assert_eq!(literal(&json!(null), None, Dialect::Postgres), "NULL");
        assert_eq!(literal(&json!(12), Some(&n), Dialect::Postgres), "12");
        assert_eq!(
            literal(&json!("18446744073709551615"), Some(&n), Dialect::Mysql),
            "18446744073709551615"
        );
        assert_eq!(literal(&json!("NaN"), Some(&n), Dialect::Postgres), "'NaN'");
        assert_eq!(literal(&json!("12"), Some(&t), Dialect::Postgres), "'12'");
        assert_eq!(
            literal(&json!("O'Hara"), Some(&t), Dialect::Postgres),
            "'O''Hara'"
        );
        assert_eq!(
            literal(&json!("a\\b"), Some(&t), Dialect::Postgres),
            "E'a\\\\b'"
        );
        assert_eq!(
            literal(&json!("a\\b"), Some(&t), Dialect::Mysql),
            "CONVERT(X'615C62' USING utf8mb4)"
        );
        assert_eq!(
            literal(&json!("it's"), Some(&t), Dialect::Clickhouse),
            "'it\\'s'"
        );
        assert_eq!(literal(&json!(true), None, Dialect::Sqlite), "1");
        assert_eq!(literal(&json!(true), None, Dialect::Postgres), "TRUE");
    }
}
