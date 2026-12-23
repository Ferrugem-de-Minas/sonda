//! The users of a server and what they may do.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

use crate::application::accounts;
use crate::application::backup::{split_top, yes};
use crate::application::ports::Database;
use crate::application::rows::{rows, text};
use crate::application::server_stats::num;
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::quote_ident;
use crate::domain::sql::split::Dialect;

// ================================================================= users

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct DbUser {
    pub name: String,
    /// MySQL's host part (`%`, `localhost`).
    pub host: Option<String>,
    /// The account can sign in; otherwise it is a role that groups privileges.
    pub can_login: bool,
    pub superuser: bool,
    /// Short facts: "cria bancos", "expira em ...", "bloqueado".
    pub flags: Vec<String>,
    pub member_of: Vec<String>,
    pub comment: Option<String>,
    /// The account this connection uses.
    pub current: bool,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct UserList {
    pub users: Vec<DbUser>,
    /// The connection may only see itself.
    pub limited: bool,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Privilege {
    /// server | database | schema | table | role
    pub scope: String,
    /// `loja`, `loja.pedidos`; empty for the whole server.
    pub object: String,
    pub privileges: Vec<String>,
    pub grantable: bool,
}

/// Accounts are managed in SQL in the databases reached through JDBC.
pub fn unsupported() -> anyhow::Error {
    anyhow!(
        "{}",
        crate::trf!(
            "O Sonda não administra os usuários deste banco; use os comandos dele no editor SQL.",
            "Sonda doesn't manage this database's users; use its own statements in the SQL editor."
        )
    )
}

pub async fn users(pool: &dyn Database) -> Result<UserList> {
    let d = pool.dialect();
    let mut conn = pool.acquire().await?;
    let mut out = UserList::default();
    match d {
        Dialect::Postgres => {
            let me = rows(&mut conn, "SELECT current_user::text").await;
            let me = me.first().map(|r| text(r.first())).unwrap_or_default();
            for r in rows(
                &mut conn,
                "SELECT r.rolname::text, r.rolcanlogin, r.rolsuper, r.rolcreatedb, r.rolcreaterole, r.rolreplication,
                        r.rolvaliduntil::text, r.rolconnlimit,
                        ARRAY(SELECT b.rolname::text FROM pg_auth_members m JOIN pg_roles b ON b.oid = m.roleid
                              WHERE m.member = r.oid ORDER BY 1),
                        shobj_description(r.oid, 'pg_authid')
                 FROM pg_roles r WHERE r.rolname !~ '^pg_' ORDER BY r.rolcanlogin DESC, r.rolname",
            )
            .await
            {
                let yes = |i: usize| matches!(r.get(i), Some(Value::Bool(true)));
                let mut flags = vec![];
                if yes(3) {
                    flags.push(crate::i18n::tr("cria bancos", "creates databases").to_string());
                }
                if yes(4) {
                    flags.push(crate::i18n::tr("cria usuários", "creates users").to_string());
                }
                if yes(5) {
                    flags.push(crate::i18n::tr("replicação", "replication").to_string());
                }
                let until = text(r.get(6));
                if !until.is_empty() && until != "infinity" {
                    flags.push(crate::trf!("senha vale até {}", "password valid until {}", until.chars().take(10).collect::<String>()));
                }
                if let Some(n) = num(r.get(7)).filter(|n| *n >= 0.0) {
                    flags.push(crate::trf!("até {n} conexões", "up to {n} connections"));
                }
                let name = text(r.first());
                out.users.push(DbUser {
                    current: name == me,
                    name,
                    host: None,
                    can_login: yes(1),
                    superuser: yes(2),
                    flags,
                    member_of: match r.get(8) {
                        Some(Value::Array(a)) => a.iter().map(|v| text(Some(v))).collect(),
                        Some(Value::String(s)) => s
                            .trim_matches(|c| c == '{' || c == '}')
                            .split(',')
                            .filter(|x| !x.is_empty())
                            .map(|x| x.trim_matches('"').to_string())
                            .collect(),
                        _ => vec![],
                    },
                    comment: Some(text(r.get(9))).filter(|s| !s.is_empty()),
                });
            }
        }
        Dialect::Mysql => {
            let me = rows(&mut conn, "SELECT CURRENT_USER()").await;
            let me = me.first().map(|r| text(r.first())).unwrap_or_default();
            let all = conn
                .fetch(
                    "SELECT User, Host, account_locked, password_expired, Super_priv, Create_user_priv,
                            (SELECT GROUP_CONCAT(CONCAT(r.FROM_USER, '@', r.FROM_HOST) ORDER BY r.FROM_USER SEPARATOR ',')
                             FROM mysql.role_edges r WHERE r.TO_USER = u.User AND r.TO_HOST = u.Host),
                            authentication_string = '' AND account_locked = 'Y'
                     FROM mysql.user u
                     WHERE User NOT IN ('mysql.sys', 'mysql.session', 'mysql.infoschema')
                     ORDER BY User, Host",
                    10_000,
                )
                .await;
            match all {
                Ok(list) => {
                    for r in list {
                        let name = text(r.first());
                        let host = text(r.get(1));
                        let mut flags = vec![];
                        let role = text(r.get(7)) == "1";
                        if text(r.get(2)) == "Y" && !role {
                            flags.push(crate::i18n::tr("bloqueado", "locked").into());
                        }
                        if text(r.get(3)) == "Y" {
                            flags
                                .push(crate::i18n::tr("senha expirada", "password expired").into());
                        }
                        if text(r.get(5)) == "Y" {
                            flags.push(crate::i18n::tr("cria usuários", "creates users").into());
                        }
                        out.users.push(DbUser {
                            current: format!("{name}@{host}") == me,
                            name,
                            host: Some(host),
                            can_login: !role,
                            superuser: text(r.get(4)) == "Y",
                            flags,
                            member_of: text(r.get(6))
                                .split(',')
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect(),
                            comment: None,
                        });
                    }
                }
                Err(_) => {
                    // Without access to mysql.user an account sees only itself.
                    let (name, host) = me.split_once('@').unwrap_or((&me, "%"));
                    out.limited = true;
                    out.note = Some(
                        crate::i18n::tr("Esta conta não pode ler a lista de usuários (tabela mysql.user). Aparece só ela mesma.", "This account can't read the user list (mysql.user table). Only the account itself is shown.").into(),
                    );
                    out.users.push(DbUser {
                        name: name.into(),
                        host: Some(host.into()),
                        can_login: true,
                        current: true,
                        ..Default::default()
                    });
                }
            }
        }
        Dialect::Clickhouse => {
            let me = rows(&mut conn, "SELECT currentUser()").await;
            let me = me.first().map(|r| text(r.first())).unwrap_or_default();
            let list = conn
                .fetch(
                    "SELECT name, 1, replaceRegexpAll(toString(auth_type), '[^a-z0-9_,]', ''), arrayStringConcat(host_ip, ', '), arrayStringConcat(host_names, ', '),
                            arrayStringConcat(default_roles_list, ',')
                     FROM system.users
                     UNION ALL SELECT name, 0, '', '', '', '' FROM system.roles
                     ORDER BY 2 DESC, 1",
                    10_000,
                )
                .await;
            match list {
                Ok(list) => {
                    for r in list {
                        let name = text(r.first());
                        let login = text(r.get(1)) == "1";
                        let mut flags = vec![];
                        let ips = text(r.get(3));
                        let hosts = text(r.get(4));
                        if login && ips != "::/0" && !(ips.is_empty() && hosts.is_empty()) {
                            flags.push(crate::trf!(
                                "entra só de {}",
                                "logs in only from {}",
                                [ips, hosts]
                                    .iter()
                                    .filter(|s| !s.is_empty())
                                    .cloned()
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ));
                        }
                        let auth = text(r.get(2));
                        if !auth.is_empty()
                            && auth != "sha256_password"
                            && auth != "double_sha1_password"
                        {
                            flags.push(crate::trf!("senha: {auth}", "password: {auth}"));
                        }
                        out.users.push(DbUser {
                            current: name == me,
                            name,
                            host: None,
                            can_login: login,
                            superuser: false,
                            flags,
                            member_of: text(r.get(5))
                                .split(',')
                                .filter(|s| !s.is_empty())
                                .map(str::to_string)
                                .collect(),
                            comment: None,
                        });
                    }
                }
                Err(e) => {
                    out.limited = true;
                    out.note = Some(
                        if e.message.contains("ACCESS_DENIED")
                            || e.message.contains("Not enough privileges")
                        {
                            crate::i18n::tr("Esta conta não pode listar usuários (precisa do privilégio SHOW USERS).", "This account can't list users (it needs the SHOW USERS privilege).").into()
                        } else {
                            crate::trf!(
                                "Não deu para ler a lista de usuários: {}",
                                "Couldn't read the user list: {}",
                                e.message
                            )
                        },
                    );
                    out.users.push(DbUser {
                        name: me,
                        can_login: true,
                        current: true,
                        ..Default::default()
                    });
                }
            }
        }
        Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive => {
            return accounts::users(pool).await
        }
        Dialect::Sqlite => {
            out.note = Some(
                crate::i18n::tr(
                    "O SQLite não tem usuários: quem pode abrir o arquivo pode tudo.",
                    "SQLite has no users: whoever can open the file can do everything.",
                )
                .into(),
            );
        }
    }
    Ok(out)
}

/// What an account may do, grouped by object.
pub async fn privileges(
    pool: &dyn Database,
    name: &str,
    host: Option<&str>,
) -> Result<Vec<Privilege>> {
    let d = pool.dialect();
    let mut conn = pool.acquire().await?;
    let mut out: Vec<Privilege> = vec![];
    let mut add = |scope: &str, object: String, privilege: String, grantable: bool| {
        if let Some(p) = out
            .iter_mut()
            .find(|p| p.scope == scope && p.object == object && p.grantable == grantable)
        {
            if !p.privileges.contains(&privilege) {
                p.privileges.push(privilege);
            }
        } else {
            out.push(Privilege {
                scope: scope.into(),
                object,
                privileges: vec![privilege],
                grantable,
            });
        }
    };
    match d {
        Dialect::Postgres => {
            let role = string_literal(name, d);
            let sql = format!(
                "WITH me AS (SELECT oid FROM pg_roles WHERE rolname = {role})
                 SELECT 'database', datname::text, a.privilege_type, a.is_grantable
                 FROM pg_database, aclexplode(datacl) a, me WHERE a.grantee = me.oid
                 UNION ALL
                 SELECT 'schema', nspname::text, a.privilege_type, a.is_grantable
                 FROM pg_namespace, aclexplode(nspacl) a, me WHERE a.grantee = me.oid
                 UNION ALL
                 SELECT 'table', n.nspname || '.' || c.relname, a.privilege_type, a.is_grantable
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace, aclexplode(c.relacl) a, me
                 WHERE a.grantee = me.oid AND c.relkind IN ('r', 'p', 'v', 'm', 'f', 'S')
                   AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                 UNION ALL
                 SELECT 'owner', n.nspname || '.' || c.relname, 'dono', true
                 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace, me
                 WHERE c.relowner = me.oid AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
                   AND n.nspname NOT IN ('pg_catalog', 'information_schema')
                 ORDER BY 1, 2, 3"
            );
            let list = conn
                .fetch(&sql, 50_000)
                .await
                .map_err(|e| anyhow!("{}", e.message))?;
            let mut owned = vec![];
            for r in list {
                let scope = text(r.first());
                if scope == "owner" {
                    owned.push(text(r.get(1)));
                    continue;
                }
                add(
                    &scope,
                    text(r.get(1)),
                    text(r.get(2)),
                    matches!(r.get(3), Some(Value::Bool(true))),
                );
            }
            if !owned.is_empty() {
                out.push(Privilege {
                    scope: "owner".into(),
                    object: owned.join(", "),
                    privileges: vec![crate::i18n::tr("dono", "owner").into()],
                    grantable: true,
                });
            }
        }
        Dialect::Mysql => {
            let who = format!(
                "{}@{}",
                string_literal(name, d),
                string_literal(host.unwrap_or("%"), d)
            );
            let lines = conn
                .fetch(&format!("SHOW GRANTS FOR {who}"), 10_000)
                .await
                .map_err(|e| anyhow!("{}", e.message))?;
            for r in lines {
                for p in parse_mysql_grant(&text(r.first())) {
                    out.push(p);
                }
            }
        }
        Dialect::Clickhouse => {
            let sql = format!(
                "SELECT access_type, database, table, column, grant_option, is_partial_revoke
                 FROM system.grants WHERE user_name = {n} OR role_name = {n}
                 ORDER BY database NULLS FIRST, table NULLS FIRST, access_type",
                n = string_literal(name, d)
            );
            let list = conn
                .fetch(&sql, 50_000)
                .await
                .map_err(|e| anyhow!("{}", e.message))?;
            for r in list {
                let db = text(r.get(1));
                let tb = text(r.get(2));
                let col = text(r.get(3));
                let (scope, object) = match (db.is_empty(), tb.is_empty()) {
                    (true, _) => ("server", String::new()),
                    (false, true) => ("database", db),
                    (false, false) => ("table", format!("{db}.{tb}")),
                };
                let mut privilege = text(r.first());
                if !col.is_empty() {
                    privilege = format!("{privilege}({col})");
                }
                if text(r.get(5)) == "1" {
                    privilege = format!("sem {privilege}");
                }
                add(scope, object, privilege, text(r.get(4)) == "1");
            }
            let roles = conn
                .fetch(
                    &format!(
                        "SELECT granted_role_name, with_admin_option FROM system.role_grants WHERE user_name = {n} OR role_name = {n}",
                        n = string_literal(name, d)
                    ),
                    10_000,
                )
                .await
                .unwrap_or_default();
            for r in roles {
                add(
                    "role",
                    text(r.first()),
                    crate::i18n::tr("papel", "role").into(),
                    text(r.get(1)) == "1",
                );
            }
        }
        Dialect::Sqlite => {}
        Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive => {
            return accounts::privileges(pool, name).await
        }
    }
    Ok(out)
}

/// `GRANT SELECT, INSERT ON `loja`.* TO `u`@`%` WITH GRANT OPTION`
fn parse_mysql_grant(line: &str) -> Vec<Privilege> {
    let Some(rest) = line.strip_prefix("GRANT ") else {
        return vec![];
    };
    let grantable = rest.contains(" WITH GRANT OPTION") || rest.contains(" WITH ADMIN OPTION");
    let Some(on) = rest.find(" ON ") else {
        // A role: GRANT `leitor`@`%` TO `u`@`%`
        let roles = rest.split(" TO ").next().unwrap_or("");
        return roles
            .split(',')
            .map(|r| Privilege {
                scope: "role".into(),
                object: r.trim().replace('`', ""),
                privileges: vec![crate::i18n::tr("papel", "role").into()],
                grantable,
            })
            .collect();
    };
    let privs = split_top(&rest[..on]);
    let after = &rest[on + 4..];
    let target = after.split(" TO ").next().unwrap_or("").trim();
    let target = target
        .strip_prefix("PROCEDURE ")
        .or_else(|| target.strip_prefix("FUNCTION "))
        .unwrap_or(target);
    let clean = target.replace('`', "");
    let (scope, object) = if clean == "*.*" {
        ("server", String::new())
    } else if let Some(db) = clean.strip_suffix(".*") {
        ("database", db.to_string())
    } else {
        ("table", clean)
    };
    vec![Privilege {
        scope: scope.into(),
        object,
        privileges: privs
            .into_iter()
            .filter(|p| p != "USAGE" || scope != "server")
            .collect(),
        grantable,
    }]
    .into_iter()
    .filter(|p| !p.privileges.is_empty())
    .collect()
}

// ----------------------------------------------------------- user changes

#[derive(Debug, Clone, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", tag = "action")]
pub enum UserChange {
    /// A new account; `login` false makes a role (PostgreSQL, ClickHouse).
    Create {
        name: String,
        #[serde(default)]
        host: Option<String>,
        #[serde(default)]
        password: Option<String>,
        #[serde(default = "yes")]
        login: bool,
        /// PostgreSQL: CREATEDB, CREATEROLE.
        #[serde(default)]
        options: Vec<String>,
    },
    Password {
        name: String,
        #[serde(default)]
        host: Option<String>,
        password: String,
    },
    Drop {
        name: String,
        #[serde(default)]
        host: Option<String>,
        /// It is a role; some databases drop them with other words.
        #[serde(default)]
        #[ts(optional)]
        role: Option<bool>,
    },
    Grant {
        name: String,
        #[serde(default)]
        host: Option<String>,
        privileges: Vec<String>,
        /// server | database | schema | schema_tables | table
        scope: String,
        #[serde(default)]
        object: String,
        #[serde(default)]
        grantable: bool,
        /// Take them away instead.
        #[serde(default)]
        revoke: bool,
    },
    Role {
        name: String,
        #[serde(default)]
        host: Option<String>,
        role: String,
        #[serde(default)]
        revoke: bool,
    },
}

/// What is shown in the place of a password.
pub const HIDDEN: &str = "'••••••'";

/// The statements for a change, and the same ones with the password hidden.
pub fn user_plan(c: &UserChange, d: Dialect) -> Result<(Vec<String>, Vec<String>)> {
    let ident = |s: &str| quote_ident(s, d);
    let who = |name: &str, host: &Option<String>| match d {
        Dialect::Mysql => format!(
            "{}@{}",
            string_literal(name, d),
            string_literal(host.as_deref().filter(|h| !h.is_empty()).unwrap_or("%"), d)
        ),
        _ => ident(name),
    };
    let pw = |p: &str| string_literal(p, d);
    let need_name = |n: &str| {
        if n.trim().is_empty() {
            Err(anyhow!(
                "{}",
                crate::trf!("Escreva o nome do usuário.", "Enter the user name.")
            ))
        } else {
            Ok(())
        }
    };
    let mut real = vec![];
    let mut shown = vec![];
    match c {
        UserChange::Create {
            name,
            host,
            password,
            login,
            options,
        } => {
            need_name(name)?;
            let w = who(name, host);
            let p = password.as_deref().filter(|p| !p.is_empty());
            match d {
                Dialect::Postgres => {
                    let mut opts = vec![if *login { "LOGIN" } else { "NOLOGIN" }.to_string()];
                    for o in options {
                        match o.as_str() {
                            "CREATEDB" | "CREATEROLE" | "REPLICATION" | "SUPERUSER" | "INHERIT"
                            | "NOINHERIT" | "BYPASSRLS" => opts.push(o.clone()),
                            other => {
                                return Err(anyhow!(
                                    "{}",
                                    crate::trf!(
                                        "Opção desconhecida: {other}",
                                        "Unknown option: {other}"
                                    )
                                ))
                            }
                        }
                    }
                    let base = format!("CREATE ROLE {w} WITH {}", opts.join(" "));
                    match p {
                        Some(p) => {
                            real.push(format!("{base} PASSWORD {}", pw(p)));
                            shown.push(format!("{base} PASSWORD {HIDDEN}"));
                        }
                        None => {
                            real.push(base.clone());
                            shown.push(base);
                        }
                    }
                }
                Dialect::Mysql => {
                    let kw = if *login { "CREATE USER" } else { "CREATE ROLE" };
                    match (p, login) {
                        (Some(p), true) => {
                            real.push(format!("{kw} {w} IDENTIFIED BY {}", pw(p)));
                            shown.push(format!("{kw} {w} IDENTIFIED BY {HIDDEN}"));
                        }
                        _ => {
                            real.push(format!("{kw} {w}"));
                            shown.push(format!("{kw} {w}"));
                        }
                    }
                }
                Dialect::Clickhouse => {
                    if !*login {
                        real.push(format!("CREATE ROLE {w}"));
                        shown.push(format!("CREATE ROLE {w}"));
                    } else {
                        match p {
                            Some(p) => {
                                real.push(format!(
                                    "CREATE USER {w} IDENTIFIED WITH sha256_password BY {}",
                                    pw(p)
                                ));
                                shown.push(format!(
                                    "CREATE USER {w} IDENTIFIED WITH sha256_password BY {HIDDEN}"
                                ));
                            }
                            None => {
                                real.push(format!("CREATE USER {w} IDENTIFIED WITH no_password"));
                                shown.push(format!("CREATE USER {w} IDENTIFIED WITH no_password"));
                            }
                        }
                    }
                }
                Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive => {
                    return Err(unsupported())
                }
                Dialect::Sqlite => {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("O SQLite não tem usuários.", "SQLite has no users.")
                    ))
                }
            }
        }
        UserChange::Password {
            name,
            host,
            password,
        } => {
            need_name(name)?;
            if password.is_empty() {
                return Err(anyhow!(
                    "{}",
                    crate::trf!("Escreva a nova senha.", "Enter the new password.")
                ));
            }
            let w = who(name, host);
            let (r, s) = match d {
                Dialect::Postgres => (
                    format!("ALTER ROLE {w} WITH PASSWORD {}", pw(password)),
                    format!("ALTER ROLE {w} WITH PASSWORD {HIDDEN}"),
                ),
                Dialect::Mysql => (
                    format!("ALTER USER {w} IDENTIFIED BY {}", pw(password)),
                    format!("ALTER USER {w} IDENTIFIED BY {HIDDEN}"),
                ),
                Dialect::Clickhouse => (
                    format!(
                        "ALTER USER {w} IDENTIFIED WITH sha256_password BY {}",
                        pw(password)
                    ),
                    format!("ALTER USER {w} IDENTIFIED WITH sha256_password BY {HIDDEN}"),
                ),
                Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive => {
                    return Err(unsupported())
                }
                Dialect::Sqlite => {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("O SQLite não tem usuários.", "SQLite has no users.")
                    ))
                }
            };
            real.push(r);
            shown.push(s);
        }
        UserChange::Drop { name, host, .. } => {
            need_name(name)?;
            let w = who(name, host);
            let s = match d {
                Dialect::Postgres => format!("DROP ROLE {w}"),
                Dialect::Mysql | Dialect::Clickhouse => format!("DROP USER {w}"),
                Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive => {
                    return Err(unsupported())
                }
                Dialect::Sqlite => {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("O SQLite não tem usuários.", "SQLite has no users.")
                    ))
                }
            };
            real.push(s.clone());
            shown.push(s);
        }
        UserChange::Grant {
            name,
            host,
            privileges,
            scope,
            object,
            grantable,
            revoke,
        } => {
            need_name(name)?;
            if privileges.is_empty() {
                return Err(anyhow!(
                    "{}",
                    crate::trf!(
                        "Marque pelo menos um privilégio.",
                        "Select at least one privilege."
                    )
                ));
            }
            for p in privileges {
                // Keywords only: they go into the statement as they are.
                if !p
                    .chars()
                    .all(|c| c.is_ascii_alphabetic() || c == ' ' || c == '_')
                {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("Privilégio inválido: {p}", "Invalid privilege: {p}")
                    ));
                }
            }
            let w = who(name, host);
            let privs = privileges.join(", ");
            let qualified = |o: &str| {
                o.split_once('.')
                    .map(|(a, b)| format!("{}.{}", ident(a), ident(b)))
                    .unwrap_or_else(|| ident(o))
            };
            let target = match (d, scope.as_str()) {
                (Dialect::Postgres, "database") => format!("DATABASE {}", ident(object)),
                (Dialect::Postgres, "schema") => format!("SCHEMA {}", ident(object)),
                (Dialect::Postgres, "schema_tables") => {
                    format!("ALL TABLES IN SCHEMA {}", ident(object))
                }
                (Dialect::Postgres, "schema_sequences") => {
                    format!("ALL SEQUENCES IN SCHEMA {}", ident(object))
                }
                (Dialect::Postgres, "table") => format!("TABLE {}", qualified(object)),
                (Dialect::Postgres, other) => {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("Alcance desconhecido: {other}", "Unknown scope: {other}")
                    ))
                }
                (_, "server") => "*.*".to_string(),
                (_, "database" | "schema" | "schema_tables") => format!("{}.*", ident(object)),
                (_, "table") => qualified(object),
                (_, other) => {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("Alcance desconhecido: {other}", "Unknown scope: {other}")
                    ))
                }
            };
            let s = if *revoke {
                match d {
                    Dialect::Postgres if *grantable => {
                        format!("REVOKE GRANT OPTION FOR {privs} ON {target} FROM {w}")
                    }
                    _ => format!("REVOKE {privs} ON {target} FROM {w}"),
                }
            } else {
                format!(
                    "GRANT {privs} ON {target} TO {w}{}",
                    if *grantable { " WITH GRANT OPTION" } else { "" }
                )
            };
            real.push(s.clone());
            shown.push(s);
        }
        UserChange::Role {
            name,
            host,
            role,
            revoke,
        } => {
            need_name(name)?;
            let w = who(name, host);
            let r = match d {
                Dialect::Mysql => {
                    let (rn, rh) = role.split_once('@').unwrap_or((role, "%"));
                    who(rn, &Some(rh.to_string()))
                }
                _ => ident(role),
            };
            let s = if *revoke {
                format!("REVOKE {r} FROM {w}")
            } else {
                format!("GRANT {r} TO {w}")
            };
            real.push(s.clone());
            shown.push(s);
        }
    }
    Ok((real, shown))
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct UserChangeResult {
    /// The statements, with any password hidden.
    pub statements: Vec<String>,
    pub done: bool,
}

pub async fn change_user(
    pool: &dyn Database,
    c: &UserChange,
    dry_run: bool,
) -> Result<UserChangeResult> {
    let (real, shown) = match accounts::of(pool) {
        Some(_) => accounts::plan(c, pool)?,
        None => user_plan(c, pool.dialect())?,
    };
    if !dry_run {
        let mut conn = pool.acquire().await?;
        for (i, s) in real.iter().enumerate() {
            conn.run_statement(s)
                .await
                .map_err(|e| anyhow!("{}\n{}", e.message, shown[i]))?;
        }
    }
    Ok(UserChangeResult {
        statements: shown,
        done: !dry_run,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_statements_hide_the_password() {
        let c = UserChange::Create {
            name: "ana".into(),
            host: None,
            password: Some("se'gredo".into()),
            login: true,
            options: vec!["CREATEDB".into()],
        };
        let (real, shown) = user_plan(&c, Dialect::Postgres).unwrap();
        assert_eq!(
            real[0],
            "CREATE ROLE ana WITH LOGIN CREATEDB PASSWORD 'se''gredo'"
        );
        assert_eq!(
            shown[0],
            "CREATE ROLE ana WITH LOGIN CREATEDB PASSWORD '••••••'"
        );
        let (real, _) = user_plan(&c, Dialect::Mysql).unwrap();
        assert_eq!(real[0], "CREATE USER 'ana'@'%' IDENTIFIED BY 'se''gredo'");
        let g = UserChange::Grant {
            name: "ana".into(),
            host: Some("localhost".into()),
            privileges: vec!["SELECT".into(), "INSERT".into()],
            scope: "database".into(),
            object: "loja".into(),
            grantable: false,
            revoke: false,
        };
        assert_eq!(
            user_plan(&g, Dialect::Mysql).unwrap().0[0],
            "GRANT SELECT, INSERT ON `loja`.* TO 'ana'@'localhost'"
        );
        let bad = UserChange::Grant {
            name: "ana".into(),
            host: None,
            privileges: vec!["SELECT; DROP".into()],
            scope: "table".into(),
            object: "a.b".into(),
            grantable: false,
            revoke: false,
        };
        assert!(user_plan(&bad, Dialect::Postgres).is_err());
    }

    #[test]
    fn mysql_grant_lines_become_privileges() {
        let p = parse_mysql_grant("GRANT SELECT, INSERT, UPDATE (`nome`, `email`) ON `loja`.`clientes` TO `ana`@`%` WITH GRANT OPTION");
        assert_eq!(p[0].scope, "table");
        assert_eq!(p[0].object, "loja.clientes");
        assert_eq!(
            p[0].privileges,
            ["SELECT", "INSERT", "UPDATE (`nome`, `email`)"]
        );
        assert!(p[0].grantable);
        assert!(parse_mysql_grant("GRANT USAGE ON *.* TO `ana`@`%`").is_empty());
        let r = parse_mysql_grant("GRANT `leitor`@`%` TO `ana`@`%`");
        assert_eq!(r[0].scope, "role");
        assert_eq!(r[0].object, "leitor@%");
    }
}
