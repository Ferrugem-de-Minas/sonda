//! Reading catalog rows without caring for errors: a query the account may
//! not run gives no rows.

use serde_json::Value;

use crate::application::ports::Session;

pub async fn rows(conn: &mut Session, sql: &str) -> Vec<Vec<Value>> {
    conn.fetch(sql, 100_000).await.unwrap_or_default()
}

pub fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(o) => o.to_string(),
    }
}
