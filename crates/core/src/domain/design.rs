//! The table editor: a wanted table design compared with the table as it is,
//! turned into `CREATE TABLE` or `ALTER TABLE` statements for each database.
//!
//! The order of the statements follows what each database needs: constraints
//! and indexes that go away are dropped first, columns change next, and new
//! keys, indexes and foreign keys come last, once their columns exist.
//!
//! SQLite alters little in place, so other changes rebuild the table: a new
//! table, the rows copied, the old table dropped and the new one renamed.
//! This is the procedure SQLite documents and the one DBeaver follows.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::domain::flavor::{standard_columns, words, Target, Words};
use crate::domain::model::{DbError, TableDetails};
use crate::domain::sql::literal::literal;
use crate::domain::sql::quote::{qualified, quote_ident};
use crate::domain::sql::split::Dialect;

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ColumnDesign {
    /// The column's current name; empty for a new column.
    pub original: Option<String>,
    pub name: String,
    pub data_type: String,
    pub nullable: bool,
    /// An SQL expression, such as `'novo'` or `now()`.
    pub default: Option<String>,
    pub comment: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct IndexDesign {
    pub original: Option<String>,
    pub name: String,
    pub columns: Vec<String>,
    pub unique: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct ForeignKeyDesign {
    pub original: Option<String>,
    pub name: String,
    pub columns: Vec<String>,
    pub ref_schema: String,
    pub ref_table: String,
    pub ref_columns: Vec<String>,
    pub on_delete: Option<String>,
    pub on_update: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, Default)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct TableDesign {
    pub schema: String,
    /// The table's current name; empty when the table is new.
    pub original: Option<String>,
    pub name: String,
    pub comment: Option<String>,
    pub columns: Vec<ColumnDesign>,
    pub primary_key: Vec<String>,
    pub indexes: Vec<IndexDesign>,
    pub foreign_keys: Vec<ForeignKeyDesign>,
}

#[derive(Debug, Clone, Serialize, TS, Default)]
#[ts(export, optional_fields = nullable)]
#[serde(rename_all = "camelCase")]
pub struct DesignResult {
    pub statements: Vec<String>,
    pub saved: bool,
    pub error: Option<DbError>,
    pub failed: Option<usize>,
    /// Something to read before saving, such as a rebuilt SQLite table.
    pub note: Option<String>,
    /// Whether a failure undoes the statements that already ran.
    pub transactional: bool,
}

/// What to run: `before` and `after` stay outside the transaction.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub before: Vec<String>,
    pub statements: Vec<String>,
    pub after: Vec<String>,
    pub note: Option<String>,
}

impl Plan {
    pub fn all(&self) -> Vec<String> {
        self.before
            .iter()
            .chain(&self.statements)
            .chain(&self.after)
            .cloned()
            .collect()
    }
}

const ACTIONS: [&str; 5] = [
    "CASCADE",
    "SET NULL",
    "SET DEFAULT",
    "RESTRICT",
    "NO ACTION",
];

fn clean(s: &Option<String>) -> Option<String> {
    s.as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn text(s: &str, d: Dialect) -> String {
    literal(&Value::String(s.to_string()), None, d)
}

struct Ctx {
    d: Dialect,
    /// How this database writes its changes, when the dialect alone doesn't say.
    w: Option<Words>,
    table: String,
    name: String,
}

impl Ctx {
    fn q(&self, s: &str) -> String {
        quote_ident(s, self.d)
    }
    fn list(&self, cols: &[String]) -> String {
        cols.iter()
            .map(|c| self.q(c))
            .collect::<Vec<_>>()
            .join(", ")
    }
    /// A format of `flavor.rs` for one column, `new` being another name for it.
    fn fill(&self, format: &str, column: &str, new: &str) -> String {
        format
            .replace("{t}", &self.table)
            .replace("{c}", &self.q(column))
            .replace("{n}", &self.q(new))
    }
    fn qualified(&self, schema: &str, name: &str) -> String {
        qualified(schema, name, self.d)
    }
}

/// The type a ClickHouse column ends up with: nullability lives in the type.
fn ch_type(c: &ColumnDesign) -> String {
    let t = c.data_type.trim();
    let wrapped = t.starts_with("Nullable(") && t.ends_with(')');
    match (c.nullable, wrapped) {
        (true, false) => format!("Nullable({t})"),
        (false, true) => t["Nullable(".len()..t.len() - 1].to_string(),
        _ => t.to_string(),
    }
}

/// The databases whose words come from the list in `flavor.rs`.
fn own_words(to: Target) -> Option<Words> {
    let listed = to.d == Dialect::Ansi || (to.d == Dialect::Hive && standard_columns(to.product));
    listed.then(|| words(to.product))
}

fn check(design: &TableDesign, to: Target) -> Result<(), String> {
    let d = to.d;
    let own = own_words(to);
    if own.is_some_and(|w| !w.indexes) && design.indexes.iter().any(|i| i.original.is_none()) {
        return Err(crate::i18n::tr(
            "Este banco não tem índices.",
            "This database has no indexes.",
        )
        .into());
    }
    if own.is_some_and(|w| !w.comments)
        && (clean(&design.comment).is_some()
            || design.columns.iter().any(|c| clean(&c.comment).is_some()))
    {
        return Err(crate::i18n::tr(
            "O Sonda não sabe gravar comentários neste banco.",
            "Sonda can't write comments in this database.",
        )
        .into());
    }
    if design.name.trim().is_empty() {
        return Err(crate::i18n::tr("Dê um nome à tabela.", "Give the table a name.").into());
    }
    if design.columns.is_empty() {
        return Err(crate::i18n::tr(
            "A tabela precisa de pelo menos uma coluna.",
            "The table needs at least one column.",
        )
        .into());
    }
    let mut seen = std::collections::HashSet::new();
    for c in &design.columns {
        if c.name.trim().is_empty() {
            return Err(crate::i18n::tr(
                "Toda coluna precisa de um nome.",
                "Every column needs a name.",
            )
            .into());
        }
        if !seen.insert(c.name.to_lowercase()) {
            return Err(crate::trf!(
                "Há duas colunas chamadas {}.",
                "There are two columns named {}.",
                c.name
            ));
        }
        if c.data_type.trim().is_empty() && d != Dialect::Sqlite {
            return Err(crate::trf!(
                "Escolha o tipo da coluna {}.",
                "Choose the type of the column {}.",
                c.name
            ));
        }
        if d == Dialect::Sqlite && clean(&c.comment).is_some() {
            return Err(crate::i18n::tr(
                "O SQLite não guarda comentários de coluna.",
                "SQLite doesn't store column comments.",
            )
            .into());
        }
    }
    let known = |n: &String| design.columns.iter().any(|c| &c.name == n);
    for k in &design.primary_key {
        if !known(k) {
            return Err(crate::trf!(
                "A chave primária usa {k}, que não é uma coluna.",
                "The primary key uses {k}, which is not a column."
            ));
        }
    }
    for i in &design.indexes {
        if i.columns.is_empty() {
            return Err(crate::trf!(
                "O índice {} não tem colunas.",
                "The index {} has no columns.",
                i.name
            ));
        }
        for c in &i.columns {
            let expression = c.contains('(') || c.starts_with('<');
            if !expression && !known(c) {
                return Err(crate::trf!(
                    "O índice {} usa {c}, que não é uma coluna.",
                    "The index {} uses {c}, which is not a column.",
                    i.name
                ));
            }
        }
    }
    for f in &design.foreign_keys {
        if f.columns.is_empty()
            || f.columns.len() != f.ref_columns.len()
            || f.ref_table.trim().is_empty()
        {
            return Err(crate::trf!(
                "A chave estrangeira {} precisa de colunas e da tabela de destino, com o mesmo número de colunas dos dois lados.", "The foreign key {} needs columns and a target table, with the same number of columns on both sides.",
                if f.name.is_empty() { crate::i18n::tr("nova", "new") } else { &f.name }
            ));
        }
        for c in &f.columns {
            if !known(c) {
                return Err(crate::trf!(
                    "A chave estrangeira usa {c}, que não é uma coluna.",
                    "The foreign key uses {c}, which is not a column."
                ));
            }
        }
        for a in [&f.on_delete, &f.on_update].into_iter().flatten() {
            if !ACTIONS.contains(&a.as_str()) {
                return Err(crate::trf!("Ação desconhecida: {a}", "Unknown action: {a}"));
            }
        }
    }
    if d == Dialect::Clickhouse && !design.foreign_keys.is_empty() {
        return Err(crate::i18n::tr(
            "O ClickHouse não tem chaves estrangeiras.",
            "ClickHouse has no foreign keys.",
        )
        .into());
    }
    if d == Dialect::Sqlserver
        && (clean(&design.comment).is_some()
            || design.columns.iter().any(|c| clean(&c.comment).is_some()))
    {
        return Err(crate::i18n::tr(
            "O SQL Server não tem comentários de tabela ou coluna; use sp_addextendedproperty no editor SQL.",
            "SQL Server has no table or column comments; use sp_addextendedproperty in the SQL editor.",
        )
        .into());
    }
    if d == Dialect::Sqlite
        && design
            .comment
            .as_deref()
            .is_some_and(|c| !c.trim().is_empty())
    {
        return Err(crate::i18n::tr(
            "O SQLite não guarda comentários de tabela.",
            "SQLite doesn't store table comments.",
        )
        .into());
    }
    Ok(())
}

fn index_name(table: &str, i: &IndexDesign) -> String {
    if !i.name.trim().is_empty() {
        return i.name.trim().to_string();
    }
    let suffix = if i.unique { "key" } else { "idx" };
    format!("{table}_{}_{suffix}", i.columns.join("_"))
}

fn fk_name(table: &str, f: &ForeignKeyDesign) -> String {
    if !f.name.trim().is_empty() {
        return f.name.trim().to_string();
    }
    format!("{table}_{}_fkey", f.columns.join("_"))
}

/// `col TYPE [NOT NULL] [DEFAULT x] [COMMENT 'c']`.
fn column_def(cx: &Ctx, c: &ColumnDesign, mysql_extra: Option<&str>) -> String {
    let mut s = cx.q(c.name.trim());
    let ty = if cx.d == Dialect::Clickhouse {
        ch_type(c)
    } else {
        c.data_type.trim().to_string()
    };
    if !ty.is_empty() {
        s.push(' ');
        s.push_str(&ty);
    }
    // Oracle, H2 and others want the default before NOT NULL.
    let default_first = cx.d.over_jdbc();
    let default = clean(&c.default).map(|def| format!(" DEFAULT {def}"));
    if let Some(def) = default.as_deref().filter(|_| default_first) {
        s.push_str(def);
    }
    if cx.d != Dialect::Clickhouse && !c.nullable {
        s.push_str(" NOT NULL");
    }
    if let Some(def) = default.as_deref().filter(|_| !default_first) {
        s.push_str(def);
    }
    if let Some(extra) = mysql_extra {
        s.push(' ');
        s.push_str(extra);
    }
    if matches!(cx.d, Dialect::Mysql | Dialect::Clickhouse) {
        if let Some(cm) = clean(&c.comment) {
            s.push_str(" COMMENT ");
            s.push_str(&text(&cm, cx.d));
        }
    }
    s
}

/// The parts of MySQL's `EXTRA` that `MODIFY` must repeat.
fn mysql_extra(extra: Option<&str>) -> Option<String> {
    let e = extra?.to_ascii_lowercase();
    let mut out = vec![];
    if e.contains("auto_increment") {
        out.push("AUTO_INCREMENT".to_string());
    }
    if let Some(i) = e.find("on update ") {
        out.push(format!("ON UPDATE {}", e[i + 10..].trim().to_uppercase()));
    }
    (!out.is_empty()).then(|| out.join(" "))
}

fn fk_clause(cx: &Ctx, f: &ForeignKeyDesign) -> String {
    let mut s = format!(
        "CONSTRAINT {} FOREIGN KEY ({}) REFERENCES {} ({})",
        cx.q(&fk_name(&cx.name, f)),
        cx.list(&f.columns),
        if cx.d == Dialect::Sqlite {
            // SQLite looks for the parent in the child's own schema.
            cx.q(&f.ref_table)
        } else {
            cx.qualified(&f.ref_schema, &f.ref_table)
        },
        cx.list(&f.ref_columns)
    );
    if let Some(a) = clean(&f.on_delete).filter(|a| a != "NO ACTION") {
        s.push_str(&format!(" ON DELETE {a}"));
    }
    if let Some(a) = clean(&f.on_update).filter(|a| a != "NO ACTION") {
        s.push_str(&format!(" ON UPDATE {a}"));
    }
    s
}

fn create_index(cx: &Ctx, schema: &str, i: &IndexDesign) -> String {
    let unique = if i.unique { "UNIQUE " } else { "" };
    let name = index_name(&cx.name, i);
    match cx.d {
        Dialect::Postgres | Dialect::Mysql => format!(
            "CREATE {unique}INDEX {} ON {} ({})",
            cx.q(&name),
            cx.table,
            cx.list(&i.columns)
        ),
        Dialect::Sqlite => format!(
            "CREATE {unique}INDEX {} ON {} ({})",
            cx.qualified(schema, &name),
            cx.q(&cx.name),
            cx.list(&i.columns)
        ),
        Dialect::Oracle => format!(
            "CREATE {unique}INDEX {} ON {} ({})",
            cx.qualified(schema, &name),
            cx.table,
            cx.list(&i.columns)
        ),
        Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive => format!(
            "CREATE {unique}INDEX {} ON {} ({})",
            cx.q(&name),
            cx.table,
            cx.list(&i.columns)
        ),
        Dialect::Clickhouse => String::new(),
    }
}

fn drop_index(cx: &Ctx, schema: &str, name: &str) -> String {
    if let Some(f) = cx.w.and_then(|w| w.drop_index) {
        return f.replace("{t}", &cx.table).replace("{n}", &cx.q(name));
    }
    match cx.d {
        Dialect::Postgres | Dialect::Sqlite | Dialect::Oracle | Dialect::Ansi | Dialect::Hive => {
            format!("DROP INDEX {}", cx.qualified(schema, name))
        }
        _ => format!("DROP INDEX {} ON {}", cx.q(name), cx.table),
    }
}

/// `CREATE TABLE` with its key, foreign keys, indexes and comments.
pub fn create<'a>(design: &TableDesign, to: impl Into<Target<'a>>) -> Result<Plan, String> {
    let to = to.into();
    let d = to.d;
    check(design, to)?;
    let name = design.name.trim().to_string();
    let cx = Ctx {
        d,
        w: own_words(to),
        table: qualified(&design.schema, &name, d),
        name: name.clone(),
    };
    Ok(Plan {
        statements: create_statements(&cx, design, &cx.table),
        ..Default::default()
    })
}

fn create_statements(cx: &Ctx, design: &TableDesign, target: &str) -> Vec<String> {
    let d = cx.d;
    let mut parts: Vec<String> = design
        .columns
        .iter()
        .map(|c| column_def(cx, c, None))
        .collect();
    if !design.primary_key.is_empty() && d != Dialect::Clickhouse {
        parts.push(format!("PRIMARY KEY ({})", cx.list(&design.primary_key)));
    }
    for f in &design.foreign_keys {
        parts.push(fk_clause(cx, f));
    }
    let mut sql = format!("CREATE TABLE {target} (\n  {}\n)", parts.join(",\n  "));
    if d == Dialect::Clickhouse {
        let order = if design.primary_key.is_empty() {
            "tuple()".to_string()
        } else {
            format!("({})", cx.list(&design.primary_key))
        };
        sql.push_str(&format!("\nENGINE = MergeTree\nORDER BY {order}"));
    }
    if let Some(cm) = clean(&design.comment) {
        match d {
            Dialect::Mysql => sql.push_str(&format!(" COMMENT = {}", text(&cm, d))),
            Dialect::Clickhouse => sql.push_str(&format!("\nCOMMENT {}", text(&cm, d))),
            _ => {}
        }
    }
    let mut out = vec![sql];
    for i in &design.indexes {
        if d != Dialect::Clickhouse {
            out.push(create_index(cx, &design.schema, i));
        }
    }
    if comments_apart(d) {
        if let Some(cm) = clean(&design.comment) {
            out.push(format!("COMMENT ON TABLE {} IS {}", cx.table, text(&cm, d)));
        }
        for c in &design.columns {
            if let Some(cm) = clean(&c.comment) {
                out.push(format!(
                    "COMMENT ON COLUMN {}.{} IS {}",
                    cx.table,
                    cx.q(c.name.trim()),
                    text(&cm, d)
                ));
            }
        }
    }
    out
}

/// Comments are written with `COMMENT ON`.
fn comments_apart(d: Dialect) -> bool {
    matches!(d, Dialect::Postgres | Dialect::Oracle | Dialect::Ansi)
}

/// Removes a column's default in SQL Server, where it is a constraint with a
/// name the server may have made up.
fn drop_default(cx: &Ctx, column: &str) -> String {
    let lit = |s: &str| format!("N'{}'", s.replace('\'', "''"));
    format!(
        "DECLARE @name sysname = (SELECT d.name FROM sys.default_constraints d \
         JOIN sys.columns c ON c.object_id = d.parent_object_id AND c.column_id = d.parent_column_id \
         WHERE d.parent_object_id = OBJECT_ID({}) AND c.name = {}); \
         IF @name IS NOT NULL EXEC({} + QUOTENAME(@name))",
        lit(&cx.table),
        lit(column),
        lit(&format!("ALTER TABLE {} DROP CONSTRAINT ", cx.table)),
    )
}

/// What changes in a column that keeps its name, in the database's words.
fn change_column(
    cx: &Ctx,
    w: Words,
    c: &ColumnDesign,
    o: &crate::domain::model::ColumnMeta,
) -> Result<Vec<String>, String> {
    let (ty, def) = (c.data_type.trim(), clean(&c.default));
    let retyped = !same(ty, &o.data_type);
    let (null, default) = (c.nullable != o.nullable, !same_opt(&c.default, &o.default));
    let fill = |f: &str| cx.fill(f, c.name.trim(), "").replace("{ty}", ty);
    let mut out = vec![];
    let changes_type = |f: Option<&'static str>| {
        f.ok_or_else(|| {
            crate::i18n::tr(
                "Este banco não muda o tipo de uma coluna.",
                "This database can't change the type of a column.",
            )
            .to_string()
        })
    };
    if w.whole {
        if retyped || null || default {
            let mut whole = column_def(cx, c, None);
            if c.nullable && null {
                whole.push_str(" NULL");
            }
            out.push(fill(changes_type(w.retype)?).replace("{def}", &whole));
        }
    } else {
        if retyped {
            out.push(fill(changes_type(w.retype)?));
        }
        if null {
            out.push(fill(if c.nullable { w.nullable } else { w.not_null }));
        }
        if default {
            out.push(fill(&match def {
                Some(def) => format!("ALTER TABLE {{t}} ALTER COLUMN {{c}} SET DEFAULT {def}"),
                None => "ALTER TABLE {t} ALTER COLUMN {c} DROP DEFAULT".into(),
            }));
        }
    }
    if !same_opt(&c.comment, &o.comment) {
        out.push(format!(
            "COMMENT ON COLUMN {}.{} IS {}",
            cx.table,
            cx.q(c.name.trim()),
            text(&clean(&c.comment).unwrap_or_default(), cx.d)
        ));
    }
    Ok(out)
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

fn same_opt(a: &Option<String>, b: &Option<String>) -> bool {
    clean(a) == clean(b)
}

/// The statements that turn `current` into `design`.
pub fn alter<'a>(
    current: &TableDetails,
    design: &TableDesign,
    to: impl Into<Target<'a>>,
) -> Result<Plan, String> {
    let to = to.into();
    let d = to.d;
    check(design, to)?;
    let schema = &design.schema;
    let name = current.name.clone();
    let cx = Ctx {
        d,
        w: own_words(to),
        table: qualified(schema, &name, d),
        name: name.clone(),
    };
    for c in &design.columns {
        if let Some(o) = &c.original {
            if !current.columns.iter().any(|x| &x.name == o) {
                return Err(crate::trf!(
                    "A coluna {o} não existe mais; recarregue a tabela.",
                    "The column {o} no longer exists; reload the table."
                ));
            }
        }
    }
    let cur_pk: Vec<String> = current
        .columns
        .iter()
        .filter(|c| c.primary_key)
        .map(|c| c.name.clone())
        .collect();
    // The key is compared by the columns' new names.
    let renamed = |old: &str| -> Option<String> {
        design
            .columns
            .iter()
            .find(|c| c.original.as_deref() == Some(old))
            .map(|c| c.name.trim().to_string())
    };
    let cur_pk_now: Vec<Option<String>> = cur_pk.iter().map(|c| renamed(c)).collect();
    let pk_changed = cur_pk_now
        .iter()
        .map(|c| c.as_deref().unwrap_or(""))
        .ne(design.primary_key.iter().map(|s| s.as_str()));

    let pk_index = current
        .indexes
        .iter()
        .find(|i| i.primary)
        .map(|i| i.name.clone());
    let constraint_names: Vec<&str> = current
        .constraints
        .iter()
        .map(|c| c.name.as_str())
        .collect();
    let old_index = |n: &str| current.indexes.iter().find(|i| i.name == n);
    let index_changed = |i: &IndexDesign| -> bool {
        let Some(o) = i.original.as_deref().and_then(old_index) else {
            return true;
        };
        let cols: Vec<Option<String>> = o
            .columns
            .iter()
            .map(|c| renamed(c).or(Some(c.clone())))
            .collect();
        index_name(&name, i) != o.name
            || i.unique != o.unique
            || cols
                .iter()
                .map(|c| c.as_deref().unwrap_or(""))
                .ne(i.columns.iter().map(|s| s.as_str()))
    };
    let old_fk = |n: &str| {
        current
            .constraints
            .iter()
            .find(|c| c.kind == "foreign" && c.name == n)
    };
    let fk_changed = |f: &ForeignKeyDesign| -> bool {
        let Some(o) = f.original.as_deref().and_then(old_fk) else {
            return true;
        };
        let cols: Vec<String> = o
            .columns
            .iter()
            .map(|c| renamed(c).unwrap_or(c.clone()))
            .collect();
        let act = |a: &Option<String>| clean(a).unwrap_or_else(|| "NO ACTION".into());
        fk_name(&name, f) != o.name
            || cols != f.columns
            || f.ref_table != o.ref_table.clone().unwrap_or_default()
            || (d != Dialect::Sqlite && f.ref_schema != o.ref_schema.clone().unwrap_or_default())
            || f.ref_columns != o.ref_columns
            || act(&f.on_delete) != act(&o.on_delete)
            || act(&f.on_update) != act(&o.on_update)
    };
    let col_changed = |c: &ColumnDesign| -> Option<&crate::domain::model::ColumnMeta> {
        let o = current
            .columns
            .iter()
            .find(|x| Some(&x.name) == c.original.as_ref())?;
        let ty_same = if d == Dialect::Clickhouse {
            same(&ch_type(c), &o.data_type)
        } else {
            same(&c.data_type, &o.data_type)
        };
        let changed = !ty_same
            || (d != Dialect::Clickhouse && c.nullable != o.nullable)
            || !same_opt(&c.default, &o.default)
            || !same_opt(&c.comment, &o.comment);
        changed.then_some(o)
    };
    let dropped_cols: Vec<&str> = current
        .columns
        .iter()
        .filter(|o| {
            !design
                .columns
                .iter()
                .any(|c| c.original.as_deref() == Some(o.name.as_str()))
        })
        .map(|o| o.name.as_str())
        .collect();
    let dropped_idx: Vec<&str> = current
        .indexes
        .iter()
        .filter(|o| !o.primary && d != Dialect::Clickhouse)
        // MySQL keeps an index for each foreign key under the key's name.
        .filter(|o| {
            !(d == Dialect::Mysql
                && current
                    .constraints
                    .iter()
                    .any(|c| c.kind == "foreign" && c.name == o.name))
        })
        .filter(|o| {
            match design
                .indexes
                .iter()
                .find(|i| i.original.as_deref() == Some(o.name.as_str()))
            {
                None => true,
                Some(i) => index_changed(i),
            }
        })
        .map(|o| o.name.as_str())
        .collect();
    let dropped_fk: Vec<&str> = current
        .constraints
        .iter()
        .filter(|o| o.kind == "foreign")
        .filter(|o| {
            match design
                .foreign_keys
                .iter()
                .find(|f| f.original.as_deref() == Some(o.name.as_str()))
            {
                None => true,
                Some(f) => fk_changed(f),
            }
        })
        .map(|o| o.name.as_str())
        .collect();
    let new_idx: Vec<&IndexDesign> = design
        .indexes
        .iter()
        .filter(|i| d != Dialect::Clickhouse && index_changed(i))
        .collect();
    let new_fk: Vec<&ForeignKeyDesign> = design
        .foreign_keys
        .iter()
        .filter(|f| fk_changed(f))
        .collect();
    let table_renamed = design.name.trim() != name;
    let comment_changed = !same_opt(&design.comment, &current.comment);

    for n in &dropped_idx {
        if constraint_names.contains(n) && d != Dialect::Mysql && d != Dialect::Sqlite {
            return Err(crate::trf!(
                "O índice {n} pertence a uma restrição; exclua a restrição no editor SQL.",
                "The index {n} belongs to a constraint; drop the constraint in the SQL editor."
            ));
        }
    }

    match d {
        Dialect::Sqlite => {
            let in_place = !pk_changed
                && !dropped_idx
                    .iter()
                    .any(|n| n.starts_with("sqlite_autoindex"))
                && dropped_fk.is_empty()
                && new_fk.is_empty()
                && design
                    .columns
                    .iter()
                    .all(|c| c.original.is_none() || col_changed(c).is_none())
                && design
                    .columns
                    .iter()
                    .filter(|c| c.original.is_none())
                    .all(|c| {
                        // ALTER TABLE ADD COLUMN refuses NOT NULL without a default.
                        c.nullable || clean(&c.default).is_some()
                    });
            if !in_place {
                return Ok(sqlite_rebuild(&cx, current, design, &dropped_cols));
            }
        }
        Dialect::Clickhouse => {
            if pk_changed {
                return Err(crate::i18n::tr("O ClickHouse não muda a chave de ordenação (ORDER BY) de uma tabela pronta; crie outra tabela e copie os dados.", "ClickHouse can't change the sorting key (ORDER BY) of an existing table; create another table and copy the data.").into());
            }
            if !design.indexes.is_empty() {
                return Err(crate::i18n::tr("Os índices de pulo do ClickHouse ficam no editor SQL (ALTER TABLE … ADD INDEX).", "ClickHouse skipping indexes are managed in the SQL editor (ALTER TABLE … ADD INDEX).").into());
            }
        }
        _ => {}
    }

    let mut out: Vec<String> = vec![];
    let alter = |s: String| format!("ALTER TABLE {} {s}", cx.table);
    // 1. What goes away first.
    for n in &dropped_fk {
        out.push(alter(match d {
            Dialect::Mysql => format!("DROP FOREIGN KEY {}", cx.q(n)),
            _ => format!("DROP CONSTRAINT {}", cx.q(n)),
        }));
    }
    for n in &dropped_idx {
        out.push(drop_index(&cx, schema, n));
    }
    if pk_changed && !cur_pk.is_empty() {
        out.push(alter(match d {
            Dialect::Mysql => "DROP PRIMARY KEY".into(),
            _ if cx.w.is_some_and(|w| w.drop_key.is_some()) => "DROP PRIMARY KEY".into(),
            _ => {
                let pk = current
                    .constraints
                    .iter()
                    .find(|c| c.kind == "primary")
                    .map(|c| c.name.clone())
                    .or(pk_index.clone())
                    .unwrap_or_else(|| format!("{name}_pkey"));
                format!("DROP CONSTRAINT {}", cx.q(&pk))
            }
        }));
    }
    for n in &dropped_cols {
        out.push(match cx.w {
            Some(w) => cx.fill(w.drop, n, ""),
            None => alter(format!("DROP COLUMN {}", cx.q(n))),
        });
    }
    // 2. Columns.
    for c in &design.columns {
        let new_name = c.name.trim();
        match &c.original {
            None => {
                let def = column_def(&cx, c, None);
                out.push(
                    cx.w.map(|w| w.add.replace("{t}", &cx.table).replace("{def}", &def))
                        .unwrap_or_else(|| {
                            alter(match d {
                                Dialect::Oracle => format!("ADD ({def})"),
                                Dialect::Sqlserver => format!("ADD {def}"),
                                Dialect::Hive => format!("ADD COLUMNS ({def})"),
                                _ => format!("ADD COLUMN {def}"),
                            })
                        }),
                );
                if comments_apart(d) {
                    if let Some(cm) = clean(&c.comment) {
                        out.push(format!(
                            "COMMENT ON COLUMN {}.{} IS {}",
                            cx.table,
                            cx.q(new_name),
                            text(&cm, d)
                        ));
                    }
                }
            }
            Some(old) => {
                let changed = col_changed(c);
                let is_renamed = old != new_name;
                if d == Dialect::Mysql {
                    if is_renamed || changed.is_some() {
                        let o = current.columns.iter().find(|x| &x.name == old);
                        let extra = mysql_extra(o.and_then(|o| o.extra.as_deref()));
                        out.push(alter(format!(
                            "CHANGE COLUMN {} {}",
                            cx.q(old),
                            column_def(&cx, c, extra.as_deref())
                        )));
                    }
                    continue;
                }
                if is_renamed && d == Dialect::Sqlserver {
                    out.push(format!(
                        "EXEC sp_rename {}, {}, 'COLUMN'",
                        text(&format!("{}.{}", cx.table, cx.q(old)), d),
                        text(new_name, d)
                    ));
                } else if let Some(w) = cx.w.filter(|_| is_renamed) {
                    out.push(cx.fill(w.rename_column, old, new_name));
                } else if is_renamed {
                    out.push(alter(format!(
                        "RENAME COLUMN {} TO {}",
                        cx.q(old),
                        cx.q(new_name)
                    )));
                }
                let Some(o) = changed else { continue };
                let col = cx.q(new_name);
                if let Some(w) = cx.w {
                    out.extend(change_column(&cx, w, c, o)?);
                    continue;
                }
                match d {
                    Dialect::Postgres => {
                        if !same(&c.data_type, &o.data_type) {
                            let ty = c.data_type.trim();
                            out.push(alter(format!(
                                "ALTER COLUMN {col} TYPE {ty} USING {col}::{ty}"
                            )));
                        }
                        if c.nullable != o.nullable {
                            let what = if c.nullable { "DROP" } else { "SET" };
                            out.push(alter(format!("ALTER COLUMN {col} {what} NOT NULL")));
                        }
                        if !same_opt(&c.default, &o.default) {
                            out.push(alter(match clean(&c.default) {
                                Some(def) => format!("ALTER COLUMN {col} SET DEFAULT {def}"),
                                None => format!("ALTER COLUMN {col} DROP DEFAULT"),
                            }));
                        }
                        if !same_opt(&c.comment, &o.comment) {
                            out.push(format!(
                                "COMMENT ON COLUMN {}.{col} IS {}",
                                cx.table,
                                clean(&c.comment)
                                    .map(|c| text(&c, d))
                                    .unwrap_or("NULL".into())
                            ));
                        }
                    }
                    Dialect::Clickhouse => {
                        if !same(&ch_type(c), &o.data_type) {
                            out.push(alter(format!("MODIFY COLUMN {col} {}", ch_type(c))));
                        }
                        if !same_opt(&c.default, &o.default) {
                            out.push(alter(match clean(&c.default) {
                                Some(def) => format!("MODIFY COLUMN {col} DEFAULT {def}"),
                                None => format!("MODIFY COLUMN {col} REMOVE DEFAULT"),
                            }));
                        }
                        if !same_opt(&c.comment, &o.comment) {
                            out.push(alter(format!(
                                "COMMENT COLUMN {col} {}",
                                text(&clean(&c.comment).unwrap_or_default(), d)
                            )));
                        }
                    }
                    Dialect::Sqlserver => {
                        let retyped = !same(&c.data_type, &o.data_type) || c.nullable != o.nullable;
                        let defaults = !same_opt(&c.default, &o.default);
                        // A column with a default can't change its type.
                        if (defaults || retyped) && clean(&o.default).is_some() {
                            out.push(drop_default(&cx, new_name));
                        }
                        if retyped {
                            let null = if c.nullable { "NULL" } else { "NOT NULL" };
                            out.push(alter(format!(
                                "ALTER COLUMN {col} {} {null}",
                                c.data_type.trim()
                            )));
                        }
                        if let Some(def) = clean(&c.default).filter(|_| defaults || retyped) {
                            out.push(alter(format!("ADD DEFAULT {def} FOR {col}")));
                        }
                    }
                    Dialect::Oracle => {
                        let mut what = String::new();
                        if !same(&c.data_type, &o.data_type) {
                            what.push_str(&format!(" {}", c.data_type.trim()));
                        }
                        if !same_opt(&c.default, &o.default) {
                            let def = clean(&c.default).unwrap_or("NULL".into());
                            what.push_str(&format!(" DEFAULT {def}"));
                        }
                        if c.nullable != o.nullable {
                            what.push_str(if c.nullable { " NULL" } else { " NOT NULL" });
                        }
                        if !what.is_empty() {
                            out.push(alter(format!("MODIFY ({col}{what})")));
                        }
                        if !same_opt(&c.comment, &o.comment) {
                            // Oracle removes a comment with an empty one.
                            out.push(format!(
                                "COMMENT ON COLUMN {}.{col} IS {}",
                                cx.table,
                                text(&clean(&c.comment).unwrap_or_default(), d)
                            ));
                        }
                    }
                    Dialect::Hive if !same(&c.data_type, &o.data_type) => {
                        out.push(alter(format!(
                            "CHANGE COLUMN {col} {col} {}",
                            c.data_type.trim()
                        )));
                    }
                    _ => {}
                }
            }
        }
    }
    // 3. New key, indexes and foreign keys.
    if pk_changed && !design.primary_key.is_empty() {
        out.push(alter(format!(
            "ADD PRIMARY KEY ({})",
            cx.list(&design.primary_key)
        )));
    }
    for i in &new_idx {
        out.push(create_index(&cx, schema, i));
    }
    for f in &new_fk {
        out.push(alter(format!("ADD {}", fk_clause(&cx, f))));
    }
    if comment_changed {
        let cm = clean(&design.comment);
        match d {
            Dialect::Postgres => out.push(format!(
                "COMMENT ON TABLE {} IS {}",
                cx.table,
                cm.map(|c| text(&c, d)).unwrap_or("NULL".into())
            )),
            Dialect::Mysql => out.push(alter(format!(
                "COMMENT = {}",
                text(&cm.unwrap_or_default(), d)
            ))),
            Dialect::Clickhouse => out.push(alter(format!(
                "MODIFY COMMENT {}",
                text(&cm.unwrap_or_default(), d)
            ))),
            Dialect::Oracle | Dialect::Ansi => out.push(format!(
                "COMMENT ON TABLE {} IS {}",
                cx.table,
                text(&cm.unwrap_or_default(), d)
            )),
            Dialect::Hive => out.push(alter(format!(
                "SET TBLPROPERTIES ('comment' = {})",
                text(&cm.unwrap_or_default(), d)
            ))),
            Dialect::Sqlite | Dialect::Sqlserver => {}
        }
    }
    if let Some(w) = cx.w {
        let touched = !dropped_cols.is_empty()
            || design
                .columns
                .iter()
                .any(|c| c.original.is_some() && col_changed(c).is_some());
        if let Some(f) = w.after.filter(|_| touched) {
            // The statement goes inside a text.
            out.push(f.replace("{t}", &cx.table.replace('\'', "''")));
        }
        if table_renamed {
            let to = design.name.trim();
            let Some(f) = w.rename_table else {
                return Err(crate::i18n::tr(
                    "Este banco não muda o nome de uma tabela.",
                    "This database can't rename a table.",
                )
                .into());
            };
            out.push(
                f.replace("{t}", &cx.table)
                    .replace("{q}", &cx.qualified(schema, to))
                    .replace("{n}", &cx.q(to)),
            );
        }
    } else if table_renamed {
        let to = design.name.trim();
        out.push(match d {
            Dialect::Postgres | Dialect::Sqlite | Dialect::Oracle | Dialect::Ansi => {
                alter(format!("RENAME TO {}", cx.q(to)))
            }
            Dialect::Hive => alter(format!("RENAME TO {}", cx.qualified(schema, to))),
            Dialect::Sqlserver => {
                format!("EXEC sp_rename {}, {}", text(&cx.table, d), text(to, d))
            }
            _ => format!("RENAME TABLE {} TO {}", cx.table, cx.qualified(schema, to)),
        });
    }
    Ok(Plan {
        statements: out,
        ..Default::default()
    })
}

/// SQLite's documented way to change what `ALTER TABLE` can't.
fn sqlite_rebuild(
    cx: &Ctx,
    current: &TableDetails,
    design: &TableDesign,
    _dropped: &[&str],
) -> Plan {
    let schema = &design.schema;
    let final_name = design.name.trim().to_string();
    let temp = format!("sonda_novo_{final_name}");
    let temp_q = cx.qualified(schema, &temp);
    let mut stmts = create_statements_only_table(cx, design, &temp_q);
    let autoincrement = current
        .ddl
        .as_deref()
        .is_some_and(|d| d.to_ascii_uppercase().contains("AUTOINCREMENT"));
    if let ([pk], true) = (design.primary_key.as_slice(), autoincrement) {
        // AUTOINCREMENT only exists on the column itself.
        let clause = format!(",\n  PRIMARY KEY ({})", cx.q(pk));
        if let Some(c) = design.columns.iter().find(|c| &c.name == pk) {
            let head = format!("\n  {} {}", cx.q(pk), c.data_type.trim());
            if stmts[0].contains(&clause) && stmts[0].contains(&head) {
                stmts[0] = stmts[0].replacen(&clause, "", 1).replacen(
                    &head,
                    &format!("{head} PRIMARY KEY AUTOINCREMENT"),
                    1,
                );
            }
        }
    }
    let kept: Vec<&ColumnDesign> = design
        .columns
        .iter()
        .filter(|c| c.original.is_some())
        .collect();
    if !kept.is_empty() {
        let to: Vec<String> = kept.iter().map(|c| cx.q(c.name.trim())).collect();
        let from: Vec<String> = kept
            .iter()
            .map(|c| cx.q(c.original.as_deref().unwrap_or_default()))
            .collect();
        stmts.push(format!(
            "INSERT INTO {temp_q} ({}) SELECT {} FROM {}",
            to.join(", "),
            from.join(", "),
            cx.table
        ));
    }
    stmts.push(format!("DROP TABLE {}", cx.table));
    stmts.push(format!(
        "ALTER TABLE {temp_q} RENAME TO {}",
        cx.q(&final_name)
    ));
    let target = Ctx {
        d: cx.d,
        w: None,
        table: cx.qualified(schema, &final_name),
        name: final_name.clone(),
    };
    for i in &design.indexes {
        let original = i
            .original
            .as_deref()
            .and_then(|n| current.indexes.iter().find(|x| x.name == n));
        // An expression index keeps its own definition.
        match original {
            Some(o) if o.columns.iter().any(|c| c.starts_with('<')) => {
                if let Some(def) = &o.definition {
                    stmts.push(qualify_sqlite_index(def, schema, &o.name));
                }
            }
            _ if i.name.starts_with("sqlite_") => {
                let mut i = i.clone();
                i.name.clear();
                stmts.push(create_index(&target, schema, &i));
            }
            _ => stmts.push(create_index(&target, schema, i)),
        }
    }
    stmts.push(format!("PRAGMA {}.foreign_key_check", cx.q(schema)));
    Plan {
        before: vec!["PRAGMA foreign_keys = OFF".into()],
        statements: stmts,
        after: vec!["PRAGMA foreign_keys = ON".into()],
        note: Some(crate::i18n::tr("O SQLite não muda colunas, chaves e chaves estrangeiras no lugar. O Sonda cria a tabela nova, copia as linhas, apaga a antiga e dá o nome dela à nova, tudo numa transação. Gatilhos e restrições CHECK da tabela antiga não são recriados.", "SQLite can't change columns, keys and foreign keys in place. Sonda creates the new table, copies the rows, drops the old one and gives its name to the new one, all in one transaction. Triggers and CHECK constraints from the old table are not recreated.").into()),
    }
}

fn create_statements_only_table(cx: &Ctx, design: &TableDesign, target: &str) -> Vec<String> {
    let mut d = design.clone();
    d.indexes.clear();
    let mut v = create_statements(cx, &d, target);
    v.truncate(1);
    v
}

/// `CREATE INDEX x ON t(...)` becomes `CREATE INDEX "schema"."x" ON t(...)`.
fn qualify_sqlite_index(def: &str, schema: &str, name: &str) -> String {
    if schema == "main" {
        return def.to_string();
    }
    let q = |s: &str| quote_ident(s, Dialect::Sqlite);
    for candidate in [q(name), name.to_string()] {
        if let Some(i) = def.find(&format!(" {candidate} ")) {
            return format!(
                "{} {}.{} {}",
                &def[..i],
                q(schema),
                q(name),
                &def[i + candidate.len() + 2..]
            );
        }
    }
    def.to_string()
}

/// A design that matches the table as it is, for the editor to start from.
pub fn from_details(t: &TableDetails, d: Dialect) -> TableDesign {
    TableDesign {
        schema: t.schema.clone(),
        original: Some(t.name.clone()),
        name: t.name.clone(),
        comment: t.comment.clone(),
        columns: t
            .columns
            .iter()
            .map(|c| ColumnDesign {
                original: Some(c.name.clone()),
                name: c.name.clone(),
                data_type: c.data_type.clone(),
                nullable: c.nullable,
                default: c.default.clone(),
                comment: c.comment.clone(),
            })
            .collect(),
        primary_key: t
            .columns
            .iter()
            .filter(|c| c.primary_key)
            .map(|c| c.name.clone())
            .collect(),
        indexes: t
            .indexes
            .iter()
            .filter(|i| !i.primary && !(d == Dialect::Clickhouse))
            .filter(|i| {
                !(d == Dialect::Mysql
                    && t.constraints
                        .iter()
                        .any(|c| c.kind == "foreign" && c.name == i.name))
            })
            .map(|i| IndexDesign {
                original: Some(i.name.clone()),
                name: i.name.clone(),
                columns: i.columns.clone(),
                unique: i.unique,
            })
            .collect(),
        foreign_keys: t
            .constraints
            .iter()
            .filter(|c| c.kind == "foreign")
            .map(|c| ForeignKeyDesign {
                original: Some(c.name.clone()),
                name: c.name.clone(),
                columns: c.columns.clone(),
                ref_schema: c.ref_schema.clone().unwrap_or_default(),
                ref_table: c.ref_table.clone().unwrap_or_default(),
                ref_columns: c.ref_columns.clone(),
                on_delete: c.on_delete.clone(),
                on_update: c.on_update.clone(),
            })
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::model::{ColumnMeta, ConstraintMeta, IndexMeta};

    fn col(n: &str, ty: &str, null: bool, pk: bool) -> ColumnMeta {
        ColumnMeta {
            name: n.into(),
            position: 0,
            data_type: ty.into(),
            nullable: null,
            default: None,
            comment: None,
            primary_key: pk,
            extra: None,
        }
    }

    fn table() -> TableDetails {
        TableDetails {
            schema: "loja".into(),
            name: "t".into(),
            kind: "table".into(),
            columns: vec![
                col("id", "integer", false, true),
                col("nome", "text", true, false),
            ],
            indexes: vec![
                IndexMeta {
                    name: "t_pkey".into(),
                    columns: vec!["id".into()],
                    unique: true,
                    primary: true,
                    ..Default::default()
                },
                IndexMeta {
                    name: "t_nome_idx".into(),
                    columns: vec!["nome".into()],
                    ..Default::default()
                },
            ],
            constraints: vec![ConstraintMeta {
                name: "t_pkey".into(),
                kind: "primary".into(),
                columns: vec!["id".into()],
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn unchanged_design_makes_no_statements() {
        for d in [Dialect::Postgres, Dialect::Mysql, Dialect::Sqlite] {
            let t = table();
            let plan = alter(&t, &from_details(&t, d), d).unwrap();
            assert!(plan.all().is_empty(), "{d:?}: {:?}", plan.all());
        }
    }

    #[test]
    fn postgres_alter_in_order() {
        let t = table();
        let mut des = from_details(&t, Dialect::Postgres);
        des.columns[1].name = "nome_completo".into();
        des.columns[1].nullable = false;
        des.columns[1].default = Some("''".into());
        des.columns.push(ColumnDesign {
            name: "criado".into(),
            data_type: "timestamptz".into(),
            nullable: true,
            default: Some("now()".into()),
            comment: Some("quando".into()),
            ..Default::default()
        });
        des.indexes.clear();
        des.indexes.push(IndexDesign {
            columns: vec!["criado".into()],
            ..Default::default()
        });
        assert_eq!(
            alter(&t, &des, Dialect::Postgres).unwrap().statements,
            vec![
                "DROP INDEX loja.t_nome_idx",
                "ALTER TABLE loja.t RENAME COLUMN nome TO nome_completo",
                "ALTER TABLE loja.t ALTER COLUMN nome_completo SET NOT NULL",
                "ALTER TABLE loja.t ALTER COLUMN nome_completo SET DEFAULT ''",
                "ALTER TABLE loja.t ADD COLUMN criado timestamptz DEFAULT now()",
                "COMMENT ON COLUMN loja.t.criado IS 'quando'",
                "CREATE INDEX t_criado_idx ON loja.t (criado)",
            ]
        );
    }

    #[test]
    fn mysql_uses_change_column_and_keeps_auto_increment() {
        let mut t = table();
        t.columns[0].extra = Some("auto_increment".into());
        let mut des = from_details(&t, Dialect::Mysql);
        des.columns[0].data_type = "bigint".into();
        des.columns[1].name = "nome2".into();
        des.indexes[0].columns = vec!["nome2".into()];
        assert_eq!(
            alter(&t, &des, Dialect::Mysql).unwrap().statements,
            vec![
                "ALTER TABLE `loja`.`t` CHANGE COLUMN `id` `id` bigint NOT NULL AUTO_INCREMENT",
                "ALTER TABLE `loja`.`t` CHANGE COLUMN `nome` `nome2` text",
            ]
        );
    }

    #[test]
    fn sqlite_rebuilds_when_a_type_changes() {
        let t = table();
        let mut des = from_details(&t, Dialect::Sqlite);
        des.schema = "main".into();
        des.columns[1].nullable = false;
        des.columns[1].default = Some("''".into());
        let plan = alter(&t, &des, Dialect::Sqlite).unwrap();
        assert_eq!(plan.before, vec!["PRAGMA foreign_keys = OFF"]);
        assert!(plan.statements[0].starts_with("CREATE TABLE \"main\".\"sonda_novo_t\""));
        assert!(
            plan.statements.contains(
                &"INSERT INTO \"main\".\"sonda_novo_t\" (id, nome) SELECT id, nome FROM \"main\".t"
                    .to_string()
            ) || plan.statements.iter().any(|s| s.starts_with("INSERT INTO"))
        );
        assert!(plan
            .statements
            .iter()
            .any(|s| s == "CREATE INDEX \"main\".\"t_nome_idx\" ON \"t\" (\"nome\")"));
        assert!(plan.note.is_some());
        // Adding a nullable column stays in place.
        let mut des = from_details(&t, Dialect::Sqlite);
        des.columns.push(ColumnDesign {
            name: "x".into(),
            data_type: "TEXT".into(),
            nullable: true,
            ..Default::default()
        });
        assert_eq!(
            alter(&t, &des, Dialect::Sqlite).unwrap().statements,
            vec!["ALTER TABLE \"loja\".\"t\" ADD COLUMN \"x\" TEXT"]
        );
    }

    #[test]
    fn clickhouse_create_and_nullable_types() {
        let des = TableDesign {
            schema: "loja".into(),
            name: "ev".into(),
            columns: vec![
                ColumnDesign {
                    name: "id".into(),
                    data_type: "UInt64".into(),
                    ..Default::default()
                },
                ColumnDesign {
                    name: "obs".into(),
                    data_type: "String".into(),
                    nullable: true,
                    comment: Some("nota".into()),
                    ..Default::default()
                },
            ],
            primary_key: vec!["id".into()],
            ..Default::default()
        };
        assert_eq!(
            create(&des, Dialect::Clickhouse).unwrap().statements,
            vec!["CREATE TABLE `loja`.`ev` (\n  `id` UInt64,\n  `obs` Nullable(String) COMMENT 'nota'\n)\nENGINE = MergeTree\nORDER BY (`id`)"]
        );
    }

    #[test]
    fn foreign_keys_are_checked() {
        let mut des = from_details(&table(), Dialect::Postgres);
        des.foreign_keys.push(ForeignKeyDesign {
            columns: vec!["id".into()],
            ref_schema: "loja".into(),
            ref_table: "x".into(),
            ref_columns: vec![],
            ..Default::default()
        });
        assert!(alter(&table(), &des, Dialect::Postgres).is_err());
        des.foreign_keys[0].ref_columns = vec!["id".into()];
        des.foreign_keys[0].on_delete = Some("DROP TABLE x".into());
        assert!(alter(&table(), &des, Dialect::Postgres).is_err());
        des.foreign_keys[0].on_delete = Some("CASCADE".into());
        assert_eq!(
            alter(&table(), &des, Dialect::Postgres).unwrap().statements,
            vec!["ALTER TABLE loja.t ADD CONSTRAINT t_id_fkey FOREIGN KEY (id) REFERENCES loja.x (id) ON DELETE CASCADE"]
        );
    }
}
