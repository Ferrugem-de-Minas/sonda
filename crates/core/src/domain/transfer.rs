//! Moving rows between databases: what each column type is, independent of
//! the database, how a value is written for the target, and batches of `INSERT`s.

use serde_json::Value;

use crate::domain::csv::{comma_decimal, day_first_date};

use crate::domain::design::{ColumnDesign, IndexDesign, TableDesign};
use crate::domain::model::{ColumnInfo, ColumnMeta, TableDetails, ValueKind};
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

/// Rows per `INSERT`.
pub const BATCH_ROWS: usize = 500;
/// SQLite refuses statements over 1 MB by default; stay well under.
pub const BATCH_BYTES: usize = 256 * 1024;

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
        // Oracle's only number: its size says what fits in it.
        "number" => match a.as_slice() {
            [p] | [p, 0] if *p <= 4 => Family::SmallInt,
            [p] | [p, 0] if *p <= 9 => Family::Int,
            [p] | [p, 0] if *p <= 18 => Family::BigInt,
            [p] => Family::Decimal(Some((*p, 0))),
            [p, s] => Family::Decimal(Some((*p, *s))),
            _ => Family::Decimal(None),
        },
        "binary_float" => Family::Real,
        "binary_double" => Family::Double,
        "datetime2" | "smalldatetime" => Family::Timestamp,
        "datetimeoffset" => Family::TimestampTz,
        "uniqueidentifier" => Family::Uuid,
        "raw"
        | "long raw"
        | "image"
        | "long varbinary"
        | "binary varying"
        | "binary large object" => Family::Binary,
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
        "character varying" | "varchar" | "nvarchar" | "varchar2" | "nvarchar2" => {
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
        Dialect::Oracle => match f {
            SmallInt => "NUMBER(5)".into(),
            Int => "NUMBER(10)".into(),
            BigInt => "NUMBER(19)".into(),
            Decimal(Some((p, s))) if *p >= 1 && *p <= 38 => format!("NUMBER({p},{s})"),
            Decimal(_) => "NUMBER".into(),
            Real => "BINARY_FLOAT".into(),
            Double => "BINARY_DOUBLE".into(),
            Bool => "NUMBER(1)".into(),
            Varchar(Some(n)) if *n <= 1000 => format!("VARCHAR2({n} CHAR)"),
            Varchar(_) | Text | Json if keyed => "VARCHAR2(255 CHAR)".into(),
            Varchar(_) | Text | Json => "CLOB".into(),
            Char(n) if *n <= 500 => format!("CHAR({n} CHAR)"),
            Char(_) => "CLOB".into(),
            Date => "DATE".into(),
            Time => "VARCHAR2(32)".into(),
            Timestamp => "TIMESTAMP".into(),
            TimestampTz => "TIMESTAMP WITH TIME ZONE".into(),
            Uuid => "VARCHAR2(36)".into(),
            Binary if keyed => "RAW(255)".into(),
            Binary => "BLOB".into(),
        },
        Dialect::Sqlserver => match f {
            SmallInt => "smallint".into(),
            Int => "int".into(),
            BigInt => "bigint".into(),
            Decimal(Some((p, s))) if *p >= 1 && *p <= 38 => format!("decimal({p},{s})"),
            Decimal(_) => "decimal(38,10)".into(),
            Real => "real".into(),
            Double => "float".into(),
            Bool => "bit".into(),
            Varchar(Some(n)) if *n <= 4000 => format!("nvarchar({n})"),
            Varchar(_) | Text | Json if keyed => "nvarchar(255)".into(),
            Varchar(_) | Text | Json => "nvarchar(max)".into(),
            Char(n) if *n <= 4000 => format!("nchar({n})"),
            Char(_) => "nvarchar(max)".into(),
            Date => "date".into(),
            Time => "time".into(),
            Timestamp => "datetime2".into(),
            TimestampTz => "datetimeoffset".into(),
            Uuid => "uniqueidentifier".into(),
            Binary if keyed => "varbinary(255)".into(),
            Binary => "varbinary(max)".into(),
        },
        // The length is explicit because Db2, Derby and Firebird require it.
        // A longer text is refused by the server, never cut.
        Dialect::Ansi => match f {
            SmallInt => "SMALLINT".into(),
            Int => "INTEGER".into(),
            BigInt => "BIGINT".into(),
            Decimal(Some((p, s))) if *p >= 1 && *p <= 38 => format!("DECIMAL({p},{s})"),
            Decimal(_) => "DECIMAL(31,10)".into(),
            Real => "REAL".into(),
            Double => "DOUBLE PRECISION".into(),
            Bool => "BOOLEAN".into(),
            Varchar(Some(n)) if *n >= 1 => format!("VARCHAR({n})"),
            Char(n) if *n <= 254 => format!("CHAR({n})"),
            Uuid => "CHAR(36)".into(),
            Varchar(_) | Text | Json if keyed => "VARCHAR(255)".into(),
            Varchar(_) | Text | Json | Char(_) => "VARCHAR(4000)".into(),
            Date => "DATE".into(),
            Time => "TIME".into(),
            Timestamp => "TIMESTAMP".into(),
            TimestampTz => "TIMESTAMP WITH TIME ZONE".into(),
            Binary => "BLOB".into(),
        },
        Dialect::Hive => match f {
            SmallInt => "SMALLINT".into(),
            Int => "INT".into(),
            BigInt => "BIGINT".into(),
            Decimal(Some((p, s))) if *p >= 1 && *p <= 38 => format!("DECIMAL({p},{s})"),
            Decimal(_) => "DECIMAL(38,10)".into(),
            Real => "FLOAT".into(),
            Double => "DOUBLE".into(),
            Bool => "BOOLEAN".into(),
            Date => "DATE".into(),
            Timestamp | TimestampTz => "TIMESTAMP".into(),
            Binary => "BINARY".into(),
            _ => "STRING".into(),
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
                (
                    Dialect::Postgres | Dialect::Clickhouse | Dialect::Ansi | Dialect::Hive,
                    Family::Bool,
                ) => if *b { "TRUE" } else { "FALSE" }.into(),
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
                (true, Dialect::Postgres | Dialect::Clickhouse | Dialect::Ansi | Dialect::Hive) => {
                    if yes { "TRUE" } else { "FALSE" }.into()
                }
                (true, _) => if yes { "1" } else { "0" }.into(),
            }
        }
        Family::Binary => match binary_hex(&s) {
            Some(h) => match d {
                Dialect::Postgres => format!("'\\x{h}'::bytea"),
                Dialect::Mysql | Dialect::Sqlite | Dialect::Ansi | Dialect::Hive => {
                    format!("X'{h}'")
                }
                Dialect::Oracle if h.len() > 4000 => {
                    // One literal holds 2000 bytes; the rest would be cut.
                    string_literal(&s, d)
                }
                Dialect::Oracle => format!("HEXTORAW('{h}')"),
                Dialect::Sqlserver => format!("0x{h}"),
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

/// SQL Server only takes values for a numbered column after being told so.
/// Nothing happens in a table without one among `columns`.
pub fn identity_insert(table: &str, columns: &[String], d: Dialect, on: bool) -> Option<String> {
    if d != Dialect::Sqlserver {
        return None;
    }
    let text = |s: &str| format!("N'{}'", s.replace('\'', "''"));
    // `[database].[schema].[table]`: the list of columns is in the database.
    let parts: Vec<&str> = table.split("].[").collect();
    let database = match parts.as_slice() {
        [db, _, _] => format!("{db}]."),
        _ => String::new(),
    };
    let names: Vec<String> = columns.iter().map(|c| text(c)).collect();
    Some(format!(
        "IF EXISTS (SELECT 1 FROM {database}sys.identity_columns WHERE object_id = OBJECT_ID({}) AND name IN ({})) SET IDENTITY_INSERT {table} {}",
        text(table),
        names.join(", "),
        if on { "ON" } else { "OFF" }
    ))
}

/// Collects rows into `INSERT` statements of a bounded size.
pub struct Batcher {
    head: String,
    pub families: Vec<Family>,
    dialect: Dialect,
    /// The server takes one row in each INSERT.
    single: bool,
    sql: String,
    rows: usize,
}

/// Databases of the generic dialect whose INSERT takes a single row, by what
/// they answer as their version.
pub fn single_row_insert(version: &str) -> bool {
    let v = version.to_ascii_lowercase();
    [
        "firebird",
        "hdb",
        "hana",
        "adaptive server",
        "ase",
        "informix",
        "teradata",
    ]
    .iter()
    .any(|name| v.starts_with(name) || v.contains(&format!(" {name}")))
}

impl Batcher {
    pub fn new(head: String, families: Vec<Family>, dialect: Dialect, single: bool) -> Self {
        Batcher {
            sql: String::new(),
            head,
            families,
            dialect,
            single,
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
        // Older versions of Oracle take one row in VALUES, so a block has an
        // INSERT for each: it goes in one trip, and each value is converted
        // to its column's type.
        let oracle = self.dialect == Dialect::Oracle;
        if oracle && self.rows == 0 {
            self.sql.push_str("BEGIN\n");
        }
        self.sql.push_str(if self.rows == 0 || oracle {
            &self.head
        } else {
            ",\n"
        });
        self.sql.push('(');
        for (i, f) in self.families.iter().enumerate() {
            if i > 0 {
                self.sql.push_str(", ");
            }
            let v = row.get(i).unwrap_or(&Value::Null);
            self.sql.push_str(&literal_for(v, f, self.dialect));
        }
        self.sql.push_str(if oracle { ");\n" } else { ")" });
        self.rows += 1;
        // Oracle takes long to read a block with many statements.
        let most = match (oracle, self.single) {
            (_, true) => 1,
            (true, _) => 100,
            _ => BATCH_ROWS,
        };
        (self.rows >= most || self.sql.len() >= BATCH_BYTES).then(|| self.take())
    }

    /// The rows not yet given out.
    pub fn flush(&mut self) -> Option<(String, usize)> {
        (self.rows > 0).then(|| self.take())
    }

    fn take(&mut self) -> (String, usize) {
        let n = self.rows;
        self.rows = 0;
        if self.dialect == Dialect::Oracle {
            self.sql.push_str("END;");
        }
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
            // Two databases of the same kind, except where the kind is only
            // "follows the standard".
            let same = from == to && !matches!(to, Dialect::Ansi | Dialect::Hive);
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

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
            false,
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
