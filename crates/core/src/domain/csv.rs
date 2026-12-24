//! Reading CSV text: the delimiter, the header and the type of each column.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::domain::sql::split::Dialect;
use crate::domain::transfer::{render, Family};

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

/// The delimiter of a file that may start with titles: the one that gives the same number of fields in the
/// most lines, whatever the first one has. The second value says how much of the lines agree, from 0 to 1.
pub fn detect_delimiter_below_titles(text: &str) -> (char, f64) {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(60)
        .collect();
    let mut best = (',', 0usize, 0usize);
    for d in [';', '\t', '|', ','] {
        let mut times = std::collections::BTreeMap::new();
        for n in lines.iter().map(|l| count_outside_quotes(l, d)) {
            if n > 0 {
                *times.entry(n).or_insert(0usize) += 1;
            }
        }
        let common = times.into_iter().map(|(n, t)| (t, n)).max();
        if let Some((t, n)) = common.filter(|&(t, n)| (t, n) > (best.1, best.2)) {
            best = (d, t, n);
        }
    }
    (best.0, best.1 as f64 / lines.len().max(1) as f64)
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
    // The databases reached through JDBC spell types as the copies do.
    if d.over_jdbc() {
        let f = match g {
            GuessedType::Integer => Family::BigInt,
            GuessedType::Decimal => {
                Family::Decimal(Some(((precision + 4).min(38) as u32, scale.min(38) as u32)))
            }
            GuessedType::Boolean => Family::Bool,
            GuessedType::Date => Family::Date,
            GuessedType::Timestamp => Family::Timestamp,
            GuessedType::Text if max_len <= 255 => Family::Varchar(Some(255)),
            GuessedType::Text => Family::Text,
        };
        return render(&f, d, false);
    }
    match (g, d) {
        (GuessedType::Integer, Dialect::Sqlite) => "INTEGER".into(),
        (GuessedType::Integer, Dialect::Clickhouse) => "Int64".into(),
        (_, Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive) => unreachable!(),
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

#[cfg(test)]
mod tests {
    use super::*;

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
}
