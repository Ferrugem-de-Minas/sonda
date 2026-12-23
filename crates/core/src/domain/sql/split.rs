//! SQL script splitter.
//!
//! Splits a script into statements while respecting the lexical rules of each
//! dialect: quoted strings and identifiers, line and block comments (nested in
//! PostgreSQL), PostgreSQL dollar quoting (`$$`, `$tag$`), `E'...'` escape
//! strings, MySQL backslash escapes, `#` comments and the client-side
//! `DELIMITER` command, and `BEGIN ... END` bodies of triggers, procedures and
//! `BEGIN ATOMIC` functions.
//!
//! Block and bracket edge cases follow DBeaver CE's SQLScriptParser
//! (plugins/org.jkiss.dbeaver.model.sql, Apache-2.0); see the
//! `dbeaver_block_cases` test and NOTICE.
//!
//! Offsets are returned in UTF-16 code units, so the editor can use them as-is.

use serde::Serialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, serde::Deserialize, ts_rs::TS)]
#[ts(export)]
#[serde(rename_all = "lowercase")]
pub enum Dialect {
    #[default]
    Postgres,
    Mysql,
    Sqlite,
    Clickhouse,
    // The ones below are reached through JDBC drivers.
    Oracle,
    /// SQL Server and Sybase.
    Sqlserver,
    /// Any other database that follows the standard (Db2, H2, Trino…).
    Ansi,
    /// Those that quote names with backticks (Hive, Spark, BigQuery…).
    Hive,
}

impl Dialect {
    /// Reached through the JDBC bridge, where all Sonda knows about the
    /// database is what its driver tells.
    pub fn over_jdbc(self) -> bool {
        matches!(
            self,
            Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive
        )
    }

    /// Text can escape characters with a backslash.
    fn backslash(self) -> bool {
        matches!(self, Dialect::Mysql | Dialect::Clickhouse | Dialect::Hive)
    }
}

/// `#` starts a line comment in MySQL, and in ClickHouse when a space or `!` follows.
fn hash_comment(dialect: Dialect, next: char) -> bool {
    match dialect {
        Dialect::Mysql => true,
        Dialect::Clickhouse => next == ' ' || next == '!' || next == '\n' || next == '\0',
        _ => false,
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, ts_rs::TS)]
#[ts(export)]
pub struct Statement {
    pub text: String,
    /// UTF-16 offset of the first character of the statement.
    pub start: usize,
    /// UTF-16 offset just past the statement text (delimiter excluded).
    pub end: usize,
}

#[derive(Debug, Clone)]
pub struct SplitOptions {
    /// A blank line ends a statement (outside strings, comments and blocks).
    pub blank_line_delimiter: bool,
}

impl Default for SplitOptions {
    fn default() -> Self {
        Self {
            blank_line_delimiter: true,
        }
    }
}

pub fn split(sql: &str, dialect: Dialect) -> Vec<Statement> {
    split_with(sql, dialect, &SplitOptions::default())
}

struct Splitter<'a> {
    c: Vec<char>,
    u16: Vec<usize>, // u16[i] = utf16 offset of char i; len = c.len()+1
    dialect: Dialect,
    opts: &'a SplitOptions,
    out: Vec<Statement>,
}

fn is_ident(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_' || ch == '$'
}

pub fn split_with(sql: &str, dialect: Dialect, opts: &SplitOptions) -> Vec<Statement> {
    let c: Vec<char> = sql.chars().collect();
    let mut u16 = Vec::with_capacity(c.len() + 1);
    let mut acc = 0;
    for ch in &c {
        u16.push(acc);
        acc += ch.len_utf16();
    }
    u16.push(acc);
    let mut s = Splitter {
        c,
        u16,
        dialect,
        opts,
        out: vec![],
    };
    s.run();
    s.out
}

impl<'a> Splitter<'a> {
    fn at(&self, i: usize) -> char {
        *self.c.get(i).unwrap_or(&'\0')
    }

    fn starts_with_ci(&self, i: usize, word: &str) -> bool {
        word.chars()
            .enumerate()
            .all(|(k, w)| self.at(i + k).eq_ignore_ascii_case(&w))
    }

    fn push(&mut self, from: usize, to: usize) {
        // Trim whitespace on both ends; drop statements that are only comments.
        let mut a = from;
        let mut b = to;
        while a < b && self.c[a].is_whitespace() {
            a += 1;
        }
        while b > a && self.c[b - 1].is_whitespace() {
            b -= 1;
        }
        if a >= b {
            return;
        }
        let text: String = self.c[a..b].iter().collect();
        if strip_comments(&text, self.dialect).trim().is_empty() {
            return;
        }
        self.out.push(Statement {
            text,
            start: self.u16[a],
            end: self.u16[b],
        });
    }

    /// Skips a quoted section that starts at `i` (the opening quote) and
    /// returns the index just after it.
    fn skip_quoted(&self, i: usize, q: char, backslash: bool) -> usize {
        let n = self.c.len();
        let mut k = i + 1;
        while k < n {
            let ch = self.c[k];
            if backslash && ch == '\\' {
                k += 2;
                continue;
            }
            if ch == q {
                if self.at(k + 1) == q {
                    k += 2;
                    continue;
                }
                return k + 1;
            }
            k += 1;
        }
        n
    }

    /// If a dollar quote tag starts at `i`, returns its length.
    fn dollar_tag(&self, i: usize) -> Option<usize> {
        if self.at(i) != '$' {
            return None;
        }
        if i > 0 && is_ident(self.c[i - 1]) {
            return None;
        }
        let mut k = i + 1;
        if self.at(k) == '$' {
            return Some(2);
        }
        let first = self.at(k);
        if !(first.is_alphabetic() || first == '_') {
            return None;
        }
        while is_ident(self.at(k)) && self.at(k) != '$' {
            k += 1;
        }
        if self.at(k) == '$' {
            Some(k - i + 1)
        } else {
            None
        }
    }

    /// The length of the `/` or `GO` when a line has nothing else.
    fn batch_end(&self, i: usize) -> Option<usize> {
        let len = match self.dialect {
            Dialect::Oracle if self.at(i) == '/' && self.at(i + 1) != '*' => 1,
            Dialect::Sqlserver if self.starts_with_ci(i, "go") => 2,
            _ => return None,
        };
        let alone_before = self.c[..i]
            .iter()
            .rev()
            .take_while(|c| **c != '\n')
            .all(|c| c.is_whitespace());
        let alone_after = self.c[i + len..]
            .iter()
            .take_while(|c| **c != '\n')
            .all(|c| c.is_whitespace());
        (alone_before && alone_after).then_some(len)
    }

    /// Where the procedural code that starts at `i` ends: Oracle's PL/SQL
    /// blocks and SQL Server's batches run whole, semicolons included. They
    /// go to the line with `/` or `GO`, or else to the end of the block.
    fn code_block(&self, i: usize) -> Option<usize> {
        if !matches!(self.dialect, Dialect::Oracle | Dialect::Sqlserver) {
            return None;
        }
        let oracle = self.dialect == Dialect::Oracle;
        let n = self.c.len();
        // The words that tell what the statement is.
        let mut head: Vec<String> = vec![];
        let mut k = i;
        while k < n && head.len() < 7 {
            while k < n && self.c[k].is_whitespace() {
                k += 1;
            }
            let s = k;
            while k < n && is_ident(self.c[k]) {
                k += 1;
            }
            if s == k {
                break;
            }
            head.push(self.c[s..k].iter().collect::<String>().to_ascii_uppercase());
        }
        let words: Vec<&str> = head.iter().map(String::as_str).collect();
        let first = words.first().copied()?;
        let creates = matches!(first, "CREATE" | "ALTER")
            && words[1..]
                .iter()
                .find(|w| {
                    !matches!(
                        **w,
                        "OR" | "REPLACE" | "ALTER" | "EDITIONABLE" | "NONEDITIONABLE"
                    )
                })
                .is_some_and(|w| match *w {
                    "PROCEDURE" | "PROC" | "FUNCTION" | "TRIGGER" => true,
                    "PACKAGE" | "TYPE" | "LIBRARY" => oracle && first == "CREATE",
                    _ => false,
                });
        // `ALTER TRIGGER t DISABLE` and `ALTER PROCEDURE p COMPILE` are plain in Oracle.
        let creates = creates && !(oracle && first == "ALTER");
        let block = match first {
            "BEGIN" => {
                !matches!(words.get(1).copied(), Some("TRAN" | "TRANSACTION" | "WORK"))
                    && words.len() > 1
            }
            "DECLARE" => true,
            "IF" | "WHILE" => !oracle,
            _ => creates,
        };
        if !block {
            return None;
        }
        // Up to the end of the batch, minding quotes and comments.
        let mut depth = 0i32;
        let mut opened = false;
        let mut closed: Option<usize> = None;
        let mut previous = String::new();
        let mut k = i;
        while k < n {
            if self.batch_end(k).is_some() {
                return Some(k);
            }
            let ch = self.c[k];
            if ch == '-' && self.at(k + 1) == '-' {
                while k < n && self.c[k] != '\n' {
                    k += 1;
                }
            } else if ch == '/' && self.at(k + 1) == '*' {
                k += 2;
                while k < n && !(self.c[k] == '*' && self.at(k + 1) == '/') {
                    k += 1;
                }
                k = (k + 2).min(n);
            } else if ch == '\'' || ch == '"' {
                k = self.skip_quoted(k, ch, false);
            } else if ch.is_alphabetic() || ch == '_' {
                let s = k;
                while k < n && is_ident(self.c[k]) {
                    k += 1;
                }
                let w: String = self.c[s..k].iter().collect::<String>().to_ascii_uppercase();
                let after_end = previous == "END";
                match w.as_str() {
                    "BEGIN" => {
                        depth += 1;
                        opened = true;
                    }
                    "CASE" if !after_end => depth += 1,
                    "IF" | "LOOP" if after_end => depth += 1,
                    "END" => depth -= 1,
                    _ => {}
                }
                previous = w;
            } else {
                // Oracle's anonymous blocks and routines end at the `END;`
                // that closes the outer BEGIN.
                if ch == ';' && oracle && opened && depth <= 0 && closed.is_none() {
                    closed = Some(k + 1);
                }
                if !ch.is_whitespace() {
                    previous.clear();
                }
                k += 1;
            }
        }
        // Without a `/` anywhere, a second statement may follow the block;
        // packages have many blocks and go to the end.
        let whole = words.iter().any(|w| *w == "PACKAGE" || *w == "TYPE");
        Some(closed.filter(|_| !whole).unwrap_or(n))
    }

    fn run(&mut self) {
        let n = self.c.len();
        let mut delim: Vec<char> = vec![';'];
        let mut stmt_start = 0usize;
        let mut i = 0usize;
        // Word tracking for BEGIN/END blocks.
        let mut words_in_stmt: Vec<String> = vec![];
        let mut depth: i32 = 0;
        // Open brackets; a `;` inside them belongs to the statement (as in DBeaver).
        let mut parens: i32 = 0;
        let mut line_has_content = false;
        let mut stmt_has_content = false;

        while i < n {
            let ch = self.c[i];

            // MySQL client-side DELIMITER command at the start of a statement.
            if self.dialect == Dialect::Mysql
                && !stmt_has_content
                && self.starts_with_ci(i, "delimiter")
                && self.at(i + 9).is_whitespace()
                && self.at(i + 9) != '\n'
            {
                let mut k = i + 9;
                while k < n && (self.c[k] == ' ' || self.c[k] == '\t') {
                    k += 1;
                }
                let s = k;
                while k < n && !self.c[k].is_whitespace() {
                    k += 1;
                }
                if k > s {
                    delim = self.c[s..k].to_vec();
                }
                while k < n && self.c[k] != '\n' {
                    k += 1;
                }
                i = k;
                stmt_start = k;
                continue;
            }

            // Comments.
            if ch == '-' && self.at(i + 1) == '-' {
                let mysql_ok = self.dialect != Dialect::Mysql
                    || self.at(i + 2).is_whitespace()
                    || self.at(i + 2) == '\0';
                if mysql_ok {
                    line_has_content = true;
                    while i < n && self.c[i] != '\n' {
                        i += 1;
                    }
                    continue;
                }
            }
            if ch == '#' && hash_comment(self.dialect, self.at(i + 1)) {
                line_has_content = true;
                while i < n && self.c[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            if ch == '/' && self.at(i + 1) == '*' {
                let nested = matches!(self.dialect, Dialect::Postgres | Dialect::Sqlserver);
                let mut lvl = 1;
                i += 2;
                while i < n && lvl > 0 {
                    if self.c[i] == '*' && self.at(i + 1) == '/' {
                        lvl -= 1;
                        i += 2;
                    } else if nested && self.c[i] == '/' && self.at(i + 1) == '*' {
                        lvl += 1;
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
                line_has_content = true;
                continue;
            }

            // A line with only `/` (Oracle) or `GO` (SQL Server) ends what came
            // before it, and such a block keeps its semicolons.
            if let Some(len) = self.batch_end(i) {
                self.push(stmt_start, i);
                i += len;
                stmt_start = i;
                words_in_stmt.clear();
                depth = 0;
                parens = 0;
                stmt_has_content = false;
                line_has_content = false;
                continue;
            }
            if !stmt_has_content && !ch.is_whitespace() {
                if let Some(end) = self.code_block(i) {
                    self.push(stmt_start, end);
                    i = end;
                    stmt_start = end;
                    words_in_stmt.clear();
                    depth = 0;
                    parens = 0;
                    line_has_content = true;
                    continue;
                }
            }

            // Delimiter (outside blocks).
            if depth <= 0 && (parens <= 0 || delim != [';']) && self.c[i..].starts_with(&delim) {
                self.push(stmt_start, i);
                i += delim.len();
                stmt_start = i;
                words_in_stmt.clear();
                depth = 0;
                parens = 0;
                stmt_has_content = false;
                line_has_content = false;
                continue;
            }

            // Blank line as delimiter.
            if ch == '\n' {
                if self.opts.blank_line_delimiter
                    && depth <= 0
                    && stmt_has_content
                    && !line_has_content
                {
                    self.push(stmt_start, i);
                    stmt_start = i + 1;
                    words_in_stmt.clear();
                    depth = 0;
                    parens = 0;
                    stmt_has_content = false;
                }
                line_has_content = false;
                i += 1;
                continue;
            }
            if ch.is_whitespace() {
                i += 1;
                continue;
            }
            line_has_content = true;
            stmt_has_content = true;

            // Strings and quoted identifiers.
            match ch {
                '\'' => {
                    let e_string = self.dialect == Dialect::Postgres
                        && i > 0
                        && (self.c[i - 1] == 'e' || self.c[i - 1] == 'E')
                        && (i < 2 || !is_ident(self.c[i - 2]));
                    let bs = self.dialect.backslash() || e_string;
                    i = self.skip_quoted(i, '\'', bs);
                    continue;
                }
                '"' => {
                    i = self.skip_quoted(i, '"', self.dialect.backslash());
                    continue;
                }
                '`' if self.dialect != Dialect::Postgres => {
                    i = self.skip_quoted(i, '`', self.dialect == Dialect::Clickhouse);
                    continue;
                }
                '[' if matches!(self.dialect, Dialect::Sqlite | Dialect::Sqlserver) => {
                    let mut k = i + 1;
                    while k < n && self.c[k] != ']' {
                        k += 1;
                    }
                    i = k + 1;
                    continue;
                }
                '$' if self.dialect == Dialect::Postgres => {
                    if let Some(len) = self.dollar_tag(i) {
                        let tag: Vec<char> = self.c[i..i + len].to_vec();
                        let mut k = i + len;
                        loop {
                            if k >= n {
                                i = n;
                                break;
                            }
                            if self.c[k..].starts_with(&tag) {
                                i = k + len;
                                break;
                            }
                            k += 1;
                        }
                        continue;
                    }
                }
                _ => {}
            }

            match ch {
                '(' | '[' | '{' => parens += 1,
                ')' | ']' | '}' => parens = (parens - 1).max(0),
                _ => {}
            }

            // Words: track BEGIN/END blocks inside CREATE TRIGGER/PROCEDURE/FUNCTION.
            if ch.is_alphabetic() || ch == '_' {
                let s = i;
                while i < n && is_ident(self.c[i]) {
                    i += 1;
                }
                let w: String = self.c[s..i].iter().collect::<String>().to_ascii_uppercase();
                let block_stmt = self.dialect != Dialect::Clickhouse
                    && words_in_stmt
                        .first()
                        .map(|f| f == "CREATE")
                        .unwrap_or(false)
                    && words_in_stmt.iter().any(|x| {
                        matches!(x.as_str(), "TRIGGER" | "PROCEDURE" | "FUNCTION" | "EVENT")
                    });
                // As in DBeaver: a block word right after END (END CASE) closes
                // the block, it doesn't open another.
                let after_end = words_in_stmt.last().map(|p| p == "END").unwrap_or(false);
                if block_stmt && !after_end {
                    match w.as_str() {
                        "BEGIN" => depth += 1,
                        "CASE" if depth > 0 => depth += 1,
                        "END" if depth > 0 => {
                            // END IF / END LOOP / END WHILE / END REPEAT close
                            // constructs we never counted.
                            let mut k = i;
                            while k < n && self.c[k].is_whitespace() {
                                k += 1;
                            }
                            let mut e = k;
                            while e < n && is_ident(self.c[e]) {
                                e += 1;
                            }
                            let next: String =
                                self.c[k..e].iter().collect::<String>().to_ascii_uppercase();
                            if !matches!(next.as_str(), "IF" | "LOOP" | "WHILE" | "REPEAT") {
                                depth -= 1;
                            }
                        }
                        _ => {}
                    }
                }
                if words_in_stmt.len() < 64 {
                    words_in_stmt.push(w);
                }
                continue;
            }
            i += 1;
        }
        self.push(stmt_start, n);
    }
}

/// Removes comments (keeps strings intact). Used to detect empty statements
/// and the leading keyword of a statement.
pub fn strip_comments(sql: &str, dialect: Dialect) -> String {
    let c: Vec<char> = sql.chars().collect();
    let n = c.len();
    let mut out = String::with_capacity(sql.len());
    let mut i = 0;
    while i < n {
        let ch = c[i];
        if ch == '-' && i + 1 < n && c[i + 1] == '-' {
            while i < n && c[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '#' && hash_comment(dialect, if i + 1 < n { c[i + 1] } else { '\0' }) {
            while i < n && c[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if ch == '/' && i + 1 < n && c[i + 1] == '*' {
            let mut lvl = 1;
            i += 2;
            while i < n && lvl > 0 {
                if c[i] == '*' && i + 1 < n && c[i + 1] == '/' {
                    lvl -= 1;
                    i += 2;
                } else if dialect == Dialect::Postgres
                    && c[i] == '/'
                    && i + 1 < n
                    && c[i + 1] == '*'
                {
                    lvl += 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            out.push(' ');
            continue;
        }
        if ch == '\'' || ch == '"' || ch == '`' {
            let q = ch;
            out.push(ch);
            i += 1;
            while i < n {
                out.push(c[i]);
                if c[i] == q {
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// First keyword of a statement, upper-cased (comments skipped).
pub fn leading_keyword(sql: &str, dialect: Dialect) -> String {
    strip_comments(sql, dialect)
        .trim_start()
        .trim_start_matches('(')
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()
        .unwrap_or("")
        .to_ascii_uppercase()
}

/// Statement that contains the cursor (UTF-16 offset). When the cursor sits
/// between statements, the closest one before it wins, like DBeaver does.
pub fn statement_at(stmts: &[Statement], cursor: usize) -> Option<&Statement> {
    if stmts.is_empty() {
        return None;
    }
    if let Some(s) = stmts.iter().find(|s| cursor >= s.start && cursor <= s.end) {
        return Some(s);
    }
    stmts
        .iter()
        .rev()
        .find(|s| s.start <= cursor)
        .or_else(|| stmts.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(sql: &str, d: Dialect) -> Vec<String> {
        split(sql, d).into_iter().map(|s| s.text).collect()
    }

    // Cases taken from DBeaver CE's SQLScriptParser.
    #[test]
    fn dbeaver_block_cases() {
        // BEGIN followed by a delimiter starts a transaction, not a block (#7821).
        assert_eq!(
            texts("begin; update t set a = 1; commit;", Dialect::Postgres),
            vec!["begin", "update t set a = 1", "commit"]
        );
        assert_eq!(
            texts("BEGIN;\nselect 1;", Dialect::Mysql),
            vec!["BEGIN", "select 1"]
        );
        assert_eq!(
            texts("begin transaction; select 1;", Dialect::Sqlite),
            vec!["begin transaction", "select 1"]
        );
        // CASE ... END is an expression inside a statement (#40779).
        assert_eq!(
            texts(
                "select case when a then 1 else 2 end from t; select 3;",
                Dialect::Postgres
            ),
            vec!["select case when a then 1 else 2 end from t", "select 3"]
        );
        // END IF / END LOOP / END CASE close a block without opening another.
        let my = "CREATE PROCEDURE p()\nBEGIN\n  IF 1 THEN SELECT 1; END IF;\n  l: LOOP LEAVE l; END LOOP;\n  CASE WHEN 1 THEN SELECT 2; END CASE;\nEND;\nSELECT 4;";
        let got = texts(my, Dialect::Mysql);
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got[0].ends_with("END"));
        // Delimiters inside brackets belong to the statement.
        assert_eq!(
            texts("select f(';'), (select 1; ) ; select 2", Dialect::Postgres).len(),
            2
        );
    }

    #[test]
    fn comment_lines_inside_a_statement() {
        let sql = "select 1\n-- não; termina aqui\nfrom t;\n/* nem; aqui */ select 2";
        assert_eq!(
            texts(sql, Dialect::Postgres),
            vec![
                "select 1\n-- não; termina aqui\nfrom t",
                "/* nem; aqui */ select 2"
            ]
        );
    }

    #[test]
    fn simple() {
        assert_eq!(
            texts("select 1; select 2;", Dialect::Postgres),
            vec!["select 1", "select 2"]
        );
        assert_eq!(texts("select 1", Dialect::Postgres), vec!["select 1"]);
        assert_eq!(texts(" ; ;\n", Dialect::Postgres), Vec::<String>::new());
    }

    #[test]
    fn strings_and_comments() {
        let sql = "select 'a;b', \"x;y\" -- c;d\n from t; /* x; /* nested; */ y; */ select 2";
        assert_eq!(
            texts(sql, Dialect::Postgres),
            vec![
                "select 'a;b', \"x;y\" -- c;d\n from t",
                "/* x; /* nested; */ y; */ select 2"
            ]
        );
        assert_eq!(
            texts("select 'it''s;'; select 3", Dialect::Sqlite),
            vec!["select 'it''s;'", "select 3"]
        );
        assert_eq!(
            texts("-- only a comment;\n", Dialect::Sqlite),
            Vec::<String>::new()
        );
    }

    #[test]
    fn pg_dollar_quotes() {
        let sql = "create function f() returns int as $$ begin return 1; end; $$ language plpgsql;\nselect f();";
        let t = texts(sql, Dialect::Postgres);
        assert_eq!(t.len(), 2);
        assert!(t[0].ends_with("language plpgsql"));
        let sql = "do $body$ begin raise notice '$$;'; end $body$; select $1::int";
        assert_eq!(texts(sql, Dialect::Postgres).len(), 2);
        assert_eq!(
            texts("select E'a\\';b'; select 2", Dialect::Postgres).len(),
            2
        );
    }

    #[test]
    fn pg_begin_atomic() {
        let sql = "create function f() returns int language sql begin atomic select 1; select 2; end; select 3";
        let t = texts(sql, Dialect::Postgres);
        assert_eq!(t.len(), 2, "{t:?}");
        assert_eq!(t[1], "select 3");
        // A plain transaction BEGIN is a statement of its own.
        assert_eq!(
            texts("begin; select 1; commit;", Dialect::Postgres).len(),
            3
        );
    }

    #[test]
    fn mysql_delimiter_and_comments() {
        let sql = "DELIMITER //\nCREATE PROCEDURE p() BEGIN SELECT 1; SELECT 2; END //\nDELIMITER ;\nSELECT 'a\\';b'; # hi;\nSELECT 2";
        let t = texts(sql, Dialect::Mysql);
        assert_eq!(t.len(), 3, "{t:?}");
        assert!(t[0].starts_with("CREATE PROCEDURE") && t[0].ends_with("END"));
        assert_eq!(t[1], "SELECT 'a\\';b'");
        assert_eq!(t[2], "# hi;\nSELECT 2");
    }

    #[test]
    fn mysql_procedure_without_delimiter() {
        let sql = "CREATE PROCEDURE p() BEGIN IF 1 THEN SELECT 1; END IF; WHILE 0 DO SELECT 2; END WHILE; END; SELECT 3";
        let t = texts(sql, Dialect::Mysql);
        assert_eq!(t.len(), 2, "{t:?}");
        assert_eq!(t[1], "SELECT 3");
    }

    #[test]
    fn sqlite_trigger() {
        let sql = "CREATE TRIGGER t AFTER INSERT ON a BEGIN UPDATE b SET x = CASE WHEN 1 THEN 2 END; DELETE FROM c; END; SELECT [a;b] FROM t";
        let t = texts(sql, Dialect::Sqlite);
        assert_eq!(t.len(), 2, "{t:?}");
        assert_eq!(t[1], "SELECT [a;b] FROM t");
    }

    #[test]
    fn blank_lines() {
        let sql = "select 1\nfrom a\n\nselect 2\n  \nselect 3";
        assert_eq!(
            texts(sql, Dialect::Postgres),
            vec!["select 1\nfrom a", "select 2", "select 3"]
        );
        let sql = "select '\n\n'; select $$\n\n$$";
        assert_eq!(texts(sql, Dialect::Postgres).len(), 2);
    }

    #[test]
    fn utf16_offsets_and_cursor() {
        let sql = "select 'ação 😀';\nselect 2;";
        let s = split(sql, Dialect::Postgres);
        let utf16: Vec<u16> = sql.encode_utf16().collect();
        let second = String::from_utf16(&utf16[s[1].start..s[1].end]).unwrap();
        assert_eq!(second, "select 2");
        assert_eq!(statement_at(&s, 3).unwrap().text, "select 'ação 😀'");
        assert_eq!(statement_at(&s, utf16.len()).unwrap().text, "select 2");
    }

    #[test]
    fn keyword() {
        assert_eq!(
            leading_keyword("-- x\n /* y */ (select 1)", Dialect::Postgres),
            "SELECT"
        );
        assert_eq!(
            leading_keyword("with a as (select 1) select * from a", Dialect::Postgres),
            "WITH"
        );
    }

    #[test]
    fn clickhouse_lexing() {
        let sql = "SELECT 'a\\';b' AS x; # comment; here\nSELECT `c\\`;d`; #!shebang;\nSELECT a#b FROM t;\nCREATE FUNCTION dobro AS (x) -> x * 2; SELECT {p:UInt8}";
        assert_eq!(
            texts(sql, Dialect::Clickhouse),
            vec![
                "SELECT 'a\\';b' AS x",
                "# comment; here\nSELECT `c\\`;d`",
                "#!shebang;\nSELECT a#b FROM t",
                "CREATE FUNCTION dobro AS (x) -> x * 2",
                "SELECT {p:UInt8}"
            ]
        );
    }
}
