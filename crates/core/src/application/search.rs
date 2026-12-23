//! Search the whole database: the names of objects and columns in every
//! schema, and text inside the tables of one schema, one table per call so
//! the screen can show progress and stop.
//!
//! DBeaver's "Search metadata" and "Search data" (plugins
//! org.jkiss.dbeaver.ui.search) were the reference: data search builds one
//! `OR` of `LIKE` tests over the text columns of each table and counts the
//! rows up to a limit, and a number is also compared to number columns.

use anyhow::Result;
use futures::stream::{self, StreamExt};
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use crate::application::ports::Database;
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::{qualified, quote_ident};
use crate::domain::sql::split::Dialect;
use crate::domain::transfer::{family, Family};

// ================================================================== names

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NameHit {
    pub schema: String,
    /// The object, or the table that has the column.
    pub name: String,
    pub kind: String,
    /// Set when the column's name matched.
    pub column: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NameResult {
    pub hits: Vec<NameHit>,
    /// More matched than `MAX_NAMES`.
    pub truncated: bool,
    /// How many schemas were looked at.
    pub schemas: usize,
    pub errors: Vec<String>,
}

const MAX_NAMES: usize = 2000;

/// Case and accents don't matter: "acao" finds "Ação".
pub fn fold(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// `*` stands for any run of characters; otherwise the text may be anywhere.
fn name_matcher(text: &str) -> impl Fn(&str) -> bool {
    let parts: Vec<String> = fold(text.trim()).split('*').map(str::to_string).collect();
    let anchored = text.contains('*');
    move |name: &str| {
        let n = fold(name);
        if !anchored {
            return n.contains(parts[0].as_str());
        }
        // Glob: the first part starts the name, the last ends it.
        let mut rest = n.as_str();
        for (i, p) in parts.iter().enumerate() {
            if i == 0 {
                if !rest.starts_with(p.as_str()) {
                    return false;
                }
                rest = &rest[p.len()..];
            } else if i == parts.len() - 1 {
                return rest.ends_with(p.as_str());
            } else if let Some(at) = rest.find(p.as_str()) {
                rest = &rest[at + p.len()..];
            } else {
                return false;
            }
        }
        true
    }
}

pub async fn names(
    pool: &dyn Database,
    text: &str,
    schemas: &[String],
    system: bool,
) -> Result<NameResult> {
    let list: Vec<String> = if schemas.is_empty() {
        pool.schemas()
            .await?
            .into_iter()
            .filter(|s| system || !s.system)
            .map(|s| s.name)
            .collect()
    } else {
        schemas.to_vec()
    };
    let matches = name_matcher(text);
    let looked: Vec<(String, Result<Vec<NameHit>>)> = stream::iter(list.iter().cloned())
        .map(|schema| {
            let matches = &matches;
            async move {
                let found = async {
                    let objects = pool.objects(&schema).await?;
                    let mut hits: Vec<NameHit> = objects
                        .iter()
                        .filter(|o| matches(&o.name))
                        .map(|o| NameHit {
                            schema: schema.clone(),
                            name: o.name.clone(),
                            kind: o.kind.clone(),
                            column: None,
                            detail: o.detail.clone(),
                        })
                        .collect();
                    for (table, columns) in pool.completion(&schema).await.unwrap_or_default() {
                        let kind = objects
                            .iter()
                            .find(|o| o.name == table)
                            .map_or("table", |o| o.kind.as_str());
                        for c in columns.iter().filter(|c| matches(c)) {
                            hits.push(NameHit {
                                schema: schema.clone(),
                                name: table.clone(),
                                kind: kind.to_string(),
                                column: Some(c.clone()),
                                detail: None,
                            });
                        }
                    }
                    Ok(hits)
                }
                .await;
                (schema, found)
            }
        })
        .buffered(4)
        .collect()
        .await;
    let mut out = NameResult {
        schemas: list.len(),
        ..Default::default()
    };
    for (schema, found) in looked {
        match found {
            Ok(h) => out.hits.extend(h),
            Err(e) => out.errors.push(format!("{schema}: {e:#}")),
        }
    }
    // Exact names first, then the shortest, so the likely answer leads.
    let want = fold(text.trim());
    out.hits.sort_by_key(|h| {
        let n = fold(h.column.as_deref().unwrap_or(&h.name));
        (
            n != want,
            !n.starts_with(&want),
            h.column.is_some(),
            n.len(),
        )
    });
    if out.hits.len() > MAX_NAMES {
        out.hits.truncate(MAX_NAMES);
        out.truncated = true;
    }
    Ok(out)
}

// =================================================================== data

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DataHit {
    pub table: String,
    /// Rows that have the text, up to the limit.
    pub count: u64,
    /// There are more than `count`.
    pub capped: bool,
    /// Columns that were searched.
    pub columns: Vec<String>,
    /// The condition, to open the table filtered to these rows.
    pub filter: String,
    /// Why the table was not searched (no text columns), or the error.
    pub skipped: Option<String>,
    pub error: Option<String>,
}

/// The text column types each server compares without a cast.
fn native_text(data_type: &str) -> bool {
    let t = data_type.to_ascii_lowercase();
    let t = t
        .trim_start_matches("nullable(")
        .trim_start_matches("lowcardinality(")
        .trim_start_matches("nullable(");
    let base = t.split(['(', ')', ' ']).next().unwrap_or("");
    matches!(
        base,
        "text"
            | "varchar"
            | "character"
            | "char"
            | "bpchar"
            | "citext"
            | "name"
            | "string"
            | "fixedstring"
            | "nvarchar"
            | "nchar"
            | "tinytext"
            | "mediumtext"
            | "longtext"
            | "enum"
            | "set"
            | "clob"
    ) || t.starts_with("character varying")
}

fn spatial(data_type: &str) -> bool {
    let t = data_type.to_ascii_lowercase();
    [
        "geometry",
        "geography",
        "point",
        "linestring",
        "polygon",
        "multipoint",
        "multilinestring",
        "multipolygon",
        "geometrycollection",
        "ring",
        "box",
        "path",
        "circle",
        "lseg",
        "line",
    ]
    .iter()
    .any(|s| t.trim_start_matches("nullable(") == *s || t.starts_with(&format!("{s}(")) || t == *s)
}

/// A number the user typed, safe to put in SQL as it is.
fn as_number(text: &str) -> Option<&str> {
    let t = text.trim();
    let ok = !t.is_empty()
        && t.len() <= 40
        && t.chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | '+' | 'e' | 'E'))
        && t.chars().any(|c| c.is_ascii_digit())
        && t.parse::<f64>().is_ok_and(f64::is_finite);
    ok.then_some(t)
}

/// `%` and `_` typed by the user are searched as themselves.
fn like_pattern(text: &str, escape: char) -> String {
    let mut p = String::from("%");
    for c in text.chars() {
        if matches!(c, '%' | '_') || c == escape {
            p.push(escape);
        }
        p.push(c);
    }
    p.push('%');
    p
}

/// One `OR` of tests over the columns, and the columns it uses.
pub fn condition(d: Dialect, columns: &[(String, String)], text: &str) -> (String, Vec<String>) {
    // MySQL's default escape depends on sql_mode, so it gets its own.
    let escape = if d == Dialect::Mysql || d.over_jdbc() {
        '!'
    } else {
        '\\'
    };
    let pat = string_literal(&like_pattern(text, escape), d);
    let number = as_number(text);
    let mut tests = vec![];
    let mut used = vec![];
    for (name, ty) in columns {
        if spatial(ty) {
            continue;
        }
        let q = quote_ident(name, d);
        let fam = family(ty);
        let test = match fam {
            Family::SmallInt
            | Family::Int
            | Family::BigInt
            | Family::Decimal(_)
            | Family::Real
            | Family::Double => number.map(|n| format!("{q} = {n}")),
            Family::Varchar(_) | Family::Char(_) | Family::Text | Family::Json | Family::Uuid => {
                let native = native_text(ty);
                Some(match d {
                    Dialect::Postgres => format!("{q}::text ILIKE {pat}"),
                    Dialect::Mysql if native => format!("{q} LIKE {pat} ESCAPE '!'"),
                    Dialect::Mysql => format!("CAST({q} AS CHAR) LIKE {pat} ESCAPE '!'"),
                    Dialect::Sqlite => format!("{q} LIKE {pat} ESCAPE '\\'"),
                    Dialect::Clickhouse if native => format!("{q} ILIKE {pat}"),
                    Dialect::Clickhouse => format!("toString({q}) ILIKE {pat}"),
                    // SQL Server ignores case by its usual collation, and
                    // LOWER would leave its indexes unused.
                    Dialect::Sqlserver if native => format!("{q} LIKE {pat} ESCAPE '!'"),
                    Dialect::Sqlserver => {
                        format!("CAST({q} AS nvarchar(max)) LIKE {pat} ESCAPE '!'")
                    }
                    Dialect::Oracle => format!("LOWER({q}) LIKE LOWER({pat}) ESCAPE '!'"),
                    Dialect::Ansi | Dialect::Hive if native => {
                        format!("LOWER({q}) LIKE LOWER({pat}) ESCAPE '!'")
                    }
                    Dialect::Ansi => {
                        format!("LOWER(CAST({q} AS VARCHAR(4000))) LIKE LOWER({pat}) ESCAPE '!'")
                    }
                    Dialect::Hive => {
                        format!("LOWER(CAST({q} AS STRING)) LIKE LOWER({pat}) ESCAPE '!'")
                    }
                })
            }
            _ => None,
        };
        if let Some(t) = test {
            tests.push(t);
            used.push(name.clone());
        }
    }
    (tests.join(" OR "), used)
}

fn number_of(v: Option<&Value>) -> u64 {
    match v {
        Some(Value::Number(n)) => n.as_u64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

pub async fn in_table(
    pool: &dyn Database,
    schema: &str,
    table: &str,
    text: &str,
    limit: usize,
) -> DataHit {
    let mut hit = DataHit {
        table: table.to_string(),
        ..Default::default()
    };
    let d = pool.dialect();
    let details = match pool.table_details(schema, table).await {
        Ok(t) => t,
        Err(e) => {
            hit.error = Some(format!("{e:#}"));
            return hit;
        }
    };
    let cols: Vec<(String, String)> = details
        .columns
        .iter()
        .map(|c| (c.name.clone(), c.data_type.clone()))
        .collect();
    let (cond, used) = condition(d, &cols, text);
    hit.columns = used;
    if cond.is_empty() {
        hit.skipped = Some(crate::i18n::tr("sem colunas de texto", "no text columns").into());
        return hit;
    }
    let limit = limit.clamp(1, 100_000);
    let table = qualified(schema, table, d);
    // Each database spells LIMIT its own way; over JDBC the driver stops the
    // rows, and they are counted here.
    let jdbc = d.over_jdbc();
    let sql = if jdbc {
        format!("SELECT 1 AS x FROM {table} WHERE {cond}")
    } else {
        format!(
            "SELECT count(*) FROM (SELECT 1 AS x FROM {table} WHERE {cond} LIMIT {}) s",
            limit + 1
        )
    };
    let mut conn = match pool.acquire().await {
        Ok(c) => c,
        Err(e) => {
            hit.error = Some(format!("{e:#}"));
            return hit;
        }
    };
    match conn.fetch(&sql, if jdbc { limit + 1 } else { 1 }).await {
        Ok(rows) => {
            let n = if jdbc {
                rows.len() as u64
            } else {
                number_of(rows.first().and_then(|r| r.first()))
            };
            hit.capped = n > limit as u64;
            hit.count = n.min(limit as u64);
            hit.filter = cond;
        }
        Err(e) => hit.error = Some(e.message),
    }
    hit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_match_without_case_or_accents_and_with_stars() {
        let m = name_matcher("acao");
        assert!(m("Tabela_Ação"));
        assert!(!m("acoes"));
        let m = name_matcher("ped*id");
        assert!(m("pedido_id"));
        assert!(m("PEDIDO_ITEM_ID"));
        assert!(!m("item_pedido_id"));
        let m = name_matcher("*_id");
        assert!(m("cliente_id"));
        assert!(!m("cliente_idade"));
    }

    #[test]
    fn data_condition_by_dialect() {
        let cols = vec![
            ("nome".to_string(), "varchar(40)".to_string()),
            ("dados".to_string(), "jsonb".to_string()),
            ("total".to_string(), "numeric(10,2)".to_string()),
            ("pos".to_string(), "point".to_string()),
            ("foto".to_string(), "bytea".to_string()),
        ];
        let (c, used) = condition(Dialect::Postgres, &cols, "50%_a");
        assert_eq!(used, ["nome", "dados"]);
        assert_eq!(
            c,
            r"nome::text ILIKE E'%50\\%\\_a%' OR dados::text ILIKE E'%50\\%\\_a%'"
        );
        let (c, used) = condition(Dialect::Mysql, &cols, "42");
        assert_eq!(used, ["nome", "dados", "total"]);
        assert!(c.contains("`nome` LIKE '%42%' ESCAPE '!'"));
        assert!(c.contains("CAST(`dados` AS CHAR) LIKE '%42%' ESCAPE '!'"));
        assert!(c.ends_with("`total` = 42"));
        let (c, _) = condition(Dialect::Mysql, &cols[..1], "50%!");
        assert_eq!(c, "`nome` LIKE '%50!%!!%' ESCAPE '!'");
        let ch = vec![
            (
                "s".to_string(),
                "LowCardinality(Nullable(String))".to_string(),
            ),
            ("a".to_string(), "Array(String)".to_string()),
        ];
        let (c, _) = condition(Dialect::Clickhouse, &ch, "x");
        assert_eq!(c, "`s` ILIKE '%x%' OR toString(`a`) ILIKE '%x%'");
        let (c, _) = condition(Dialect::Sqlite, &cols[..1], "x");
        assert_eq!(c, "\"nome\" LIKE '%x%' ESCAPE '\\'");
        assert_eq!(as_number("1e3"), Some("1e3"));
        assert_eq!(as_number("1;drop"), None);
        assert_eq!(as_number("inf"), None);
    }
}
