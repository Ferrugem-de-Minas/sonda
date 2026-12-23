//! Quoting of table, column and schema names.

use crate::domain::sql::split::Dialect;

/// Quotes a name for `dialect`, only when it needs it in PostgreSQL.
pub fn quote_ident(name: &str, dialect: Dialect) -> String {
    match dialect {
        // Names are left bare when that reads the same to the server (lower
        // case, no special characters, not a key word), the way pg_dump prints them.
        Dialect::Postgres if is_plain_pg_ident(name) => name.to_string(),
        Dialect::Postgres | Dialect::Sqlite | Dialect::Oracle | Dialect::Ansi => {
            format!("\"{}\"", name.replace('"', "\"\""))
        }
        Dialect::Mysql | Dialect::Hive => format!("`{}`", name.replace('`', "``")),
        Dialect::Sqlserver => format!("[{}]", name.replace(']', "]]")),
        Dialect::Clickhouse => format!("`{}`", name.replace('\\', "\\\\").replace('`', "\\`")),
    }
}

/// `schema.name`, quoted. Over JDBC the schema may carry its catalog
/// (`sales.dbo`, see `Names.java`), and may be empty when the database has
/// neither.
pub fn qualified(schema: &str, name: &str, dialect: Dialect) -> String {
    let name = quote_ident(name, dialect);
    if !dialect.over_jdbc() {
        return format!("{}.{name}", quote_ident(schema, dialect));
    }
    let mut out = String::new();
    for part in place_parts(schema).iter().filter(|p| !p.is_empty()) {
        out.push_str(&quote_ident(part, dialect));
        out.push('.');
    }
    out + &name
}

/// The parts of a schema name that came from the JDBC bridge, where a part
/// with a dot or a quote is quoted.
pub fn place_parts(place: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut quoted = false;
    let mut chars = place.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                out.last_mut().unwrap().push('"');
            }
            '"' => quoted = !quoted,
            '.' if !quoted => out.push(String::new()),
            _ => out.last_mut().unwrap().push(c),
        }
    }
    out
}

const PG_KEYWORDS: &[&str] = &[
    "all",
    "analyse",
    "analyze",
    "and",
    "any",
    "array",
    "as",
    "asc",
    "asymmetric",
    "authorization",
    "between",
    "bigint",
    "binary",
    "bit",
    "boolean",
    "both",
    "case",
    "cast",
    "char",
    "character",
    "check",
    "coalesce",
    "collate",
    "collation",
    "column",
    "concurrently",
    "constraint",
    "create",
    "cross",
    "current_catalog",
    "current_date",
    "current_role",
    "current_schema",
    "current_time",
    "current_timestamp",
    "current_user",
    "dec",
    "decimal",
    "default",
    "deferrable",
    "desc",
    "distinct",
    "do",
    "else",
    "end",
    "except",
    "exists",
    "extract",
    "false",
    "fetch",
    "float",
    "for",
    "foreign",
    "freeze",
    "from",
    "full",
    "grant",
    "greatest",
    "group",
    "grouping",
    "having",
    "ilike",
    "in",
    "initially",
    "inner",
    "inout",
    "int",
    "integer",
    "intersect",
    "interval",
    "into",
    "is",
    "isnull",
    "join",
    "json",
    "json_array",
    "json_arrayagg",
    "json_exists",
    "json_object",
    "json_objectagg",
    "json_query",
    "json_scalar",
    "json_serialize",
    "json_table",
    "json_value",
    "lateral",
    "leading",
    "least",
    "left",
    "like",
    "limit",
    "localtime",
    "localtimestamp",
    "merge_action",
    "national",
    "natural",
    "nchar",
    "none",
    "normalize",
    "not",
    "notnull",
    "null",
    "nullif",
    "numeric",
    "offset",
    "on",
    "only",
    "or",
    "order",
    "out",
    "outer",
    "overlaps",
    "overlay",
    "placing",
    "position",
    "precision",
    "primary",
    "real",
    "references",
    "returning",
    "right",
    "row",
    "select",
    "session_user",
    "setof",
    "similar",
    "smallint",
    "some",
    "substring",
    "symmetric",
    "system_user",
    "table",
    "tablesample",
    "then",
    "time",
    "timestamp",
    "to",
    "trailing",
    "treat",
    "trim",
    "true",
    "union",
    "unique",
    "user",
    "using",
    "values",
    "varchar",
    "variadic",
    "verbose",
    "when",
    "where",
    "window",
    "with",
    "xmlattributes",
    "xmlconcat",
    "xmlelement",
    "xmlexists",
    "xmlforest",
    "xmlnamespaces",
    "xmlparse",
    "xmlpi",
    "xmlroot",
    "xmlserialize",
    "xmltable",
];

fn is_plain_pg_ident(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_lowercase() || first == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '$')
        && !PG_KEYWORDS.contains(&name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_are_quoted_only_when_needed() {
        use Dialect::*;
        assert_eq!(quote_ident("pedidos", Postgres), "pedidos");
        assert_eq!(quote_ident("itens_2026", Postgres), "itens_2026");
        assert_eq!(quote_ident("user", Postgres), "\"user\"");
        assert_eq!(quote_ident("Pedidos", Postgres), "\"Pedidos\"");
        assert_eq!(quote_ident("ação", Postgres), "\"ação\"");
        assert_eq!(quote_ident("2026", Postgres), "\"2026\"");
        assert_eq!(
            quote_ident("Tabela \"Estranha\"", Postgres),
            "\"Tabela \"\"Estranha\"\"\""
        );
        assert_eq!(quote_ident("", Postgres), "\"\"");
        assert_eq!(quote_ident("a`b", Mysql), "`a``b`");
        assert_eq!(quote_ident("x", Sqlite), "\"x\"");
        assert_eq!(quote_ident("a`b\\c", Clickhouse), "`a\\`b\\\\c`");
        assert_eq!(quote_ident("a]b", Sqlserver), "[a]]b]");
    }

    #[test]
    fn schemas_over_jdbc_may_carry_the_catalog() {
        use Dialect::*;
        assert_eq!(
            qualified("public", "Pedidos", Postgres),
            "public.\"Pedidos\""
        );
        assert_eq!(qualified("a.b", "t", Mysql), "`a.b`.`t`");
        assert_eq!(qualified("dbo", "t", Sqlserver), "[dbo].[t]");
        assert_eq!(
            qualified("vendas.dbo", "t", Sqlserver),
            "[vendas].[dbo].[t]"
        );
        assert_eq!(
            qualified("\"a.b\".\"c\"\"d\"", "t", Ansi),
            "\"a.b\".\"c\"\"d\".\"t\""
        );
        assert_eq!(qualified("", "t", Hive), "`t`");
    }
}
