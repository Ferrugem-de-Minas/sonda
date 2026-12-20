//! Export formats and SQL literals.
//!
//! An export streams rows from the driver into one of the sinks here, so a
//! result of millions of rows never sits in memory. The same literal rules
//! write `INSERT` statements and the changes made in the grid (`edit.rs`).

use std::io::Write;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::driver::{quote_ident, RowSink};
use crate::model::{ColumnInfo, ValueKind};
use crate::split::Dialect;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    #[default]
    Csv,
    Tsv,
    Json,
    Sql,
    Markdown,
    Xlsx,
    Html,
    Xml,
    Parquet,
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Csv => "csv",
            ExportFormat::Tsv => "tsv",
            ExportFormat::Json => "json",
            ExportFormat::Sql => "sql",
            ExportFormat::Markdown => "md",
            ExportFormat::Xlsx => "xlsx",
            ExportFormat::Html => "html",
            ExportFormat::Xml => "xml",
            ExportFormat::Parquet => "parquet",
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            ExportFormat::Csv => "text/csv; charset=utf-8",
            ExportFormat::Tsv => "text/tab-separated-values; charset=utf-8",
            ExportFormat::Json => "application/json",
            ExportFormat::Sql => "application/sql; charset=utf-8",
            ExportFormat::Markdown => "text/markdown; charset=utf-8",
            ExportFormat::Xlsx => {
                "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            }
            ExportFormat::Html => "text/html; charset=utf-8",
            ExportFormat::Xml => "application/xml; charset=utf-8",
            ExportFormat::Parquet => "application/vnd.apache.parquet",
        }
    }
}

/// Plain text of a cell, as the grid shows it.
fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Builds the sink for `format`. `table` names the target of `INSERT`s.
pub fn sink<'a, W: Write + Send + 'a>(
    format: ExportFormat,
    w: W,
    dialect: Dialect,
    table: &str,
) -> Box<dyn FinishSink + 'a> {
    match format {
        ExportFormat::Csv | ExportFormat::Tsv => Box::new(Delimited(
            csv::WriterBuilder::new()
                .delimiter(if format == ExportFormat::Tsv {
                    b'\t'
                } else {
                    b','
                })
                .from_writer(w),
        )),
        ExportFormat::Json => Box::new(Json {
            w,
            cols: vec![],
            nested: vec![],
            rows: 0,
        }),
        ExportFormat::Sql => Box::new(Inserts {
            w,
            dialect,
            target: table.to_string(),
            head: String::new(),
            cols: vec![],
        }),
        ExportFormat::Markdown => Box::new(Markdown { w }),
        ExportFormat::Xlsx => Box::new(Xlsx::new(w)),
        ExportFormat::Html => Box::new(Html {
            w,
            title: table.to_string(),
            numeric: vec![],
            started: false,
        }),
        ExportFormat::Xml => Box::new(Xml {
            w,
            root: xml_name(table.trim_matches(|c| c == '"' || c == '`')),
            names: vec![],
        }),
        ExportFormat::Parquet => Box::new(crate::parquet_out::Parquet::new(w)),
    }
}

/// A sink that has to write a closing part (JSON's `]`) and flush.
pub trait FinishSink: RowSink {
    fn finish(&mut self) -> Result<()>;
}

struct Delimited<W: Write>(csv::Writer<W>);

impl<W: Write + Send> RowSink for Delimited<W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        self.0
            .write_record(columns.iter().map(|c| c.name.as_str()))?;
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        self.0.write_record(cells.iter().map(text))?;
        Ok(())
    }
}
impl<W: Write + Send> FinishSink for Delimited<W> {
    fn finish(&mut self) -> Result<()> {
        self.0.flush()?;
        Ok(())
    }
}

struct Json<W: Write> {
    w: W,
    cols: Vec<String>,
    /// Columns holding JSON documents, written as nested JSON, not as text.
    nested: Vec<bool>,
    rows: u64,
}

impl<W: Write + Send> RowSink for Json<W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        // Repeated names (two `count` columns) would overwrite each other.
        let mut seen = std::collections::HashMap::<String, usize>::new();
        self.cols = columns
            .iter()
            .map(|c| {
                let n = seen.entry(c.name.clone()).or_insert(0);
                *n += 1;
                if *n == 1 {
                    c.name.clone()
                } else {
                    format!("{}_{}", c.name, n)
                }
            })
            .collect();
        self.nested = columns.iter().map(|c| c.kind == ValueKind::Json).collect();
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        self.w
            .write_all(if self.rows == 0 { b"[\n  {" } else { b",\n  {" })?;
        for (i, (name, v)) in self.cols.iter().zip(cells).enumerate() {
            if i > 0 {
                self.w.write_all(b", ")?;
            }
            serde_json::to_writer(&mut self.w, name)?;
            self.w.write_all(b": ")?;
            let doc = match v {
                Value::String(s) if self.nested.get(i) == Some(&true) => {
                    serde_json::from_str::<Value>(s).ok()
                }
                _ => None,
            };
            // Big integers arrive as text to keep every digit; JSON can
            // hold them as numbers.
            match v {
                _ if doc.is_some() => serde_json::to_writer(&mut self.w, &doc)?,
                Value::String(s) if is_json_number(s) => self.w.write_all(s.as_bytes())?,
                _ => serde_json::to_writer(&mut self.w, v)?,
            }
        }
        self.w.write_all(b"}")?;
        self.rows += 1;
        Ok(())
    }
}
impl<W: Write + Send> FinishSink for Json<W> {
    fn finish(&mut self) -> Result<()> {
        self.w
            .write_all(if self.rows == 0 { b"[]\n" } else { b"\n]\n" })?;
        self.w.flush()?;
        Ok(())
    }
}

/// Integers too big for a double come as strings; nothing else does.
fn is_json_number(s: &str) -> bool {
    let d = s.strip_prefix('-').unwrap_or(s);
    d.len() > 15 && d.bytes().all(|b| b.is_ascii_digit()) && !d.starts_with('0')
}

struct Inserts<W: Write> {
    w: W,
    dialect: Dialect,
    target: String,
    head: String,
    cols: Vec<ColumnInfo>,
}

impl<W: Write + Send> RowSink for Inserts<W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        let names: Vec<String> = columns
            .iter()
            .map(|c| quote_ident(&c.name, self.dialect))
            .collect();
        self.head = format!(
            "INSERT INTO {} ({}) VALUES (",
            self.target,
            names.join(", ")
        );
        self.cols = columns.to_vec();
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        let vals: Vec<String> = cells
            .iter()
            .zip(&self.cols)
            .map(|(v, c)| literal(v, Some(c), self.dialect))
            .collect();
        writeln!(self.w, "{}{});", self.head, vals.join(", "))?;
        Ok(())
    }
}
impl<W: Write + Send> FinishSink for Inserts<W> {
    fn finish(&mut self) -> Result<()> {
        self.w.flush()?;
        Ok(())
    }
}

struct Markdown<W: Write> {
    w: W,
}

fn md_cell(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('|', "\\|")
        .replace("\r\n", "<br>")
        .replace('\n', "<br>")
}

impl<W: Write + Send> RowSink for Markdown<W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        let names: Vec<String> = columns.iter().map(|c| md_cell(&c.name)).collect();
        writeln!(self.w, "| {} |", names.join(" | "))?;
        let rule: Vec<&str> = columns
            .iter()
            .map(|c| {
                if c.kind == ValueKind::Number {
                    "---:"
                } else {
                    "---"
                }
            })
            .collect();
        writeln!(self.w, "| {} |", rule.join(" | "))?;
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        let vals: Vec<String> = cells
            .iter()
            .map(|v| {
                if v.is_null() {
                    "NULL".into()
                } else {
                    md_cell(&text(v))
                }
            })
            .collect();
        writeln!(self.w, "| {} |", vals.join(" | "))?;
        Ok(())
    }
}
impl<W: Write + Send> FinishSink for Markdown<W> {
    fn finish(&mut self) -> Result<()> {
        self.w.flush()?;
        Ok(())
    }
}

// ------------------------------------------------------------------ excel

/// The most rows a sheet holds, header included.
const XLSX_MAX_ROWS: u32 = 1_048_576;
/// The most characters a cell holds.
const XLSX_MAX_TEXT: usize = 32_767;

/// Writes rows to temporary files as they come (constant memory) and the
/// zipped workbook to `w` at the end.
struct Xlsx<W: Write> {
    w: W,
    book: rust_xlsxwriter::Workbook,
    cols: Vec<ColumnInfo>,
    row: u32,
    bold: rust_xlsxwriter::Format,
}

impl<W: Write> Xlsx<W> {
    fn new(w: W) -> Self {
        Xlsx {
            w,
            book: rust_xlsxwriter::Workbook::new(),
            cols: vec![],
            row: 0,
            bold: rust_xlsxwriter::Format::new().set_bold(),
        }
    }
}

fn xlsx_text(s: &str) -> String {
    // Control characters other than tab and line breaks make Excel call the
    // file damaged.
    let clean: String = s
        .chars()
        .map(|c| {
            if c.is_control() && !matches!(c, '\t' | '\n' | '\r') {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect();
    if clean.chars().count() > XLSX_MAX_TEXT {
        clean.chars().take(XLSX_MAX_TEXT).collect()
    } else {
        clean
    }
}

impl<W: Write + Send> RowSink for Xlsx<W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        self.cols = columns.to_vec();
        let sheet = self.book.add_worksheet_with_constant_memory()?;
        sheet.set_name(crate::i18n::tr("Resultado", "Result"))?;
        for (i, c) in columns.iter().enumerate() {
            let i = i as u16;
            let width = (c.name.chars().count() + 2).clamp(10, 40) as f64;
            sheet.set_column_width(i, width)?;
            sheet.write_string_with_format(0, i, xlsx_text(&c.name), &self.bold)?;
        }
        sheet.set_freeze_panes(1, 0)?;
        self.row = 1;
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        if self.row >= XLSX_MAX_ROWS {
            anyhow::bail!(
                "{}", crate::trf!("O Excel aceita até 1.048.575 linhas por planilha. Exporte em CSV para resultados maiores.", "Excel accepts up to 1,048,575 rows per sheet. Export to CSV for larger results."
            ));
        }
        let sheet = self.book.worksheet_from_index(0)?;
        for (i, (v, c)) in cells.iter().zip(&self.cols).enumerate() {
            let i = i as u16;
            match v {
                Value::Null => {}
                Value::Bool(b) => {
                    sheet.write_boolean(self.row, i, *b)?;
                }
                Value::Number(n) => match n.as_f64() {
                    // Integers beyond 15 digits lose precision as numbers.
                    Some(f) if n.to_string().trim_start_matches('-').len() <= 15 => {
                        sheet.write_number(self.row, i, f)?;
                    }
                    _ => {
                        sheet.write_string(self.row, i, n.to_string())?;
                    }
                },
                Value::String(s)
                    if c.kind == ValueKind::Number
                        && is_plain_number(s)
                        && s.trim_start_matches('-').replace('.', "").len() <= 15 =>
                {
                    sheet.write_number(self.row, i, s.parse::<f64>()?)?;
                }
                Value::String(s) => {
                    sheet.write_string(self.row, i, xlsx_text(s))?;
                }
                other => {
                    sheet.write_string(self.row, i, xlsx_text(&other.to_string()))?;
                }
            }
        }
        self.row += 1;
        Ok(())
    }
}
impl<W: Write + Send> FinishSink for Xlsx<W> {
    fn finish(&mut self) -> Result<()> {
        if self.cols.is_empty() {
            self.book
                .add_worksheet()
                .set_name(crate::i18n::tr("Resultado", "Result"))?;
        }
        let bytes = self.book.save_to_buffer()?;
        self.w.write_all(&bytes)?;
        self.w.flush()?;
        Ok(())
    }
}

// ------------------------------------------------------------------- html

fn html_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

struct Html<W: Write> {
    w: W,
    title: String,
    numeric: Vec<bool>,
    started: bool,
}

impl<W: Write + Send> RowSink for Html<W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        self.numeric = columns
            .iter()
            .map(|c| c.kind == ValueKind::Number)
            .collect();
        self.started = true;
        let title = html_escape(self.title.trim_matches(|c| c == '"' || c == '`'));
        write!(
            self.w,
            "<!DOCTYPE html>\n<html lang=\"pt-BR\">\n<head>\n<meta charset=\"utf-8\">\n<title>{title}</title>\n<style>\n\
             body{{font:14px/1.4 system-ui,sans-serif;margin:24px;color:#1d2330}}\n\
             table{{border-collapse:collapse}}\n\
             th,td{{border:1px solid #d6dae3;padding:4px 8px;vertical-align:top;white-space:pre-wrap}}\n\
             th{{background:#f1f3f7;text-align:left;position:sticky;top:0}}\n\
             td.n{{text-align:right;font-variant-numeric:tabular-nums}}\n\
             td.null{{color:#9aa1ae;font-style:italic}}\n\
             </style>\n</head>\n<body>\n<table>\n<thead><tr>"
        )?;
        for c in columns {
            write!(self.w, "<th>{}</th>", html_escape(&c.name))?;
        }
        writeln!(self.w, "</tr></thead>\n<tbody>")?;
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        self.w.write_all(b"<tr>")?;
        for (i, v) in cells.iter().enumerate() {
            if v.is_null() {
                self.w.write_all(b"<td class=\"null\">NULL</td>")?;
            } else if self.numeric.get(i) == Some(&true) {
                write!(self.w, "<td class=\"n\">{}</td>", html_escape(&text(v)))?;
            } else {
                write!(self.w, "<td>{}</td>", html_escape(&text(v)))?;
            }
        }
        self.w.write_all(b"</tr>\n")?;
        Ok(())
    }
}
impl<W: Write + Send> FinishSink for Html<W> {
    fn finish(&mut self) -> Result<()> {
        if !self.started {
            self.header(&[])?;
        }
        self.w
            .write_all(b"</tbody>\n</table>\n</body>\n</html>\n")?;
        self.w.flush()?;
        Ok(())
    }
}

// -------------------------------------------------------------------- xml

/// A column or table name as an XML element name: letters, digits, `_`,
/// `-` and `.`, not starting with a digit or "xml".
fn xml_name(s: &str) -> String {
    let mut out: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let bad_start = out
        .chars()
        .next()
        .is_none_or(|c| c.is_ascii_digit() || matches!(c, '-' | '.'))
        || out.to_ascii_lowercase().starts_with("xml");
    if bad_start {
        out.insert(0, '_');
    }
    out
}

/// Text for XML 1.0, which can't hold most control characters even escaped.
fn xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' => out.push(c),
            '\r' => out.push_str("&#13;"),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => out.push('\u{FFFD}'),
            _ => out.push(c),
        }
    }
    out
}

/// One element per row and one per column, as other database tools write
/// it. A NULL leaves its column out, so it reads differently from ''.
struct Xml<W: Write> {
    w: W,
    root: String,
    names: Vec<String>,
}

impl<W: Write + Send> RowSink for Xml<W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        self.names = columns.iter().map(|c| xml_name(&c.name)).collect();
        write!(
            self.w,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{}>\n",
            self.root
        )?;
        Ok(())
    }
    fn row(&mut self, cells: &[Value]) -> Result<()> {
        self.w.write_all(b"  <DATA_RECORD>\n")?;
        for (name, v) in self.names.iter().zip(cells) {
            if !v.is_null() {
                writeln!(self.w, "    <{name}>{}</{name}>", xml_text(&text(v)))?;
            }
        }
        self.w.write_all(b"  </DATA_RECORD>\n")?;
        Ok(())
    }
}
impl<W: Write + Send> FinishSink for Xml<W> {
    fn finish(&mut self) -> Result<()> {
        if self.names.is_empty() {
            write!(
                self.w,
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<{}>\n",
                self.root
            )?;
        }
        writeln!(self.w, "</{}>", self.root)?;
        self.w.flush()?;
        Ok(())
    }
}

// ---------------------------------------------------------------- literals

/// Writes a value as an SQL literal for `dialect`.
///
/// Numbers stay bare only when they really are numbers; everything else is
/// quoted, and the server converts the quoted text to the column's type, as
/// it does for text typed by hand (dates, json, arrays, uuid, inet…).
pub fn literal(v: &Value, col: Option<&ColumnInfo>, dialect: Dialect) -> String {
    match v {
        Value::Null => "NULL".into(),
        Value::Bool(b) => match dialect {
            Dialect::Postgres | Dialect::Clickhouse => if *b { "TRUE" } else { "FALSE" }.into(),
            Dialect::Mysql | Dialect::Sqlite => if *b { "1" } else { "0" }.into(),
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
fn is_plain_number(s: &str) -> bool {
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
        Dialect::Postgres | Dialect::Sqlite => format!("'{}'", s.replace('\'', "''")),
        // Under NO_BACKSLASH_ESCAPES '\\' would keep both backslashes; hex
        // text reads the same in every sql_mode.
        Dialect::Mysql if s.contains('\\') || s.contains('\0') => {
            let hex: String = s.bytes().map(|b| format!("{b:02X}")).collect();
            format!("CONVERT(X'{hex}' USING utf8mb4)")
        }
        Dialect::Mysql => format!("'{}'", s.replace('\'', "''")),
        Dialect::Clickhouse => format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn col(kind: ValueKind) -> ColumnInfo {
        ColumnInfo {
            name: "c".into(),
            type_name: "t".into(),
            kind,
        }
    }

    fn run_bytes(format: ExportFormat, table: &str) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut sink = sink(format, &mut buf, Dialect::Postgres, table);
            let cols = vec![
                ColumnInfo {
                    name: "id".into(),
                    type_name: "int4".into(),
                    kind: ValueKind::Number,
                },
                ColumnInfo {
                    name: "nome <x>".into(),
                    type_name: "text".into(),
                    kind: ValueKind::Text,
                },
                ColumnInfo {
                    name: "1ok".into(),
                    type_name: "bool".into(),
                    kind: ValueKind::Bool,
                },
            ];
            sink.header(&cols).unwrap();
            sink.row(&[json!(1), json!("Ana & \"Bia\"\u{1}"), json!(true)])
                .unwrap();
            sink.row(&[json!("12345678901234567890"), Value::Null, json!(false)])
                .unwrap();
            sink.finish().unwrap();
        }
        buf
    }

    #[test]
    fn html_xml_and_excel() {
        let html = String::from_utf8(run_bytes(ExportFormat::Html, "\"vendas\"")).unwrap();
        assert!(html.contains("<title>vendas</title>"));
        assert!(html.contains("<th>nome &lt;x&gt;</th>"));
        assert!(html.contains("<td>Ana &amp; &quot;Bia&quot;\u{1}</td>"));
        assert!(html.contains("<td class=\"null\">NULL</td>"));
        assert!(html.trim_end().ends_with("</html>"));

        let xml = String::from_utf8(run_bytes(ExportFormat::Xml, "\"vendas\"")).unwrap();
        assert!(xml.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<vendas>"));
        assert!(xml.contains("<nome__x_>Ana &amp; \"Bia\"\u{FFFD}</nome__x_>"));
        assert!(xml.contains("<_1ok>true</_1ok>"));
        // NULL leaves the element out.
        assert_eq!(xml.matches("<nome__x_>").count(), 1);
        assert!(xml.trim_end().ends_with("</vendas>"));

        let xlsx = run_bytes(ExportFormat::Xlsx, "t");
        assert!(xlsx.starts_with(b"PK"));
        assert!(xlsx.len() > 1000);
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

    fn run(format: ExportFormat) -> String {
        let mut buf = vec![];
        {
            let mut s = sink(format, &mut buf, Dialect::Postgres, "public.t");
            s.header(&[
                ColumnInfo {
                    name: "id".into(),
                    type_name: "int8".into(),
                    kind: ValueKind::Number,
                },
                ColumnInfo {
                    name: "nome".into(),
                    type_name: "text".into(),
                    kind: ValueKind::Text,
                },
                ColumnInfo {
                    name: "id".into(),
                    type_name: "int8".into(),
                    kind: ValueKind::Number,
                },
            ])
            .unwrap();
            s.row(&[json!("9223372036854775807"), json!("a|b\nc"), json!(null)])
                .unwrap();
            s.row(&[json!(2), json!("O'Hara"), json!(1.5)]).unwrap();
            s.finish().unwrap();
        }
        String::from_utf8(buf).unwrap()
    }

    #[test]
    fn json_columns_export_as_nested_documents() {
        let mut buf = vec![];
        {
            let mut s = sink(ExportFormat::Json, &mut buf, Dialect::Postgres, "t");
            s.header(&[ColumnInfo {
                name: "doc".into(),
                type_name: "jsonb".into(),
                kind: ValueKind::Json,
            }])
            .unwrap();
            s.row(&[json!("{\"a\": [1, 2]}")]).unwrap();
            s.row(&[json!("not json")]).unwrap();
            s.row(&[json!(null)]).unwrap();
            s.finish().unwrap();
        }
        assert_eq!(
            String::from_utf8(buf).unwrap(),
            "[\n  {\"doc\": {\"a\":[1,2]}},\n  {\"doc\": \"not json\"},\n  {\"doc\": null}\n]\n"
        );
    }

    #[test]
    fn every_format_keeps_nulls_and_odd_text() {
        assert_eq!(
            run(ExportFormat::Csv),
            "id,nome,id\n9223372036854775807,\"a|b\nc\",\n2,O'Hara,1.5\n"
        );
        assert_eq!(
            run(ExportFormat::Tsv),
            "id\tnome\tid\n9223372036854775807\t\"a|b\nc\"\t\n2\tO'Hara\t1.5\n"
        );
        assert_eq!(
            run(ExportFormat::Json),
            "[\n  {\"id\": 9223372036854775807, \"nome\": \"a|b\\nc\", \"id_2\": null},\n  {\"id\": 2, \"nome\": \"O'Hara\", \"id_2\": 1.5}\n]\n"
        );
        assert_eq!(
            run(ExportFormat::Sql),
            "INSERT INTO public.t (id, nome, id) VALUES (9223372036854775807, 'a|b\nc', NULL);\nINSERT INTO public.t (id, nome, id) VALUES (2, 'O''Hara', 1.5);\n"
        );
        assert_eq!(
            run(ExportFormat::Markdown),
            "| id | nome | id |\n| ---: | --- | ---: |\n| 9223372036854775807 | a\\|b<br>c | NULL |\n| 2 | O'Hara | 1.5 |\n"
        );
    }
}
