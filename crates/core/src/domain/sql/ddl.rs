//! `CREATE TABLE` text built from what the catalog says about a table.

use crate::domain::model::TableDetails;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

pub(crate) fn pg_table_ddl(t: &TableDetails) -> String {
    use Dialect::Postgres;
    let q = |s: &str| quote_ident(s, Postgres);
    let full = format!("{}.{}", q(&t.schema), q(&t.name));
    let mut lines: Vec<String> = t
        .columns
        .iter()
        .map(|c| {
            let mut s = format!("    {} {}", q(&c.name), c.data_type);
            if let Some(e) = &c.extra {
                s.push(' ');
                s.push_str(e);
            }
            if let Some(d) = &c.default {
                s.push_str(&format!(" DEFAULT {d}"));
            }
            if !c.nullable {
                s.push_str(" NOT NULL");
            }
            s
        })
        .collect();
    for c in &t.constraints {
        if let Some(d) = &c.definition {
            lines.push(format!("    CONSTRAINT {} {}", q(&c.name), d));
        }
    }
    let kw = if t.kind == "foreign" {
        "CREATE FOREIGN TABLE"
    } else {
        "CREATE TABLE"
    };
    let mut out = format!("{kw} {full} (\n{}\n);", lines.join(",\n"));
    for i in &t.indexes {
        let backs_constraint = t.constraints.iter().any(|c| c.name == i.name);
        if !backs_constraint {
            if let Some(d) = &i.definition {
                out.push_str(&format!("\n{d};"));
            }
        }
    }
    let lit = |s: &str| format!("'{}'", s.replace('\'', "''"));
    if let Some(c) = &t.comment {
        out.push_str(&format!("\n\nCOMMENT ON TABLE {full} IS {};", lit(c)));
    }
    for c in &t.columns {
        if let Some(cm) = &c.comment {
            out.push_str(&format!(
                "\nCOMMENT ON COLUMN {full}.{} IS {};",
                q(&c.name),
                lit(cm)
            ));
        }
    }
    out
}
