//! Moving data in: CSV import and copying tables between connections.
//!
//! Both write plain multi-row `INSERT`s with literals, so the same code
//! works on every database and needs no driver-specific bulk API. Values
//! are written for the target column's type: numbers bare, booleans as the
//! target spells them, binary as hex, dates in a form the target parses.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::design::{ColumnDesign, IndexDesign, TableDesign};
use crate::driver::{quote_ident, Pool, RowSink};
use crate::export::string_literal;
use crate::model::{ColumnInfo, ColumnMeta, DbError, TableDetails, ValueKind};
use crate::split::Dialect;

/// Rows per `INSERT`.
pub const BATCH_ROWS: usize = 500;
/// SQLite refuses statements over 1 MB by default; stay well under.
pub const BATCH_BYTES: usize = 256 * 1024;

// ------------------------------------------------------------------- csv

#[derive(Debug, Clone, Deserialize, TS, Default)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase", default)]
pub struct CsvOptions {
    /// One character; empty means "find out".
    pub delimiter: Option<String>,
    /// The quote character, `"` when empty.
    pub quote: Option<String>,
    /// The first line holds the column names.
    #[ts(as = "Option<bool>", optional)]
    pub header: bool,
    /// Text that stands for NULL, such as `NULL` or `\N`.
    pub null_text: Option<String>,
    /// An empty field is NULL.
    #[ts(as = "Option<bool>", optional)]
    pub empty_is_null: bool,
    /// Trim spaces around each value.
    #[ts(as = "Option<bool>", optional)]
    pub trim: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum GuessedType {
    Integer,
    Decimal,
    Boolean,
    Date,
    Timestamp,
    Text,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CsvColumn {
    pub name: String,
    pub guessed: GuessedType,
    /// The type a new table would get in this connection's database.
    pub sql_type: String,
    /// Some value was NULL or empty.
    pub has_null: bool,
    pub max_length: usize,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct CsvPreview {
    pub delimiter: String,
    pub columns: Vec<CsvColumn>,
    /// The first rows, after the NULL rules.
    pub rows: Vec<Vec<Option<String>>>,
    /// Data rows, without the header.
    pub total_rows: usize,
}

/// Picks the delimiter that splits the first lines into the same number of
/// fields, preferring the one that gives the most fields.
pub fn detect_delimiter(text: &str) -> char {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(20)
        .collect();
    let mut best = (',', 0usize, false);
    for d in [',', ';', '\t', '|'] {
        let counts: Vec<usize> = lines.iter().map(|l| count_outside_quotes(l, d)).collect();
        let first = counts.first().copied().unwrap_or(0);
        let steady = first > 0 && counts.iter().all(|&c| c == first);
        let better = match (steady, best.2) {
            (true, false) => true,
            (false, true) => false,
            _ => first > best.1,
        };
        if first > 0 && better {
            best = (d, first, steady);
        }
    }
    best.0
}

fn count_outside_quotes(line: &str, d: char) -> usize {
    let mut inside = false;
    line.chars()
        .filter(|&c| {
            if c == '"' {
                inside = !inside;
            }
            c == d && !inside
        })
        .count()
}

fn one_char(s: Option<&str>) -> Option<u8> {
    let s = s?;
    let s = if s == "\\t" { "\t" } else { s };
    (s.len() == 1).then(|| s.as_bytes()[0])
}

/// Delimiter, column names and rows of a CSV text.
type ParsedCsv = (char, Vec<String>, Vec<Vec<Option<String>>>);

/// Reads the whole text: the header names and the data rows, with the NULL
/// rules applied. Short rows get NULLs; extra fields are kept.
pub fn parse_csv(text: &str, o: &CsvOptions) -> Result<ParsedCsv, String> {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    let delim = one_char(o.delimiter.as_deref().filter(|s| !s.is_empty()))
        .map(|b| b as char)
        .unwrap_or_else(|| detect_delimiter(text));
    if !delim.is_ascii() {
        return Err(crate::i18n::tr(
            "O separador precisa ser um caractere simples, como vírgula ou ponto e vírgula.",
            "The separator must be a single simple character, such as a comma or semicolon.",
        )
        .into());
    }
    let quote = one_char(o.quote.as_deref().filter(|s| !s.is_empty())).unwrap_or(b'"');
    let mut rdr = csv::ReaderBuilder::new()
        .delimiter(delim as u8)
        .quote(quote)
        .has_headers(false)
        .flexible(true)
        .from_reader(text.as_bytes());
    let null_text = o.null_text.as_deref().filter(|s| !s.is_empty());
    let mut header: Option<Vec<String>> = None;
    let mut rows = Vec::new();
    for (n, rec) in rdr.records().enumerate() {
        let rec = rec.map_err(|e| crate::trf!("Linha {}: {e}", "Row {}: {e}", n + 1))?;
        if o.header && header.is_none() {
            header = Some(rec.iter().map(|s| s.trim().to_string()).collect());
            continue;
        }
        // A blank line reads as one empty field; skip it.
        if rec.len() == 1 && rec.get(0).is_some_and(|s| s.trim().is_empty()) {
            continue;
        }
        let row: Vec<Option<String>> = rec
            .iter()
            .map(|raw| {
                let v = if o.trim { raw.trim() } else { raw };
                if null_text == Some(v) || (o.empty_is_null && v.is_empty()) {
                    None
                } else {
                    Some(v.to_string())
                }
            })
            .collect();
        rows.push(row);
    }
    let width = rows
        .iter()
        .map(Vec::len)
        .chain(header.as_ref().map(Vec::len))
        .max()
        .unwrap_or(0);
    let mut names = header.unwrap_or_default();
    // Unnamed or repeated columns get a name of their own.
    let mut seen = std::collections::HashSet::new();
    for i in 0..width {
        let base = names
            .get(i)
            .filter(|s| !s.is_empty())
            .cloned()
            .unwrap_or_else(|| format!("coluna_{}", i + 1));
        let mut name = base.clone();
        let mut k = 2;
        while !seen.insert(name.to_lowercase()) {
            name = format!("{base}_{k}");
            k += 1;
        }
        if i < names.len() {
            names[i] = name;
        } else {
            names.push(name);
        }
    }
    names.truncate(width);
    for r in &mut rows {
        r.resize(width, None);
    }
    Ok((delim, names, rows))
}

fn is_int(s: &str) -> bool {
    let t = s.strip_prefix(['-', '+']).unwrap_or(s);
    !t.is_empty() && t.len() <= 18 && t.bytes().all(|b| b.is_ascii_digit())
}

/// `12.5`, `-0.25`; not `1,5` (could be a thousands separator) or `1e5`.
fn decimal_parts(s: &str) -> Option<(usize, usize)> {
    let t = s.strip_prefix(['-', '+']).unwrap_or(s);
    let (a, b) = t.split_once('.')?;
    let ok =
        !a.is_empty() && !b.is_empty() && a.bytes().chain(b.bytes()).all(|c| c.is_ascii_digit());
    ok.then(|| (a.trim_start_matches('0').len().max(1), b.len()))
}

fn is_bool(s: &str) -> bool {
    matches!(
        s.to_lowercase().as_str(),
        "true" | "false" | "sim" | "não" | "nao" | "yes" | "no"
    )
}

/// `32,90` or `1.234,56` (the Brazilian way, from Excel) as `32.90` / `1234.56`.
pub fn comma_decimal(s: &str) -> Option<String> {
    let (sign, t) = match s.strip_prefix('-') {
        Some(t) => ("-", t),
        None => ("", s.strip_prefix('+').unwrap_or(s)),
    };
    let (int, frac) = t.split_once(',')?;
    if int.is_empty() || frac.is_empty() || !frac.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let groups: Vec<&str> = int.split('.').collect();
    let ok = groups[0].len() <= if groups.len() > 1 { 3 } else { usize::MAX }
        && !groups[0].is_empty()
        && groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit()))
        && groups[1..].iter().all(|g| g.len() == 3);
    ok.then(|| format!("{sign}{}.{frac}", groups.concat()))
}

/// `31/01/2024` or `31/01/2024 10:20[:30]` (day first) as ISO text.
pub fn day_first_date(s: &str) -> Option<String> {
    let (date, time) = match s.split_once(' ') {
        Some((d, t)) => (d, Some(t.trim())),
        None => (s, None),
    };
    let mut parts = date.split('/');
    let (d, m, y) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some()
        || y.len() != 4
        || d.is_empty()
        || d.len() > 2
        || m.is_empty()
        || m.len() > 2
    {
        return None;
    }
    let (dn, mn): (u32, u32) = (d.parse().ok()?, m.parse().ok()?);
    if !(1..=31).contains(&dn) || !(1..=12).contains(&mn) || !y.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let iso = format!("{y}-{mn:02}-{dn:02}");
    match time {
        None => Some(iso),
        Some(t) => {
            let full = format!(
                "{iso} {}",
                if t.len() == 5 {
                    format!("{t}:00")
                } else {
                    t.to_string()
                }
            );
            is_timestamp(&full).then_some(full)
        }
    }
}

fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

/// `2024-01-31 10:20`, `2024-01-31T10:20:30.5`, with an optional zone.
fn is_timestamp(s: &str) -> bool {
    if s.len() < 16 || !is_date(&s[..10]) {
        return false;
    }
    let sep = s.as_bytes()[10];
    let rest = &s[11..];
    let time_len = rest
        .find(|c: char| !(c.is_ascii_digit() || c == ':' || c == '.'))
        .unwrap_or(rest.len());
    let (time, zone) = rest.split_at(time_len);
    let zone_ok = zone.is_empty()
        || zone == "Z"
        || ((zone.starts_with('+') || zone.starts_with('-'))
            && zone[1..].bytes().all(|b| b.is_ascii_digit() || b == b':'));
    (sep == b' ' || sep == b'T') && time.len() >= 5 && time.as_bytes()[2] == b':' && zone_ok
}

/// The narrowest type that fits every value of a column.
pub fn guess(values: &[Option<&str>]) -> (GuessedType, usize, usize) {
    let mut kind: Option<GuessedType> = None;
    let (mut int_digits, mut scale) = (1usize, 0usize);
    for v in values.iter().flatten() {
        if v.is_empty() {
            continue;
        }
        let this = if is_int(v) {
            int_digits = int_digits.max(
                v.trim_start_matches(['-', '+'])
                    .trim_start_matches('0')
                    .len(),
            );
            GuessedType::Integer
        } else if let Some((a, b)) =
            decimal_parts(v).or_else(|| comma_decimal(v).and_then(|c| decimal_parts(&c)))
        {
            int_digits = int_digits.max(a);
            scale = scale.max(b);
            GuessedType::Decimal
        } else if is_bool(v) {
            GuessedType::Boolean
        } else if is_date(v) {
            GuessedType::Date
        } else if is_timestamp(v) {
            GuessedType::Timestamp
        } else if let Some(iso) = day_first_date(v) {
            if iso.len() == 10 {
                GuessedType::Date
            } else {
                GuessedType::Timestamp
            }
        } else {
            GuessedType::Text
        };
        kind = Some(match (kind, this) {
            (None, t) => t,
            (Some(a), b) if a == b => a,
            (Some(GuessedType::Integer), GuessedType::Decimal)
            | (Some(GuessedType::Decimal), GuessedType::Integer) => GuessedType::Decimal,
            (Some(GuessedType::Date), GuessedType::Timestamp)
            | (Some(GuessedType::Timestamp), GuessedType::Date) => GuessedType::Timestamp,
            _ => GuessedType::Text,
        });
        if kind == Some(GuessedType::Text) {
            break;
        }
    }
    (kind.unwrap_or(GuessedType::Text), int_digits, scale)
}

/// The column type for a guessed type in `d`.
pub fn sql_type(
    g: GuessedType,
    int_digits: usize,
    scale: usize,
    max_len: usize,
    d: Dialect,
) -> String {
    let precision = (int_digits + scale).max(1);
    match (g, d) {
        (GuessedType::Integer, Dialect::Sqlite) => "INTEGER".into(),
        (GuessedType::Integer, Dialect::Clickhouse) => "Int64".into(),
        (GuessedType::Integer, _) => "bigint".into(),
        (GuessedType::Decimal, Dialect::Postgres) => "numeric".into(),
        (GuessedType::Decimal, Dialect::Mysql) => {
            format!("decimal({},{})", (precision + 4).min(65), scale.min(30))
        }
        (GuessedType::Decimal, Dialect::Sqlite) => "NUMERIC".into(),
        (GuessedType::Decimal, Dialect::Clickhouse) => {
            format!("Decimal({}, {})", (precision + 4).min(76), scale.min(76))
        }
        (GuessedType::Boolean, Dialect::Sqlite) => "INTEGER".into(),
        (GuessedType::Boolean, Dialect::Clickhouse) => "Bool".into(),
        (GuessedType::Boolean, _) => "boolean".into(),
        (GuessedType::Date, Dialect::Sqlite) => "TEXT".into(),
        (GuessedType::Date, Dialect::Clickhouse) => "Date32".into(),
        (GuessedType::Date, _) => "date".into(),
        (GuessedType::Timestamp, Dialect::Postgres) => "timestamp".into(),
        (GuessedType::Timestamp, Dialect::Mysql) => "datetime(6)".into(),
        (GuessedType::Timestamp, Dialect::Sqlite) => "TEXT".into(),
        (GuessedType::Timestamp, Dialect::Clickhouse) => "DateTime64(6)".into(),
        (GuessedType::Text, Dialect::Postgres) => "text".into(),
        (GuessedType::Text, Dialect::Mysql) if max_len <= 255 => "varchar(255)".into(),
        (GuessedType::Text, Dialect::Mysql) if max_len <= 16_000 => "text".into(),
        (GuessedType::Text, Dialect::Mysql) => "longtext".into(),
        (GuessedType::Text, Dialect::Sqlite) => "TEXT".into(),
        (GuessedType::Text, Dialect::Clickhouse) => "String".into(),
    }
}

/// Column names, guessed types and the first rows of a CSV text.
pub fn preview(
    text: &str,
    o: &CsvOptions,
    d: Dialect,
    sample: usize,
) -> Result<CsvPreview, String> {
    let (delim, names, rows) = parse_csv(text, o)?;
    let columns = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let values: Vec<Option<&str>> = rows.iter().map(|r| r[i].as_deref()).collect();
            let (g, digits, scale) = guess(&values);
            let max_length = values
                .iter()
                .flatten()
                .map(|v| v.chars().count())
                .max()
                .unwrap_or(0);
            CsvColumn {
                name: name.clone(),
                guessed: g,
                sql_type: sql_type(g, digits, scale, max_length, d),
                has_null: values.iter().any(|v| v.is_none_or(str::is_empty)),
                max_length,
            }
        })
        .collect();
    Ok(CsvPreview {
        delimiter: if delim == '\t' {
            "\\t".into()
        } else {
            delim.to_string()
        },
        columns,
        total_rows: rows.len(),
        rows: rows.into_iter().take(sample).collect(),
    })
}

// ----------------------------------------------------------- type families

/// What a column holds, independent of how each database spells it.
#[derive(Debug, Clone, PartialEq)]
pub enum Family {
    SmallInt,
    Int,
    BigInt,
    Decimal(Option<(u32, u32)>),
    Real,
    Double,
    Bool,
    Varchar(Option<u32>),
    Char(u32),
    Text,
    Date,
    Time,
    Timestamp,
    TimestampTz,
    Json,
    Uuid,
    Binary,
}

fn args(t: &str) -> Vec<u32> {
    t.split_once('(')
        .and_then(|(_, r)| r.split_once(')'))
        .map(|(a, _)| a.split(',').filter_map(|x| x.trim().parse().ok()).collect())
        .unwrap_or_default()
}

/// Strips ClickHouse's `Nullable(...)` and `LowCardinality(...)`.
fn unwrap_ch(t: &str) -> &str {
    let mut t = t.trim();
    for w in ["Nullable(", "LowCardinality("] {
        if let Some(inner) = t.strip_prefix(w).and_then(|r| r.strip_suffix(')')) {
            t = inner.trim();
        }
    }
    for w in ["Nullable(", "LowCardinality("] {
        if let Some(inner) = t.strip_prefix(w).and_then(|r| r.strip_suffix(')')) {
            t = inner.trim();
        }
    }
    t
}

/// Reads a type name from any of the four databases.
pub fn family(data_type: &str) -> Family {
    let raw = unwrap_ch(data_type);
    let t = raw.to_ascii_lowercase();
    let base = t
        .split('(')
        .next()
        .unwrap_or("")
        .trim()
        .trim_end_matches(" zerofill")
        .trim_end_matches(" unsigned")
        .trim_end_matches(" signed");
    let unsigned = t.contains("unsigned");
    let a = args(&t);
    if t.ends_with("[]")
        || base.starts_with("array")
        || base.starts_with("map")
        || base.starts_with("tuple")
    {
        return Family::Text;
    }
    match base {
        "int8" if raw.starts_with("Int8") => Family::SmallInt,
        "smallint" | "int2" | "smallserial" | "int16" | "uint8" => {
            if unsigned {
                Family::Int
            } else {
                Family::SmallInt
            }
        }
        // MySQL's boolean; its driver reads it as true/false too.
        "tinyint" if a.first() == Some(&1) => Family::Bool,
        "tinyint" | "year" => Family::SmallInt,
        "mediumint" => Family::Int,
        "integer" | "int" | "int4" | "serial" | "int32" | "uint16" => {
            if unsigned {
                Family::BigInt
            } else {
                Family::Int
            }
        }
        "bigint" | "int8" | "bigserial" | "int64" | "uint32" | "uint64" | "int128" | "uint128"
        | "int256" | "uint256" => {
            if base == "uint64"
                || base.ends_with("128")
                || base.ends_with("256")
                || (base == "bigint" && unsigned)
            {
                Family::Decimal(Some((38, 0)))
            } else {
                Family::BigInt
            }
        }
        "numeric" | "decimal" | "decimal32" | "decimal64" | "decimal128" | "decimal256"
        | "money" => {
            match a.as_slice() {
                [p, s] => Family::Decimal(Some((*p, *s))),
                [p] if base == "numeric" || base == "decimal" => Family::Decimal(Some((*p, 0))),
                // DecimalN(S): N is the size, S the scale.
                [s] => Family::Decimal(Some((38, *s))),
                _ => Family::Decimal(None),
            }
        }
        "real" | "float4" | "float32" | "float" => Family::Real,
        "double precision" | "double" | "float8" | "float64" => Family::Double,
        "boolean" | "bool" | "bit" if base != "bit" || a.first().is_none_or(|n| *n == 1) => {
            Family::Bool
        }
        "character varying" | "varchar" | "nvarchar" | "varchar2" => {
            Family::Varchar(a.first().copied())
        }
        "character" | "char" | "nchar" | "bpchar" => Family::Char(a.first().copied().unwrap_or(1)),
        "fixedstring" => Family::Char(a.first().copied().unwrap_or(1)),
        "date" | "date32" => Family::Date,
        "time" | "time without time zone" | "timetz" | "time with time zone" => Family::Time,
        "timestamp" | "timestamp without time zone" | "datetime" | "datetime64" => {
            if base == "timestamp" && !t.contains("without") && t.contains("with time zone") {
                Family::TimestampTz
            } else if base == "datetime" || base == "datetime64" {
                // ClickHouse DateTime is a point in time; MySQL DATETIME isn't.
                if raw.starts_with("DateTime") {
                    Family::TimestampTz
                } else {
                    Family::Timestamp
                }
            } else {
                Family::Timestamp
            }
        }
        "timestamptz" | "timestamp with time zone" => Family::TimestampTz,
        "json" | "jsonb" | "object" => Family::Json,
        "uuid" => Family::Uuid,
        "bytea" | "blob" | "tinyblob" | "mediumblob" | "longblob" | "binary" | "varbinary" => {
            Family::Binary
        }
        _ if t.starts_with("timestamp")
            && t.contains("with time zone")
            && !t.contains("without") =>
        {
            Family::TimestampTz
        }
        _ if t.starts_with("timestamp") => Family::Timestamp,
        _ if t.starts_with("time") => Family::Time,
        _ => Family::Text,
    }
}

/// How `d` spells a family. `keyed` columns (in a key or an index) can't be
/// TEXT in MySQL, so they get a bounded varchar there.
pub fn render(f: &Family, d: Dialect, keyed: bool) -> String {
    use Family::*;
    match d {
        Dialect::Postgres => match f {
            SmallInt => "smallint".into(),
            Int => "integer".into(),
            BigInt => "bigint".into(),
            Decimal(Some((p, s))) if *p > 0 && *p <= 1000 => format!("numeric({p},{s})"),
            Decimal(_) => "numeric".into(),
            Real => "real".into(),
            Double => "double precision".into(),
            Bool => "boolean".into(),
            Varchar(Some(n)) => format!("varchar({n})"),
            Varchar(None) | Text => "text".into(),
            Char(n) => format!("char({n})"),
            Date => "date".into(),
            Time => "time".into(),
            Timestamp => "timestamp".into(),
            TimestampTz => "timestamptz".into(),
            Json => "jsonb".into(),
            Uuid => "uuid".into(),
            Binary => "bytea".into(),
        },
        Dialect::Mysql => match f {
            SmallInt => "smallint".into(),
            Int => "int".into(),
            BigInt => "bigint".into(),
            Decimal(Some((p, s))) => {
                format!("decimal({},{})", (*p).clamp(1, 65), (*s).min(30).min(*p))
            }
            Decimal(None) => "decimal(65,10)".into(),
            Real => "float".into(),
            Double => "double".into(),
            Bool => "tinyint(1)".into(),
            Varchar(Some(n)) if *n <= 16_000 => format!("varchar({n})"),
            Varchar(_) | Text if keyed => "varchar(255)".into(),
            Varchar(_) | Text => "longtext".into(),
            Char(n) => format!("char({})", (*n).min(255)),
            Date => "date".into(),
            Time => "time(6)".into(),
            Timestamp | TimestampTz => "datetime(6)".into(),
            Json => "json".into(),
            Uuid => "char(36)".into(),
            Binary if keyed => "varbinary(255)".into(),
            Binary => "longblob".into(),
        },
        Dialect::Sqlite => match f {
            SmallInt | Int | BigInt | Bool => "INTEGER".into(),
            Decimal(_) => "NUMERIC".into(),
            Real | Double => "REAL".into(),
            Binary => "BLOB".into(),
            _ => "TEXT".into(),
        },
        Dialect::Clickhouse => match f {
            SmallInt => "Int16".into(),
            Int => "Int32".into(),
            BigInt => "Int64".into(),
            Decimal(Some((p, s))) if *p >= 1 && *p <= 76 => {
                format!("Decimal({p}, {})", (*s).min(*p))
            }
            Decimal(_) => "Decimal(38, 10)".into(),
            Real => "Float32".into(),
            Double => "Float64".into(),
            Bool => "Bool".into(),
            Char(n) => format!("FixedString({n})"),
            Date => "Date32".into(),
            Time => "String".into(),
            Timestamp | TimestampTz => "DateTime64(6)".into(),
            Uuid => "UUID".into(),
            _ => "String".into(),
        },
    }
}

// -------------------------------------------------------------- literals

/// Hex digits of a binary value as each driver shows it: `\x01ff` (PG),
/// `0x01FF` (MySQL), `X'01FF'` (SQLite).
pub fn binary_hex(s: &str) -> Option<&str> {
    let h = s
        .strip_prefix("\\x")
        .or_else(|| s.strip_prefix("0x"))
        .or_else(|| s.strip_prefix("X'").and_then(|r| r.strip_suffix('\'')))?;
    (h.len() % 2 == 0 && h.bytes().all(|b| b.is_ascii_hexdigit())).then_some(h)
}

fn plain_number(s: &str) -> bool {
    let t = s.strip_prefix('-').unwrap_or(s);
    !t.is_empty()
        && t.bytes().next().is_some_and(|b| b.is_ascii_digit())
        && t.bytes()
            .all(|b| b.is_ascii_digit() || b"eE.+-".contains(&b))
        && t.parse::<f64>().is_ok_and(f64::is_finite)
}

/// `+00` → `+00:00` and `Z` → `+00:00`, the zone forms MySQL reads.
fn mysql_datetime(s: &str) -> String {
    let s = s.replacen('T', " ", 1);
    if let Some(head) = s.strip_suffix('Z') {
        return format!("{head}+00:00");
    }
    let b = s.as_bytes();
    if b.len() > 19 {
        let tail = &s[s.len() - 3..];
        if (tail.starts_with('+') || tail.starts_with('-'))
            && tail[1..].bytes().all(|c| c.is_ascii_digit())
        {
            return format!("{s}:00");
        }
    }
    s
}

/// `32,90` into a number column becomes `32.90`, and `31/01/2024` into a
/// date column `2024-01-31`: what Excel writes in Portuguese.
fn local_form(s: String, f: &Family, numeric: bool) -> String {
    if numeric && !plain_number(&s) {
        if let Some(c) = comma_decimal(s.trim()) {
            return c;
        }
    }
    if matches!(f, Family::Date | Family::Timestamp | Family::TimestampTz) {
        if let Some(iso) = day_first_date(s.trim()) {
            return iso;
        }
    }
    s
}

/// A value as an SQL literal for a target column of family `f`.
pub fn literal_for(v: &Value, f: &Family, d: Dialect) -> String {
    let s = match v {
        Value::Null => return "NULL".into(),
        Value::Bool(b) => {
            return match (d, f) {
                (Dialect::Postgres | Dialect::Clickhouse, Family::Bool) => {
                    if *b { "TRUE" } else { "FALSE" }.into()
                }
                (
                    Dialect::Postgres,
                    Family::Text | Family::Varchar(_) | Family::Char(_) | Family::Json,
                ) => {
                    format!("'{b}'")
                }
                _ => if *b { "1" } else { "0" }.into(),
            }
        }
        Value::Number(n) => n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let numeric = matches!(
        f,
        Family::SmallInt
            | Family::Int
            | Family::BigInt
            | Family::Decimal(_)
            | Family::Real
            | Family::Double
    );
    let s = local_form(s, f, numeric);
    match f {
        _ if numeric && plain_number(&s) => s,
        // MySQL keeps booleans as tinyint(1).
        _ if numeric && s.eq_ignore_ascii_case("true") => "1".into(),
        _ if numeric && s.eq_ignore_ascii_case("false") => "0".into(),
        Family::Bool => {
            let yes = matches!(
                s.to_ascii_lowercase().as_str(),
                "true" | "t" | "1" | "yes" | "y" | "sim" | "s" | "on"
            );
            let no = matches!(
                s.to_ascii_lowercase().as_str(),
                "false" | "f" | "0" | "no" | "n" | "não" | "nao" | "off"
            );
            match (yes || no, d) {
                (false, _) => string_literal(&s, d),
                (true, Dialect::Postgres | Dialect::Clickhouse) => {
                    if yes { "TRUE" } else { "FALSE" }.into()
                }
                (true, _) => if yes { "1" } else { "0" }.into(),
            }
        }
        Family::Binary => match binary_hex(&s) {
            Some(h) => match d {
                Dialect::Postgres => format!("'\\x{h}'::bytea"),
                Dialect::Mysql | Dialect::Sqlite => format!("X'{h}'"),
                Dialect::Clickhouse => format!("unhex('{h}')"),
            },
            None => string_literal(&s, d),
        },
        Family::Timestamp | Family::TimestampTz if d == Dialect::Mysql => {
            string_literal(&mysql_datetime(&s), d)
        }
        _ => string_literal(&s, d),
    }
}

/// A value as a TabSeparated field. ClickHouse reads this format strictly:
/// text that isn't a number fails in a number column. VALUES, by contrast,
/// quietly turns it into NULL.
pub fn tsv_for(v: &Value, f: &Family) -> String {
    let s = match v {
        Value::Null => return "\\N".into(),
        Value::Bool(b) => {
            return match f {
                Family::Bool | Family::Text | Family::Varchar(_) => b.to_string(),
                _ => if *b { "1" } else { "0" }.into(),
            }
        }
        Value::Number(n) => return n.to_string(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let numeric = matches!(
        f,
        Family::SmallInt
            | Family::Int
            | Family::BigInt
            | Family::Decimal(_)
            | Family::Real
            | Family::Double
    );
    let s = local_form(s, f, numeric);
    let lower = s.to_lowercase();
    if numeric && (lower == "true" || lower == "false") {
        return if lower == "true" { "1" } else { "0" }.into();
    }
    if *f == Family::Bool {
        if matches!(
            lower.as_str(),
            "true" | "t" | "1" | "yes" | "y" | "sim" | "s" | "on"
        ) {
            return "true".into();
        }
        if matches!(
            lower.as_str(),
            "false" | "f" | "0" | "no" | "n" | "não" | "nao" | "off"
        ) {
            return "false".into();
        }
    }
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\0' => out.push_str("\\0"),
            _ => out.push(c),
        }
    }
    out
}

/// `INSERT INTO t (cols) VALUES `. ClickHouse gets TabSeparated rows
/// instead, read with the setting that takes dates and times in any
/// common form.
pub fn insert_head(table: &str, columns: &[String], d: Dialect) -> String {
    let cols: Vec<String> = columns.iter().map(|c| quote_ident(c, d)).collect();
    if d == Dialect::Clickhouse {
        format!(
            "INSERT INTO {table} ({}) SETTINGS date_time_input_format = 'best_effort' FORMAT TabSeparated\n",
            cols.join(", ")
        )
    } else {
        format!("INSERT INTO {table} ({}) VALUES ", cols.join(", "))
    }
}

/// Collects rows into `INSERT` statements of a bounded size.
pub struct Batcher {
    head: String,
    families: Vec<Family>,
    dialect: Dialect,
    sql: String,
    rows: usize,
}

impl Batcher {
    pub fn new(head: String, families: Vec<Family>, dialect: Dialect) -> Self {
        Batcher {
            sql: String::new(),
            head,
            families,
            dialect,
            rows: 0,
        }
    }

    /// Adds a row; gives a statement to run when the batch is full.
    pub fn push(&mut self, row: &[Value]) -> Option<(String, usize)> {
        if self.dialect == Dialect::Clickhouse {
            if self.rows == 0 {
                self.sql.push_str(&self.head);
            }
            for (i, f) in self.families.iter().enumerate() {
                if i > 0 {
                    self.sql.push('\t');
                }
                self.sql
                    .push_str(&tsv_for(row.get(i).unwrap_or(&Value::Null), f));
            }
            self.sql.push('\n');
            self.rows += 1;
            return (self.rows >= BATCH_ROWS * 10 || self.sql.len() >= BATCH_BYTES * 8)
                .then(|| self.take());
        }
        self.sql
            .push_str(if self.rows == 0 { &self.head } else { ",\n" });
        self.sql.push('(');
        for (i, f) in self.families.iter().enumerate() {
            if i > 0 {
                self.sql.push_str(", ");
            }
            let v = row.get(i).unwrap_or(&Value::Null);
            self.sql.push_str(&literal_for(v, f, self.dialect));
        }
        self.sql.push(')');
        self.rows += 1;
        (self.rows >= BATCH_ROWS || self.sql.len() >= BATCH_BYTES).then(|| self.take())
    }

    /// The rows not yet given out.
    pub fn flush(&mut self) -> Option<(String, usize)> {
        (self.rows > 0).then(|| self.take())
    }

    fn take(&mut self) -> (String, usize) {
        let n = self.rows;
        self.rows = 0;
        (std::mem::take(&mut self.sql), n)
    }
}

// -------------------------------------------------------------- copying

/// The table `copy_design` makes on the target: the same columns with the
/// target's types, the primary key and plain indexes. Foreign keys,
/// triggers, defaults from another database and automatic numbering stay
/// behind.
pub fn copy_design(
    src: &TableDetails,
    from: Dialect,
    schema: &str,
    name: &str,
    to: Dialect,
) -> TableDesign {
    let pk: Vec<String> = src
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.clone())
        .collect();
    let plain_indexes: Vec<_> = src
        .indexes
        .iter()
        .filter(|i| !i.primary && i.definition.is_none() && !i.columns.is_empty())
        // Indexes kept for constraints or ClickHouse's sort key aren't ours.
        .filter(|i| {
            !i.name.starts_with("sqlite_autoindex") && i.name != "ORDER BY" && i.name != "PRIMARY"
        })
        .filter(|i| {
            i.columns
                .iter()
                .all(|c| src.columns.iter().any(|x| &x.name == c))
        })
        .collect();
    let keyed = |c: &ColumnMeta| {
        pk.contains(&c.name) || plain_indexes.iter().any(|i| i.columns.contains(&c.name))
    };
    let columns = src
        .columns
        .iter()
        .map(|c| {
            let same = from == to;
            let data_type = if same {
                c.data_type.clone()
            } else {
                render(&family(&c.data_type), to, keyed(c))
            };
            let generated = c.extra.as_deref().is_some_and(|e| {
                let e = e.to_ascii_lowercase();
                e.contains("identity")
                    || e.contains("auto_increment")
                    || e.contains("generated")
                    || e.contains("serial")
            });
            let default = c.default.clone().filter(|d| {
                same && !generated
                    && !d.contains("nextval(")
                    && !d.to_ascii_lowercase().contains("auto_increment")
            });
            ColumnDesign {
                original: None,
                name: c.name.clone(),
                data_type,
                nullable: c.nullable && !c.primary_key,
                default,
                comment: if to == Dialect::Sqlite {
                    None
                } else {
                    c.comment.clone()
                },
            }
        })
        .collect();
    let indexes = if to == Dialect::Clickhouse {
        vec![]
    } else {
        plain_indexes
            .iter()
            .map(|i| IndexDesign {
                original: None,
                name: format!("{name}_{}", i.columns.join("_"))
                    .chars()
                    .take(60)
                    .collect(),
                columns: i.columns.clone(),
                unique: i.unique,
            })
            .collect()
    };
    TableDesign {
        schema: schema.to_string(),
        original: None,
        name: name.to_string(),
        comment: if to == Dialect::Sqlite {
            None
        } else {
            src.comment.clone()
        },
        columns,
        primary_key: pk,
        indexes,
        foreign_keys: vec![],
    }
}

/// Families of the target columns, for the literals.
pub fn families(columns: &[ColumnMeta]) -> Vec<Family> {
    columns.iter().map(|c| family(&c.data_type)).collect()
}

/// Families from a result's columns when the target types aren't known.
pub fn families_from_info(columns: &[ColumnInfo]) -> Vec<Family> {
    columns
        .iter()
        .map(|c| match c.kind {
            ValueKind::Number => Family::Double,
            ValueKind::Bool => Family::Bool,
            ValueKind::Binary => Family::Binary,
            _ => family(&c.type_name),
        })
        .collect()
}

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
    d != Dialect::Clickhouse
}

fn undoes_ddl(d: Dialect) -> bool {
    matches!(d, Dialect::Postgres | Dialect::Sqlite)
}

fn empty_table(table: &str, d: Dialect) -> String {
    match d {
        Dialect::Clickhouse => format!("TRUNCATE TABLE {table}"),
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
pub async fn import_csv(pool: &Pool, a: &ImportArg) -> Result<TransferResult> {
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
    let table = format!("{}.{}", quote_ident(&a.schema, d), quote_ident(&a.table, d));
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
        match crate::design::create(&design, d) {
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

/// Runs the table's DDL, empties it if asked, and writes `rows` in batches,
/// in one transaction where the database has them.
#[allow(clippy::too_many_arguments)]
async fn run_writes(
    pool: &Pool,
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
    let mut batcher = Batcher::new(insert_head(table, columns, d), families, d);
    out.statements = ddl.clone();
    if replace && !created {
        out.statements.push(empty_table(table, d));
    }
    if dry_run {
        if let Some(first) = rows.first() {
            let mut b = Batcher::new(insert_head(table, columns, d), batcher.families.clone(), d);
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
            conn.run_simple(crate::edit::begin(d))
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
pub async fn copy_table(src: &Pool, dst: &Pool, a: &CopyArg, name: &str) -> TransferResult {
    let mut out = TransferResult::default();
    if let Err(e) = copy_table_inner(src, dst, a, name, &mut out).await {
        out.error = Some(db_error(format!("{e:#}")));
    }
    out
}

async fn copy_table_inner(
    src: &Pool,
    dst: &Pool,
    a: &CopyArg,
    name: &str,
    out: &mut TransferResult,
) -> Result<()> {
    let (from, to) = (src.dialect(), dst.dialect());
    let details = src.table_details(&a.source_schema, name).await?;
    let target = format!(
        "{}.{}",
        quote_ident(&a.target_schema, to),
        quote_ident(name, to)
    );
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
        let plan = crate::design::create(&design, to).map_err(|e| anyhow!(e))?;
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
        "SELECT {} FROM {}.{}",
        select_cols.join(", "),
        quote_ident(&a.source_schema, from),
        quote_ident(name, from)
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
    src: &Pool,
    dst: &Pool,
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
            conn.run_simple(crate::edit::begin(d))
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
            batcher: Batcher::new(insert_head(table, columns, d), families, d),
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn finds_the_delimiter() {
        assert_eq!(detect_delimiter("a;b;c\n1;2;3\n"), ';');
        assert_eq!(detect_delimiter("a,b\n\"x,y\",2\n"), ',');
        assert_eq!(detect_delimiter("a\tb\n1\t2"), '\t');
        // Decimal commas inside a semicolon file.
        assert_eq!(detect_delimiter("nome;preco\nA;1,50\nB;2,75"), ';');
    }

    #[test]
    fn reads_csv_with_header_nulls_and_short_rows() {
        let o = CsvOptions {
            header: true,
            empty_is_null: true,
            null_text: Some("NULL".into()),
            ..Default::default()
        };
        let (d, names, rows) = parse_csv(
            "\u{FEFF}id,nome,,nome\n1,\"Ana, a\",x\n2,NULL\n\n3,,,z,extra\n",
            &o,
        )
        .unwrap();
        assert_eq!(d, ',');
        assert_eq!(names, vec!["id", "nome", "coluna_3", "nome_2", "coluna_5"]);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0][1].as_deref(), Some("Ana, a"));
        assert_eq!(rows[1][1], None);
        assert_eq!(rows[1][4], None);
        assert_eq!(rows[2][3].as_deref(), Some("z"));
    }

    #[test]
    fn guesses_types() {
        let g = |v: &[&str]| guess(&v.iter().map(|s| Some(*s)).collect::<Vec<_>>()).0;
        assert_eq!(g(&["1", "-20", ""]), GuessedType::Integer);
        assert_eq!(g(&["1", "2.50"]), GuessedType::Decimal);
        assert_eq!(g(&["1,50", "1.234,56", "-0,5"]), GuessedType::Decimal);
        assert_eq!(guess(&[Some("1.234,56")]), (GuessedType::Decimal, 4, 2));
        assert_eq!(g(&["1,234,567"]), GuessedType::Text);
        assert_eq!(g(&["12.34,5"]), GuessedType::Text);
        assert_eq!(g(&["sim", "não", "Sim"]), GuessedType::Boolean);
        assert_eq!(g(&["31/01/2024", "01/02/2024"]), GuessedType::Date);
        assert_eq!(g(&["31/01/2024 10:20"]), GuessedType::Timestamp);
        assert_eq!(g(&["01/31/2024"]), GuessedType::Text);
        assert_eq!(g(&["true", "FALSE"]), GuessedType::Boolean);
        assert_eq!(
            g(&["2024-01-31", "2024-02-01 10:00:00"]),
            GuessedType::Timestamp
        );
        assert_eq!(g(&["2024-01-31T10:00:00Z"]), GuessedType::Timestamp);
        assert_eq!(g(&["007", "abc"]), GuessedType::Text);
        assert_eq!(
            guess(&[Some("12.345"), Some("1234.5")]),
            (GuessedType::Decimal, 4, 3)
        );
    }

    #[test]
    fn reads_type_families() {
        assert_eq!(family("character varying(120)"), Family::Varchar(Some(120)));
        assert_eq!(family("numeric(10,2)"), Family::Decimal(Some((10, 2))));
        assert_eq!(
            family("Nullable(Decimal(10, 2))"),
            Family::Decimal(Some((10, 2)))
        );
        assert_eq!(family("timestamp with time zone"), Family::TimestampTz);
        assert_eq!(family("timestamp without time zone"), Family::Timestamp);
        assert_eq!(family("tinyint(1)"), Family::Bool);
        assert_eq!(family("tinyint(4)"), Family::SmallInt);
        assert_eq!(family("int unsigned"), Family::BigInt);
        assert_eq!(family("bigint unsigned"), Family::Decimal(Some((38, 0))));
        assert_eq!(family("LowCardinality(String)"), Family::Text);
        assert_eq!(family("DateTime64(3)"), Family::TimestampTz);
        assert_eq!(family("datetime"), Family::Timestamp);
        assert_eq!(family("Int8"), Family::SmallInt);
        assert_eq!(family("int8"), Family::BigInt);
        assert_eq!(family("integer[]"), Family::Text);
        assert_eq!(family("bit(1)"), Family::Bool);
        assert_eq!(family("UInt64"), Family::Decimal(Some((38, 0))));
        assert_eq!(render(&Family::Text, Dialect::Mysql, true), "varchar(255)");
        assert_eq!(render(&Family::Text, Dialect::Mysql, false), "longtext");
    }

    #[test]
    fn writes_values_for_the_target() {
        let pg = Dialect::Postgres;
        assert_eq!(
            literal_for(&json!("12.50"), &Family::Decimal(None), pg),
            "12.50"
        );
        assert_eq!(
            literal_for(&json!("1,50"), &Family::Decimal(None), pg),
            "1.50"
        );
        assert_eq!(
            literal_for(&json!("1.234,56"), &Family::Double, pg),
            "1234.56"
        );
        assert_eq!(literal_for(&json!("1,50"), &Family::Text, pg), "'1,50'");
        assert_eq!(
            literal_for(&json!("31/01/2024"), &Family::Date, pg),
            "'2024-01-31'"
        );
        assert_eq!(
            literal_for(
                &json!("31/01/2024 10:20"),
                &Family::Timestamp,
                Dialect::Mysql
            ),
            "'2024-01-31 10:20:00'"
        );
        assert_eq!(
            literal_for(&json!("31/01/2024"), &Family::Text, pg),
            "'31/01/2024'"
        );
        assert_eq!(tsv_for(&json!("2,5"), &Family::Decimal(None)), "2.5");
        assert_eq!(tsv_for(&json!("Não"), &Family::Bool), "false");
        assert_eq!(literal_for(&json!("sim"), &Family::Bool, pg), "TRUE");
        assert_eq!(literal_for(&json!(1), &Family::Bool, Dialect::Mysql), "1");
        assert_eq!(
            literal_for(&json!(true), &Family::Bool, Dialect::Mysql),
            "1"
        );
        assert_eq!(
            literal_for(&json!("\\x01ff"), &Family::Binary, Dialect::Mysql),
            "X'01ff'"
        );
        assert_eq!(
            literal_for(&json!("0x01FF"), &Family::Binary, pg),
            "'\\x01FF'::bytea"
        );
        assert_eq!(
            literal_for(&json!("X'01'"), &Family::Binary, Dialect::Clickhouse),
            "unhex('01')"
        );
        assert_eq!(
            literal_for(
                &json!("2024-01-02 03:04:05.5+00"),
                &Family::TimestampTz,
                Dialect::Mysql
            ),
            "'2024-01-02 03:04:05.5+00:00'"
        );
        assert_eq!(
            literal_for(
                &json!("2024-01-02T03:04:05Z"),
                &Family::Timestamp,
                Dialect::Mysql
            ),
            "'2024-01-02 03:04:05+00:00'"
        );
        assert_eq!(literal_for(&Value::Null, &Family::Text, pg), "NULL");
        assert_eq!(tsv_for(&json!("a\tb\\c\n"), &Family::Text), "a\\tb\\\\c\\n");
        assert_eq!(tsv_for(&Value::Null, &Family::Int), "\\N");
        assert_eq!(tsv_for(&json!("sim"), &Family::Bool), "true");
        assert_eq!(tsv_for(&json!(true), &Family::Int), "1");
    }

    #[test]
    fn batches_by_rows() {
        let mut b = Batcher::new(
            "INSERT INTO t (a) VALUES ".into(),
            vec![Family::Int],
            Dialect::Postgres,
        );
        let mut out = vec![];
        for i in 0..BATCH_ROWS + 3 {
            if let Some(s) = b.push(&[json!(i)]) {
                out.push(s);
            }
        }
        out.extend(b.flush());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].1, BATCH_ROWS);
        assert_eq!(out[1].1, 3);
        assert!(out[1]
            .0
            .starts_with("INSERT INTO t (a) VALUES (500),\n(501)"));
    }
}
