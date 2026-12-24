//! JSON and spreadsheet files turned into CSV text, so they go through the
//! same preview, type guessing and import as a CSV file. NULL is written as
//! [`NULL`], which the import is told to read back as NULL.

use std::collections::HashMap;
use std::io::Cursor;

use calamine::{open_workbook_auto_from_rs, Data, Reader};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

/// The text that stands for NULL in the CSV made here.
pub const NULL: &str = "\\N";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum SourceFormat {
    Json,
    Excel,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct Converted {
    pub csv: String,
    /// Sheets of a spreadsheet, in order.
    pub sheets: Vec<String>,
    /// The sheet that was read.
    pub sheet: Option<String>,
    pub rows: usize,
    /// Something the person should know, like where the rows were found.
    pub note: Option<String>,
}

fn write_csv(names: &[String], rows: &[Vec<Option<String>>]) -> Result<String, String> {
    let mut w = csv::WriterBuilder::new().from_writer(vec![]);
    w.write_record(names).map_err(|e| e.to_string())?;
    for r in rows {
        let rec: Vec<&str> = (0..names.len())
            .map(|i| r.get(i).and_then(|c| c.as_deref()).unwrap_or(NULL))
            .collect();
        w.write_record(rec).map_err(|e| e.to_string())?;
    }
    String::from_utf8(w.into_inner().map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

fn cell(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        Value::Bool(b) => Some(b.to_string()),
        Value::Number(n) => Some(n.to_string()),
        other => Some(other.to_string()),
    }
}

/// Reads a JSON file: a list of objects (the usual export of an API or a
/// database), a list of lists, an object that holds such a list, or one
/// object per line (NDJSON). Nested values are kept as JSON text.
pub fn from_json(text: &str) -> Result<Converted, String> {
    let text = text.trim_start_matches('\u{FEFF}').trim();
    if text.is_empty() {
        return Err(crate::i18n::tr("O arquivo está vazio.", "The file is empty.").into());
    }
    let mut note = None;
    let items: Vec<Value> = match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(a)) => a,
        Ok(Value::Object(o)) => {
            // An envelope like {"data": [...]}: the first list of objects inside.
            let inner = o.iter().find_map(|(k, v)| match v {
                Value::Array(a) if a.iter().any(Value::is_object) => Some((k.clone(), a.clone())),
                _ => None,
            });
            match inner {
                Some((k, a)) => {
                    note = Some(crate::trf!(
                        "As linhas vieram da lista \"{k}\".",
                        "The rows came from the list \"{k}\"."
                    ));
                    a
                }
                None => vec![Value::Object(o)],
            }
        }
        Ok(other) => vec![other],
        Err(whole) => {
            // One JSON value per line.
            let mut v = vec![];
            for (i, line) in text.lines().enumerate() {
                let line = line.trim();
                if line.is_empty() {
                    continue;
                }
                match serde_json::from_str::<Value>(line) {
                    Ok(x) => v.push(x),
                    Err(_) if i == 0 => {
                        return Err(crate::trf!(
                            "JSON inválido: {whole}",
                            "Invalid JSON: {whole}"
                        ))
                    }
                    Err(e) => {
                        return Err(crate::trf!(
                            "Linha {}: JSON inválido: {e}",
                            "Row {}: invalid JSON: {e}",
                            i + 1
                        ))
                    }
                }
            }
            if v.len() > 1 {
                note = Some(
                    crate::i18n::tr("Lido como um JSON por linha.", "Read as one JSON per line.")
                        .into(),
                );
            }
            v
        }
    };
    let mut names: Vec<String> = vec![];
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut rows: Vec<Vec<Option<String>>> = Vec::with_capacity(items.len());
    for item in &items {
        match item {
            Value::Object(o) => {
                let mut row = vec![None; names.len()];
                for (k, v) in o {
                    let i = *index.entry(k.clone()).or_insert_with(|| {
                        names.push(k.clone());
                        names.len() - 1
                    });
                    if row.len() <= i {
                        row.resize(i + 1, None);
                    }
                    row[i] = cell(v);
                }
                rows.push(row);
            }
            Value::Array(a) => {
                while names.len() < a.len() {
                    let n = format!("coluna_{}", names.len() + 1);
                    index.insert(n.clone(), names.len());
                    names.push(n);
                }
                rows.push(a.iter().map(cell).collect());
            }
            other => {
                if names.is_empty() {
                    names.push("valor".into());
                    index.insert("valor".into(), 0);
                }
                rows.push(vec![cell(other)]);
            }
        }
    }
    if names.is_empty() {
        return Err(crate::i18n::tr(
            "Não achei linhas no JSON.",
            "Couldn't find rows in the JSON.",
        )
        .into());
    }
    Ok(Converted {
        csv: write_csv(&names, &rows)?,
        sheets: vec![],
        sheet: None,
        rows: rows.len(),
        note,
    })
}

/// A date from Excel's day count (days since 1899-12-30), as text.
fn excel_date(serial: f64, with_time: bool) -> String {
    let days = serial.floor() as i64;
    // civil_from_days, from 1970-01-01.
    let z = days - 25_569 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let date = format!("{y:04}-{m:02}-{d:02}");
    if !with_time {
        return date;
    }
    let secs = ((serial - serial.floor()) * 86_400.0).round() as i64;
    format!(
        "{date} {:02}:{:02}:{:02}",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

pub(super) fn excel_cell(c: &Data) -> Option<String> {
    match c {
        Data::Empty | Data::Error(_) => None,
        Data::String(s) => Some(s.clone()),
        Data::Bool(b) => Some(b.to_string()),
        Data::Int(i) => Some(i.to_string()),
        Data::Float(f) => {
            if f.fract() == 0.0 && f.abs() < 1e15 {
                Some(format!("{}", *f as i64))
            } else {
                Some(f.to_string())
            }
        }
        Data::DateTime(d) => {
            let v = d.as_f64();
            Some(excel_date(v, v.fract() != 0.0))
        }
        Data::DateTimeIso(s) | Data::DurationIso(s) => Some(s.clone()),
    }
}

/// The sheets of an .xlsx, .xls, .xlsb or .ods file, the one that was read and its cells. With no sheet
/// named, the first one that has data.
pub(super) fn open_sheet(
    bytes: &[u8],
    sheet: Option<&str>,
) -> Result<(Vec<String>, String, calamine::Range<Data>), String> {
    let mut book = open_workbook_auto_from_rs(Cursor::new(bytes.to_vec())).map_err(|e| {
        crate::trf!(
            "Não deu para abrir a planilha: {e}",
            "Couldn't open the spreadsheet: {e}"
        )
    })?;
    let sheets = book.sheet_names().to_vec();
    if sheets.is_empty() {
        return Err(
            crate::i18n::tr("A planilha não tem abas.", "The spreadsheet has no sheets.").into(),
        );
    }
    let pick = match sheet.filter(|s| !s.is_empty()) {
        Some(s) if sheets.iter().any(|x| x == s) => s.to_string(),
        Some(s) => {
            return Err(crate::trf!(
                "A planilha não tem a aba {s}.",
                "The spreadsheet has no sheet {s}."
            ))
        }
        None => {
            let mut first = sheets[0].clone();
            for s in &sheets {
                if book.worksheet_range(s).is_ok_and(|r| !r.is_empty()) {
                    first = s.clone();
                    break;
                }
            }
            first
        }
    };
    let range = book.worksheet_range(&pick).map_err(|e| {
        crate::trf!(
            "Não deu para ler a aba {pick}: {e}",
            "Couldn't read the sheet {pick}: {e}"
        )
    })?;
    Ok((sheets, pick, range))
}

/// Reads one sheet; the first row is the header.
pub fn from_excel(bytes: &[u8], sheet: Option<&str>) -> Result<Converted, String> {
    let (sheets, pick, range) = open_sheet(bytes, sheet)?;
    let mut iter = range.rows();
    let head: Vec<String> = iter
        .next()
        .map(|r| {
            r.iter()
                .enumerate()
                .map(|(i, c)| {
                    excel_cell(c)
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| format!("coluna_{}", i + 1))
                })
                .collect()
        })
        .unwrap_or_default();
    if head.is_empty() {
        return Err(crate::trf!(
            "A aba {pick} está vazia.",
            "The sheet {pick} is empty."
        ));
    }
    let rows: Vec<Vec<Option<String>>> = iter
        .map(|r| r.iter().map(excel_cell).collect::<Vec<_>>())
        .filter(|r: &Vec<Option<String>>| r.iter().any(Option::is_some))
        .collect();
    Ok(Converted {
        csv: write_csv(&head, &rows)?,
        sheets,
        sheet: Some(pick),
        rows: rows.len(),
        note: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_lists_envelopes_and_lines() {
        let c = from_json(
            r#"[{"id":1,"nome":"Ana","tags":["a"]},{"id":2,"cidade":"Recife","nome":null}]"#,
        )
        .unwrap();
        assert_eq!(c.rows, 2);
        let lines: Vec<&str> = c.csv.lines().collect();
        assert_eq!(lines[0], "id,nome,tags,cidade");
        assert_eq!(lines[1], r#"1,Ana,"[""a""]",\N"#);
        assert_eq!(lines[2], r"2,\N,\N,Recife");

        let c = from_json(r#"{"total": 2, "data": [{"a": 1}, {"a": 2}]}"#).unwrap();
        assert_eq!(c.rows, 2);
        assert!(c.note.unwrap().contains("data"));

        let c = from_json("{\"a\":1}\n{\"a\":2,\"b\":true}\n").unwrap();
        assert_eq!(
            c.csv.lines().collect::<Vec<_>>(),
            ["a,b", r"1,\N", "2,true"]
        );

        let c = from_json("[[1,2],[3,4,5]]").unwrap();
        assert_eq!(c.csv.lines().next(), Some("coluna_1,coluna_2,coluna_3"));
        assert!(from_json("{oops").is_err());
    }

    #[test]
    fn excel_dates_become_text() {
        assert_eq!(excel_date(45_000.0, false), "2023-03-15");
        assert_eq!(excel_date(1.0, false), "1899-12-31");
        assert_eq!(excel_date(45_000.5, true), "2023-03-15 12:00:00");
    }

    #[test]
    fn a_sheet_made_by_the_export_reads_back() {
        use crate::domain::export::ExportFormat;
        use crate::domain::model::{ColumnInfo, ValueKind};
        use crate::infrastructure::export::sink;
        let mut bytes = vec![];
        {
            let mut s = sink(
                ExportFormat::Xlsx,
                &mut bytes,
                crate::domain::sql::split::Dialect::Postgres,
                "t",
            );
            s.header(&[
                ColumnInfo {
                    name: "id".into(),
                    type_name: "int4".into(),
                    kind: ValueKind::Number,
                },
                ColumnInfo {
                    name: "nome".into(),
                    type_name: "text".into(),
                    kind: ValueKind::Text,
                },
            ])
            .unwrap();
            s.row(&[serde_json::json!(1), serde_json::json!("Ação, \"x\"")])
                .unwrap();
            s.row(&[serde_json::json!(2), Value::Null]).unwrap();
            s.finish().unwrap();
        }
        let c = from_excel(&bytes, None).unwrap();
        assert_eq!(c.sheets, ["Resultado"]);
        assert_eq!(c.rows, 2);
        let lines: Vec<&str> = c.csv.lines().collect();
        assert_eq!(lines, ["id,nome", r#"1,"Ação, ""x""""#, r"2,\N"]);
        assert!(from_excel(b"not a sheet", None).is_err());
        assert!(from_excel(&bytes, Some("Outra")).is_err());
    }
}
