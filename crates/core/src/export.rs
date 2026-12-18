//! Streams the full result of a statement to CSV, without a row limit.

use anyhow::Result;
use futures::TryStreamExt;
use sqlx::{Column, Row, TypeInfo, ValueRef};

use crate::db::Conn;
use crate::model::kind_of;

fn cell(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::Null => String::new(),
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub async fn csv<W: std::io::Write + Send>(conn: &mut Conn, sql: &str, w: W) -> Result<u64> {
    let mut out = csv::WriterBuilder::new().from_writer(w);
    let mut n = 0u64;
    let mut header = false;
    // Values go through the same text conversion as the grid, so the file
    // matches what the user saw.
    match conn {
        Conn::Pg(c) => {
            let mut s = sqlx::raw_sql(sql).fetch(&mut **c);
            while let Some(row) = s.try_next().await? {
                if !header {
                    out.write_record(row.columns().iter().map(|c| c.name()))?;
                    header = true;
                }
                let mut rec = Vec::with_capacity(row.len());
                for i in 0..row.len() {
                    let v = row.try_get_raw(i)?;
                    rec.push(if v.is_null() {
                        String::new()
                    } else {
                        v.as_str().map_err(sqlx::Error::Decode)?.to_string()
                    });
                }
                out.write_record(&rec)?;
                n += 1;
            }
        }
        Conn::My(c) => {
            let mut s = sqlx::raw_sql(sql).fetch(&mut **c);
            while let Some(row) = s.try_next().await? {
                if !header {
                    out.write_record(row.columns().iter().map(|c| c.name()))?;
                    header = true;
                }
                let mut rec = Vec::with_capacity(row.len());
                for (i, col) in row.columns().iter().enumerate() {
                    if row.try_get_raw(i)?.is_null() {
                        rec.push(String::new());
                        continue;
                    }
                    let t = col.type_info().name().to_string();
                    let info = crate::model::ColumnInfo {
                        name: String::new(),
                        kind: kind_of(&t),
                        type_name: t,
                    };
                    let b: Vec<u8> = row.try_get_unchecked(i)?;
                    let v = crate::db::mysql_value_pub(&info, &b);
                    rec.push(cell(&v));
                }
                out.write_record(&rec)?;
                n += 1;
            }
        }
        Conn::Lite(c) => {
            let mut s = sqlx::raw_sql(sql).fetch(&mut **c);
            while let Some(row) = s.try_next().await? {
                if !header {
                    out.write_record(row.columns().iter().map(|c| c.name()))?;
                    header = true;
                }
                let mut rec = Vec::with_capacity(row.len());
                for i in 0..row.len() {
                    rec.push(cell(&crate::db::sqlite_value_pub(&row, i)?));
                }
                out.write_record(&rec)?;
                n += 1;
            }
        }
        Conn::Ch(s) => {
            n = s.export_csv(sql, &mut out).await?;
        }
    }
    out.flush()?;
    Ok(n)
}
