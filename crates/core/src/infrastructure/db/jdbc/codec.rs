//! The messages exchanged with the Java bridge (see `jdbc/src/…/Codec.java`):
//! a tag, then the content.

use anyhow::{anyhow, bail, Result};
use serde_json::{Map, Number, Value};

const NULL: u8 = 0;
const TRUE: u8 = 1;
const FALSE: u8 = 2;
const LONG: u8 = 3;
const DOUBLE: u8 = 4;
const STRING: u8 = 5;
const LIST: u8 = 6;
const MAP: u8 = 7;

/// A message with its length in front.
pub fn frame(v: &Value) -> Vec<u8> {
    let mut out = vec![0; 4];
    write(&mut out, v);
    let n = (out.len() - 4) as u32;
    out[..4].copy_from_slice(&n.to_be_bytes());
    out
}

fn text(out: &mut Vec<u8>, s: &str) {
    out.extend((s.len() as u32).to_be_bytes());
    out.extend(s.as_bytes());
}

fn write(out: &mut Vec<u8>, v: &Value) {
    match v {
        Value::Null => out.push(NULL),
        Value::Bool(b) => out.push(if *b { TRUE } else { FALSE }),
        Value::Number(n) => match n.as_i64() {
            Some(i) => {
                out.push(LONG);
                out.extend(i.to_be_bytes());
            }
            None => {
                out.push(DOUBLE);
                out.extend(n.as_f64().unwrap_or(0.0).to_be_bytes());
            }
        },
        Value::String(s) => {
            out.push(STRING);
            text(out, s);
        }
        Value::Array(list) => {
            out.push(LIST);
            out.extend((list.len() as u32).to_be_bytes());
            for v in list {
                write(out, v);
            }
        }
        Value::Object(map) => {
            out.push(MAP);
            out.extend((map.len() as u32).to_be_bytes());
            for (k, v) in map {
                text(out, k);
                write(out, v);
            }
        }
    }
}

pub fn decode(mut body: &[u8]) -> Result<Value> {
    let v = read(&mut body)?;
    if !body.is_empty() {
        bail!("trailing bytes");
    }
    Ok(v)
}

fn take<'a>(b: &mut &'a [u8], n: usize) -> Result<&'a [u8]> {
    if b.len() < n {
        bail!("message cut short");
    }
    let (head, rest) = b.split_at(n);
    *b = rest;
    Ok(head)
}

fn length(b: &mut &[u8]) -> Result<usize> {
    Ok(u32::from_be_bytes(take(b, 4)?.try_into()?) as usize)
}

fn string(b: &mut &[u8]) -> Result<String> {
    let n = length(b)?;
    Ok(String::from_utf8_lossy(take(b, n)?).into_owned())
}

fn read(b: &mut &[u8]) -> Result<Value> {
    Ok(match take(b, 1)?[0] {
        NULL => Value::Null,
        TRUE => Value::Bool(true),
        FALSE => Value::Bool(false),
        LONG => Value::from(i64::from_be_bytes(take(b, 8)?.try_into()?)),
        DOUBLE => Number::from_f64(f64::from_be_bytes(take(b, 8)?.try_into()?))
            .map(Value::Number)
            .unwrap_or(Value::Null),
        STRING => Value::String(string(b)?),
        LIST => {
            let n = length(b)?;
            let mut list = Vec::with_capacity(n.min(1 << 16));
            for _ in 0..n {
                list.push(read(b)?);
            }
            Value::Array(list)
        }
        MAP => {
            let n = length(b)?;
            let mut map = Map::new();
            for _ in 0..n {
                let k = string(b)?;
                map.insert(k, read(b)?);
            }
            Value::Object(map)
        }
        t => return Err(anyhow!("unknown tag {t}")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn messages_survive_the_trip() {
        let v = json!({"a": [1, -2, 1.5, null, true, false, "ação 🍀"], "b": {}, "c": []});
        let f = frame(&v);
        assert_eq!(
            f.len() - 4,
            u32::from_be_bytes(f[..4].try_into().unwrap()) as usize
        );
        assert_eq!(decode(&f[4..]).unwrap(), v);
        assert!(decode(&f[4..f.len() - 1]).is_err());
        assert!(decode(&[9]).is_err());
    }
}
