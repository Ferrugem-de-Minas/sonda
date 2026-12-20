//! Parquet export: rows are kept per column and written in row groups, so
//! memory stays bounded however long the result is.
//!
//! Types: whole numbers go as INT64, floating point as DOUBLE, booleans as
//! BOOLEAN and plain dates as DATE. Decimals (numeric, decimal, money) go as
//! text so no digit is lost; everything else goes as UTF-8 text, with JSON
//! and arrays written as JSON.

use std::io::Write;
use std::sync::Arc;

use anyhow::{anyhow, Result};
use parquet::basic::{Compression, LogicalType, Repetition, Type as Physical};
use parquet::data_type::ByteArray;
use parquet::file::properties::WriterProperties;
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::types::Type;
use serde_json::Value;

use crate::application::ports::RowSink;
use crate::domain::model::{ColumnInfo, ValueKind};
use crate::infrastructure::export::FinishSink;

/// Rows per row group.
const GROUP: usize = 65_536;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Int,
    Float,
    Bool,
    Date,
    Text,
}

/// The Parquet type a database column becomes.
fn kind_of(c: &ColumnInfo) -> Kind {
    let t = c.type_name.to_lowercase();
    match c.kind {
        ValueKind::Bool => Kind::Bool,
        ValueKind::Number => {
            if t.contains("unsigned")
                || t.starts_with("uint64")
                || t.starts_with("uint128")
                || t.contains("int128")
                || t.contains("int256")
            {
                Kind::Text
            } else if t.contains("int") && !t.contains("interval") && !t.contains("point") {
                Kind::Int
            } else if t.contains("float") || t.contains("double") || t == "real" {
                Kind::Float
            } else {
                // numeric, decimal, money: text keeps every digit.
                Kind::Text
            }
        }
        ValueKind::Date if t == "date" || t == "date32" || t == "nullable(date)" => Kind::Date,
        _ => Kind::Text,
    }
}

enum Buf {
    Int(Vec<i64>),
    Float(Vec<f64>),
    Bool(Vec<bool>),
    Date(Vec<i32>),
    Text(Vec<ByteArray>),
}

struct Col {
    name: String,
    buf: Buf,
    defs: Vec<i16>,
}

pub struct Parquet<W: Write + Send> {
    w: Option<W>,
    writer: Option<SerializedFileWriter<W>>,
    cols: Vec<Col>,
    rows: usize,
}

impl<W: Write + Send> Parquet<W> {
    pub fn new(w: W) -> Self {
        Self {
            w: Some(w),
            writer: None,
            cols: vec![],
            rows: 0,
        }
    }

    fn flush_group(&mut self) -> Result<()> {
        if self.rows == 0 {
            return Ok(());
        }
        let writer = self.writer.as_mut().ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!("Parquet sem cabeçalho", "Parquet without a header")
            )
        })?;
        let mut group = writer.next_row_group()?;
        for c in &mut self.cols {
            let mut cw = group.next_column()?.ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "coluna a mais no Parquet",
                        "extra column in the Parquet file"
                    )
                )
            })?;
            use parquet::column::writer::ColumnWriter as C;
            match (cw.untyped(), &mut c.buf) {
                (C::Int64ColumnWriter(w), Buf::Int(v)) => {
                    w.write_batch(v, Some(&c.defs), None)?;
                    v.clear();
                }
                (C::DoubleColumnWriter(w), Buf::Float(v)) => {
                    w.write_batch(v, Some(&c.defs), None)?;
                    v.clear();
                }
                (C::BoolColumnWriter(w), Buf::Bool(v)) => {
                    w.write_batch(v, Some(&c.defs), None)?;
                    v.clear();
                }
                (C::Int32ColumnWriter(w), Buf::Date(v)) => {
                    w.write_batch(v, Some(&c.defs), None)?;
                    v.clear();
                }
                (C::ByteArrayColumnWriter(w), Buf::Text(v)) => {
                    w.write_batch(v, Some(&c.defs), None)?;
                    v.clear();
                }
                _ => {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!(
                            "tipo inesperado na coluna {}",
                            "unexpected type in column {}",
                            c.name
                        )
                    ))
                }
            }
            c.defs.clear();
            cw.close()?;
        }
        group.close()?;
        self.rows = 0;
        Ok(())
    }
}

/// Days since 1970-01-01 of a `YYYY-MM-DD` date.
fn days(s: &str) -> Option<i32> {
    let s = s.get(..10)?;
    let mut it = s.split('-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: i64 = it.next()?.parse().ok()?;
    let d: i64 = it.next()?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    // Howard Hinnant's days_from_civil.
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    i32::try_from(era * 146_097 + doe - 719_468).ok()
}

fn as_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

impl<W: Write + Send> RowSink for Parquet<W> {
    fn header(&mut self, columns: &[ColumnInfo]) -> Result<()> {
        let mut seen = std::collections::HashSet::new();
        let mut fields = vec![];
        for (i, c) in columns.iter().enumerate() {
            let base = if c.name.is_empty() {
                format!("coluna_{}", i + 1)
            } else {
                c.name.clone()
            };
            let mut name = base.clone();
            let mut k = 2;
            while !seen.insert(name.clone()) {
                name = format!("{base}_{k}");
                k += 1;
            }
            let kind = kind_of(c);
            let (physical, logical) = match kind {
                Kind::Int => (Physical::INT64, None),
                Kind::Float => (Physical::DOUBLE, None),
                Kind::Bool => (Physical::BOOLEAN, None),
                Kind::Date => (Physical::INT32, Some(LogicalType::Date)),
                Kind::Text => (Physical::BYTE_ARRAY, Some(LogicalType::String)),
            };
            fields.push(Arc::new(
                Type::primitive_type_builder(&name, physical)
                    .with_repetition(Repetition::OPTIONAL)
                    .with_logical_type(logical)
                    .build()?,
            ));
            let buf = match kind {
                Kind::Int => Buf::Int(vec![]),
                Kind::Float => Buf::Float(vec![]),
                Kind::Bool => Buf::Bool(vec![]),
                Kind::Date => Buf::Date(vec![]),
                Kind::Text => Buf::Text(vec![]),
            };
            self.cols.push(Col {
                name,
                buf,
                defs: vec![],
            });
        }
        let schema = Type::group_type_builder("resultado")
            .with_fields(fields)
            .build()?;
        let props = WriterProperties::builder()
            .set_compression(Compression::SNAPPY)
            .set_created_by("Sonda".into())
            .build();
        let w = self.w.take().ok_or_else(|| {
            anyhow!(
                "{}",
                crate::trf!("cabeçalho duas vezes", "header written twice")
            )
        })?;
        self.writer = Some(SerializedFileWriter::new(
            w,
            Arc::new(schema),
            Arc::new(props),
        )?);
        Ok(())
    }

    fn row(&mut self, cells: &[Value]) -> Result<()> {
        for (c, v) in self.cols.iter_mut().zip(cells) {
            if v.is_null() {
                c.defs.push(0);
                continue;
            }
            let bad = |what: &str| {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "{}: {} não é {what}",
                        "{}: {} is not {what}",
                        c.name,
                        as_text(v)
                    )
                )
            };
            match &mut c.buf {
                Buf::Int(b) => b.push(match v {
                    Value::Number(n) => n.as_i64().ok_or_else(|| {
                        bad(crate::i18n::tr("um inteiro de 64 bits", "a 64-bit integer"))
                    })?,
                    other => as_text(other).trim().parse().map_err(|_| {
                        bad(crate::i18n::tr("um inteiro de 64 bits", "a 64-bit integer"))
                    })?,
                }),
                Buf::Float(b) => b.push(match v {
                    Value::Number(n) => n
                        .as_f64()
                        .ok_or_else(|| bad(crate::i18n::tr("um número", "a number")))?,
                    other => match as_text(other).trim() {
                        "NaN" => f64::NAN,
                        "Infinity" | "inf" => f64::INFINITY,
                        "-Infinity" | "-inf" => f64::NEG_INFINITY,
                        t => t
                            .parse()
                            .map_err(|_| bad(crate::i18n::tr("um número", "a number")))?,
                    },
                }),
                Buf::Bool(b) => b.push(match v {
                    Value::Bool(x) => *x,
                    other => matches!(as_text(other).trim(), "1" | "t" | "true"),
                }),
                Buf::Date(b) => b.push(
                    days(&as_text(v)).ok_or_else(|| bad(crate::i18n::tr("uma data", "a date")))?,
                ),
                Buf::Text(b) => b.push(ByteArray::from(as_text(v).into_bytes())),
            }
            c.defs.push(1);
        }
        self.rows += 1;
        if self.rows >= GROUP {
            self.flush_group()?;
        }
        Ok(())
    }
}

impl<W: Write + Send> FinishSink for Parquet<W> {
    fn finish(&mut self) -> Result<()> {
        if self.writer.is_none() {
            self.header(&[])?;
        }
        self.flush_group()?;
        let w = self.writer.take().unwrap();
        let mut inner = w.into_inner()?;
        inner.flush()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use parquet::file::reader::{FileReader, SerializedFileReader};

    fn col(name: &str, type_name: &str, kind: ValueKind) -> ColumnInfo {
        ColumnInfo {
            name: name.into(),
            type_name: type_name.into(),
            kind,
        }
    }

    #[test]
    fn dates_count_days_from_1970() {
        assert_eq!(days("1970-01-01"), Some(0));
        assert_eq!(days("2000-03-01"), Some(11017));
        assert_eq!(days("1969-12-31"), Some(-1));
        assert_eq!(days("2026-12-18 10:00"), Some(20805));
        assert_eq!(days("2026-13-01"), None);
    }

    #[test]
    fn a_parquet_file_reads_back_with_types_and_nulls() {
        let mut out = Vec::new();
        {
            let mut p = Parquet::new(&mut out);
            p.header(&[
                col("id", "int8", ValueKind::Number),
                col("preco", "numeric", ValueKind::Number),
                col("peso", "float8", ValueKind::Number),
                col("ativo", "bool", ValueKind::Bool),
                col("nascimento", "date", ValueKind::Date),
                col("nome", "text", ValueKind::Text),
                col("nome", "jsonb", ValueKind::Json),
            ])
            .unwrap();
            p.row(&[
                serde_json::json!(1),
                serde_json::json!("10.50"),
                serde_json::json!(1.5),
                serde_json::json!(true),
                serde_json::json!("2000-03-01"),
                serde_json::json!("Ação"),
                serde_json::json!({"a": 1}),
            ])
            .unwrap();
            p.row(&vec![Value::Null; 7]).unwrap();
            p.finish().unwrap();
        }
        assert_eq!(&out[..4], b"PAR1");
        let path = std::env::temp_dir().join(format!("sonda-{}.parquet", uuid::Uuid::new_v4()));
        std::fs::write(&path, &out).unwrap();
        let r = SerializedFileReader::new(std::fs::File::open(&path).unwrap()).unwrap();
        let meta = r.metadata();
        assert_eq!(meta.file_metadata().num_rows(), 2);
        let schema = meta.file_metadata().schema_descr();
        let names: Vec<_> = schema
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect();
        assert_eq!(
            names,
            [
                "id",
                "preco",
                "peso",
                "ativo",
                "nascimento",
                "nome",
                "nome_2"
            ]
        );
        assert_eq!(schema.column(0).physical_type(), Physical::INT64);
        assert_eq!(schema.column(1).physical_type(), Physical::BYTE_ARRAY);
        assert_eq!(schema.column(4).physical_type(), Physical::INT32);
        let rows: Vec<String> = r
            .get_row_iter(None)
            .unwrap()
            .map(|row| row.unwrap().to_string())
            .collect();
        assert!(
            rows[0].contains("id: 1") && rows[0].contains("nome: \"Ação\""),
            "{}",
            rows[0]
        );
        assert!(rows[0].contains("nascimento: 2000-03-01"), "{}", rows[0]);
        assert!(rows[1].contains("id: null"), "{}", rows[1]);
        std::fs::remove_file(path).unwrap();
    }
}
