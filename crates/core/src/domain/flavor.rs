//! Databases that share a dialect but write `ALTER TABLE` each in its own
//! way. A line here has only what differs from the standard; the words were
//! checked against each database's manual and what DBeaver generates.

use crate::domain::sql::split::Dialect;

/// Where a statement is going to run: the dialect and, when it is reached
/// through JDBC, the id of the driver.
#[derive(Clone, Copy)]
pub struct Target<'a> {
    pub d: Dialect,
    pub product: &'a str,
}

impl From<Dialect> for Target<'_> {
    fn from(d: Dialect) -> Self {
        Target { d, product: "" }
    }
}

/// In the formats, `{t}` is the table, `{c}` the column, `{n}` a new name,
/// `{ty}` a type, `{def}` a whole column and `{x}` the default with its word.
#[derive(Clone, Copy)]
pub struct Words {
    pub add: &'static str,
    pub drop: &'static str,
    pub rename_column: &'static str,
    /// `None` when the type can't change.
    pub retype: Option<&'static str>,
    /// Type, default and NOT NULL always go together, in `retype`.
    pub whole: bool,
    pub not_null: &'static str,
    pub nullable: &'static str,
    /// The table's new name carries the schema.
    pub rename_table: Option<&'static str>,
    pub drop_key: Option<&'static str>,
    pub indexes: bool,
    pub drop_index: Option<&'static str>,
    pub comments: bool,
    /// Runs once at the end when columns changed.
    pub after: Option<&'static str>,
}

const STANDARD: Words = Words {
    add: "ALTER TABLE {t} ADD COLUMN {def}",
    drop: "ALTER TABLE {t} DROP COLUMN {c}",
    rename_column: "ALTER TABLE {t} RENAME COLUMN {c} TO {n}",
    retype: Some("ALTER TABLE {t} ALTER COLUMN {c} SET DATA TYPE {ty}"),
    whole: false,
    not_null: "ALTER TABLE {t} ALTER COLUMN {c} SET NOT NULL",
    nullable: "ALTER TABLE {t} ALTER COLUMN {c} DROP NOT NULL",
    rename_table: Some("ALTER TABLE {t} RENAME TO {n}"),
    drop_key: None,
    indexes: true,
    drop_index: None,
    comments: true,
    after: None,
};

pub fn words(product: &str) -> Words {
    let w = STANDARD;
    match product {
        "db2" => Words {
            rename_table: Some("RENAME TABLE {t} TO {n}"),
            drop_key: Some("ALTER TABLE {t} DROP PRIMARY KEY"),
            // Db2 refuses to read the table until it is reorganized.
            after: Some("CALL SYSPROC.ADMIN_CMD('REORG TABLE {t}')"),
            ..w
        },
        "firebird" => Words {
            add: "ALTER TABLE {t} ADD {def}",
            drop: "ALTER TABLE {t} DROP {c}",
            rename_column: "ALTER TABLE {t} ALTER COLUMN {c} TO {n}",
            retype: Some("ALTER TABLE {t} ALTER COLUMN {c} TYPE {ty}"),
            rename_table: None,
            ..w
        },
        "h2" | "h2-server" => Words {
            rename_column: "ALTER TABLE {t} ALTER COLUMN {c} RENAME TO {n}",
            ..w
        },
        "hsqldb" => Words {
            rename_column: "ALTER TABLE {t} ALTER COLUMN {c} RENAME TO {n}",
            nullable: "ALTER TABLE {t} ALTER COLUMN {c} SET NULL",
            ..w
        },
        "derby" | "derby-server" => Words {
            rename_column: "RENAME COLUMN {t}.{c} TO {n}",
            not_null: "ALTER TABLE {t} ALTER COLUMN {c} NOT NULL",
            nullable: "ALTER TABLE {t} ALTER COLUMN {c} NULL",
            rename_table: Some("RENAME TABLE {t} TO {n}"),
            drop_key: Some("ALTER TABLE {t} DROP PRIMARY KEY"),
            comments: false,
            ..w
        },
        "informix" => Words {
            add: "ALTER TABLE {t} ADD ({def})",
            drop: "ALTER TABLE {t} DROP ({c})",
            rename_column: "RENAME COLUMN {t}.{c} TO {n}",
            retype: Some("ALTER TABLE {t} MODIFY ({def})"),
            whole: true,
            rename_table: Some("RENAME TABLE {t} TO {n}"),
            comments: false,
            ..w
        },
        "hana" => Words {
            add: "ALTER TABLE {t} ADD ({def})",
            drop: "ALTER TABLE {t} DROP ({c})",
            rename_column: "RENAME COLUMN {t}.{c} TO {n}",
            retype: Some("ALTER TABLE {t} ALTER ({def})"),
            whole: true,
            rename_table: Some("RENAME TABLE {t} TO {n}"),
            drop_key: Some("ALTER TABLE {t} DROP PRIMARY KEY"),
            ..w
        },
        "teradata" => Words {
            add: "ALTER TABLE {t} ADD {def}",
            drop: "ALTER TABLE {t} DROP {c}",
            rename_column: "ALTER TABLE {t} RENAME {c} TO {n}",
            retype: Some("ALTER TABLE {t} ADD {def}"),
            whole: true,
            rename_table: Some("RENAME TABLE {t} TO {q}"),
            ..w
        },
        "exasol" => Words {
            retype: Some("ALTER TABLE {t} MODIFY COLUMN {c} {ty}"),
            not_null: "ALTER TABLE {t} MODIFY COLUMN {c} {ty} NOT NULL",
            nullable: "ALTER TABLE {t} MODIFY COLUMN {c} {ty} NULL",
            rename_table: Some("RENAME TABLE {t} TO {n}"),
            drop_key: Some("ALTER TABLE {t} DROP PRIMARY KEY"),
            indexes: false,
            ..w
        },
        "cubrid" => Words {
            retype: Some("ALTER TABLE {t} MODIFY {def}"),
            whole: true,
            rename_table: Some("RENAME TABLE {t} TO {q}"),
            drop_key: Some("ALTER TABLE {t} DROP PRIMARY KEY"),
            drop_index: Some("DROP INDEX {n} ON {t}"),
            comments: false,
            ..w
        },
        "snowflake" => Words {
            rename_table: Some("ALTER TABLE {t} RENAME TO {q}"),
            drop_key: Some("ALTER TABLE {t} DROP PRIMARY KEY"),
            indexes: false,
            ..w
        },
        "redshift" => Words {
            retype: Some("ALTER TABLE {t} ALTER COLUMN {c} TYPE {ty}"),
            indexes: false,
            ..w
        },
        "vertica" => Words {
            indexes: false,
            ..w
        },
        "trino" | "presto" => Words {
            rename_table: Some("ALTER TABLE {t} RENAME TO {q}"),
            indexes: false,
            ..w
        },
        "crate" => Words {
            retype: None,
            indexes: false,
            comments: false,
            ..w
        },
        "databricks" | "spark" => Words {
            retype: Some("ALTER TABLE {t} ALTER COLUMN {c} TYPE {ty}"),
            rename_table: Some("ALTER TABLE {t} RENAME TO {q}"),
            indexes: false,
            ..w
        },
        "bigquery" => Words {
            indexes: false,
            comments: false,
            ..w
        },
        "yugabyte" | "opengauss" | "kingbase" => Words {
            retype: Some("ALTER TABLE {t} ALTER COLUMN {c} TYPE {ty} USING {c}::{ty}"),
            ..w
        },
        _ => w,
    }
}

/// Databases of the Hive family that write columns like the standard.
pub fn standard_columns(product: &str) -> bool {
    matches!(product, "databricks" | "spark" | "bigquery" | "spanner")
}
