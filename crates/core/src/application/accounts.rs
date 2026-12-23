//! The accounts of the databases reached through JDBC. Each one is a line of
//! facts in [`BOOK`]: how to ask for the accounts and what they may do, and
//! how its statements are written.

use anyhow::{anyhow, Result};

use crate::application::ports::Database;
use crate::application::rows::text;
use crate::application::users::{unsupported, DbUser, Privilege, UserChange, UserList, HIDDEN};
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::{place_parts, quote_ident};
use crate::domain::sql::split::Dialect;

/// How one database manages its accounts. In the statements, `{w}` is the
/// account, `{p}` the password and `{n}` the name inside a text.
pub struct Accounts {
    /// Ids of the JDBC drivers, or none when the dialect says it all.
    drivers: &'static [&'static str],
    dialect: Dialect,
    /// Name, whether it can log in (1), whether it can do everything (1),
    /// a fact to show, and the roles it has, separated by commas.
    list: &'static str,
    /// Who this connection is, compared without case.
    me: &'static str,
    /// Scope, object, privilege and whether it can pass it on (1).
    grants: &'static str,
    create: &'static [&'static str],
    create_role: &'static str,
    password: &'static str,
    drop: &'static [&'static str],
    drop_role: &'static str,
    /// Names are kept in upper case when they aren't quoted.
    upper: bool,
    /// `GRANT … ON SCHEMA x` exists.
    schema_grants: bool,
    /// Word a REVOKE must end with.
    revoke_end: &'static str,
    /// Membership in a role isn't a GRANT.
    role: Option<(&'static str, &'static str)>,
}

const NOTHING: Accounts = Accounts {
    drivers: &[],
    dialect: Dialect::Ansi,
    list: "",
    me: "SELECT CURRENT_USER",
    grants: "",
    create: &["CREATE USER {w} PASSWORD {p}"],
    create_role: "CREATE ROLE {w}",
    password: "ALTER USER {w} PASSWORD {p}",
    drop: &["DROP USER {w}"],
    drop_role: "DROP ROLE {w}",
    upper: true,
    schema_grants: true,
    revoke_end: "",
    role: None,
};

const BOOK: &[Accounts] = &[
    Accounts {
        drivers: &["oracle"],
        dialect: Dialect::Oracle,
        list: "SELECT u.username, 1, CASE WHEN EXISTS (SELECT 1 FROM dba_role_privs d WHERE d.grantee = u.username AND d.granted_role = 'DBA') THEN 1 ELSE 0 END, \
               CASE WHEN u.account_status <> 'OPEN' THEN u.account_status END, \
               (SELECT LISTAGG(p.granted_role, ',') WITHIN GROUP (ORDER BY p.granted_role) FROM dba_role_privs p WHERE p.grantee = u.username) \
               FROM dba_users u WHERE u.oracle_maintained = 'N' OR u.username IN ('SYS', 'SYSTEM') \
               UNION ALL SELECT r.role, 0, 0, NULL, (SELECT LISTAGG(p.granted_role, ',') WITHIN GROUP (ORDER BY p.granted_role) FROM dba_role_privs p WHERE p.grantee = r.role) \
               FROM dba_roles r WHERE r.oracle_maintained = 'N' OR r.role IN ('CONNECT', 'RESOURCE', 'DBA') ORDER BY 2 DESC, 1",
        me: "SELECT USER FROM dual",
        grants: "SELECT 'server', '', privilege, CASE admin_option WHEN 'YES' THEN 1 ELSE 0 END FROM dba_sys_privs WHERE grantee = {n} \
                 UNION ALL SELECT 'role', granted_role, 'role', CASE admin_option WHEN 'YES' THEN 1 ELSE 0 END FROM dba_role_privs WHERE grantee = {n} \
                 UNION ALL SELECT 'table', owner || '.' || table_name, privilege, CASE grantable WHEN 'YES' THEN 1 ELSE 0 END FROM dba_tab_privs WHERE grantee = {n} \
                 ORDER BY 1, 2, 3",
        // Without a session the new account can't do anything at all.
        create: &["CREATE USER {w} IDENTIFIED BY {p}", "GRANT CREATE SESSION TO {w}"],
        password: "ALTER USER {w} IDENTIFIED BY {p}",
        schema_grants: false,
        ..NOTHING
    },
    Accounts {
        drivers: &["sqlserver"],
        dialect: Dialect::Sqlserver,
        // The logins of the server, with the roles of their user in this database.
        list: "SELECT p.name, CASE WHEN p.type = 'R' THEN 0 ELSE 1 END, CASE WHEN IS_SRVROLEMEMBER('sysadmin', p.name) = 1 THEN 1 ELSE 0 END, \
               CASE WHEN p.is_disabled = 1 THEN 'DISABLED' END, \
               STUFF((SELECT ',' + r.name FROM sys.database_role_members m JOIN sys.database_principals r ON r.principal_id = m.role_principal_id \
                      JOIN sys.database_principals u ON u.principal_id = m.member_principal_id WHERE u.sid = p.sid ORDER BY r.name FOR XML PATH('')), 1, 1, '') \
               FROM sys.server_principals p WHERE p.type IN ('S', 'U', 'G', 'E', 'X') AND p.name NOT LIKE '##%' AND p.name NOT LIKE 'NT %' \
               UNION ALL SELECT r.name, 0, 0, NULL, NULL FROM sys.database_principals r WHERE r.type = 'R' AND r.name <> 'public' ORDER BY 2 DESC, 1",
        me: "SELECT SUSER_SNAME()",
        grants: "SELECT CASE d.class WHEN 0 THEN 'database' WHEN 3 THEN 'schema' ELSE 'table' END, \
                 DB_NAME() + CASE d.class WHEN 0 THEN '' WHEN 3 THEN '.' + SCHEMA_NAME(d.major_id) ELSE '.' + OBJECT_SCHEMA_NAME(d.major_id) + '.' + OBJECT_NAME(d.major_id) END, \
                 CASE WHEN d.state = 'D' THEN 'DENY ' ELSE '' END + d.permission_name, CASE WHEN d.state = 'W' THEN 1 ELSE 0 END \
                 FROM sys.database_permissions d JOIN sys.database_principals u ON u.principal_id = d.grantee_principal_id \
                 WHERE d.class IN (0, 1, 3) AND (u.name = {n} OR u.sid = SUSER_SID({n})) \
                 UNION ALL SELECT 'role', r.name, 'role', 0 FROM sys.database_role_members m JOIN sys.database_principals r ON r.principal_id = m.role_principal_id \
                 JOIN sys.database_principals u ON u.principal_id = m.member_principal_id WHERE u.name = {n} OR u.sid = SUSER_SID({n}) \
                 UNION ALL SELECT 'server', '', s.permission_name, CASE WHEN s.state = 'W' THEN 1 ELSE 0 END FROM sys.server_permissions s \
                 JOIN sys.server_principals p ON p.principal_id = s.grantee_principal_id WHERE p.name = {n} ORDER BY 1, 2, 3",
        create: &["CREATE LOGIN {w} WITH PASSWORD = {p}", "CREATE USER {w} FOR LOGIN {w}"],
        password: "ALTER LOGIN {w} WITH PASSWORD = {p}",
        drop: &["DROP USER IF EXISTS {w}", "DROP LOGIN {w}"],
        upper: false,
        role: Some(("ALTER ROLE {r} ADD MEMBER {w}", "ALTER ROLE {r} DROP MEMBER {w}")),
        ..NOTHING
    },
    Accounts {
        drivers: &["h2", "h2-server"],
        list: "SELECT user_name, 1, CASE WHEN is_admin THEN 1 ELSE 0 END, NULL, \
               (SELECT LISTAGG(r.grantedrole, ',') FROM information_schema.rights r WHERE r.grantee = u.user_name AND r.grantedrole IS NOT NULL) \
               FROM information_schema.users u UNION ALL SELECT role_name, 0, 0, NULL, NULL FROM information_schema.roles ORDER BY 2 DESC, 1",
        grants: "SELECT CASE WHEN grantedrole IS NOT NULL THEN 'role' WHEN table_name IS NULL OR table_name = '' THEN 'schema' ELSE 'table' END, \
                 COALESCE(grantedrole, CASE WHEN table_name IS NULL OR table_name = '' THEN table_schema ELSE table_schema || '.' || table_name END), \
                 COALESCE(rights, 'role'), 0 FROM information_schema.rights WHERE grantee = {n} ORDER BY 1, 2",
        password: "ALTER USER {w} SET PASSWORD {p}",
        ..NOTHING
    },
    Accounts {
        drivers: &["hsqldb"],
        list: "SELECT user_name, 1, CASE WHEN admin THEN 1 ELSE 0 END, CAST(NULL AS VARCHAR(10)), \
               (SELECT GROUP_CONCAT(a.role_name) FROM information_schema.role_authorization_descriptors a WHERE a.grantee = u.user_name AND a.role_name <> 'PUBLIC') \
               FROM information_schema.system_users u \
               UNION ALL SELECT authorization_name, 0, 0, NULL, NULL FROM information_schema.authorizations WHERE authorization_type = 'ROLE' ORDER BY 2 DESC, 1",
        me: "VALUES (CURRENT_USER)",
        grants: "SELECT 'table', table_schema || '.' || table_name, privilege_type, CASE is_grantable WHEN 'YES' THEN 1 ELSE 0 END \
                 FROM information_schema.table_privileges WHERE grantee = {n} ORDER BY 2, 3",
        password: "ALTER USER {w} SET PASSWORD {p}",
        schema_grants: false,
        revoke_end: " RESTRICT",
        role: Some(("GRANT {r} TO {w}", "REVOKE {r} FROM {w} RESTRICT")),
        ..NOTHING
    },
    Accounts {
        drivers: &["firebird"],
        list: "SELECT TRIM(sec$user_name), 1, IIF(sec$admin, 1, 0), IIF(sec$active, NULL, 'INACTIVE'), \
               (SELECT LIST(TRIM(p.rdb$relation_name), ',') FROM rdb$user_privileges p WHERE p.rdb$user = sec$user_name AND p.rdb$object_type = 13) \
               FROM sec$users UNION ALL SELECT TRIM(rdb$role_name), 0, 0, NULL, NULL FROM rdb$roles WHERE COALESCE(rdb$system_flag, 0) = 0 ORDER BY 2 DESC, 1",
        me: "SELECT CURRENT_USER FROM rdb$database",
        grants: "SELECT IIF(rdb$object_type = 13, 'role', 'table'), TRIM(rdb$relation_name), \
                 CASE TRIM(rdb$privilege) WHEN 'S' THEN 'SELECT' WHEN 'I' THEN 'INSERT' WHEN 'U' THEN 'UPDATE' WHEN 'D' THEN 'DELETE' WHEN 'R' THEN 'REFERENCES' WHEN 'X' THEN 'EXECUTE' WHEN 'M' THEN 'role' WHEN 'G' THEN 'USAGE' ELSE TRIM(rdb$privilege) END, \
                 IIF(COALESCE(rdb$grant_option, 0) > 0, 1, 0) FROM rdb$user_privileges WHERE rdb$user = {n} ORDER BY 1, 2, 3",
        schema_grants: false,
        ..NOTHING
    },
    Accounts {
        drivers: &["yugabyte", "opengauss", "kingbase"],
        list: "SELECT r.rolname, CASE WHEN r.rolcanlogin THEN 1 ELSE 0 END, CASE WHEN r.rolsuper THEN 1 ELSE 0 END, NULL, \
               (SELECT string_agg(b.rolname::text, ',') FROM pg_auth_members m JOIN pg_roles b ON b.oid = m.roleid WHERE m.member = r.oid) \
               FROM pg_roles r WHERE r.rolname NOT LIKE 'pg\\_%' ORDER BY 2 DESC, 1",
        grants: "SELECT 'table', table_schema || '.' || table_name, privilege_type, CASE is_grantable WHEN 'YES' THEN 1 ELSE 0 END \
                 FROM information_schema.role_table_grants WHERE grantee = {n} ORDER BY 2, 3",
        upper: false,
        ..NOTHING
    },
    Accounts {
        drivers: &["redshift"],
        list: "SELECT usename, 1, CASE WHEN usesuper THEN 1 ELSE 0 END, CAST(NULL AS varchar), CAST(NULL AS varchar) FROM pg_user \
               UNION ALL SELECT role_name, 0, 0, NULL, NULL FROM svv_roles WHERE role_name NOT LIKE 'sys:%' ORDER BY 2 DESC, 1",
        grants: "SELECT 'table', namespace_name || '.' || relation_name, privilege_type, CASE WHEN admin_option THEN 1 ELSE 0 END \
                 FROM svv_relation_privileges WHERE identity_name = {n} ORDER BY 2, 3",
        upper: false,
        ..NOTHING
    },
    Accounts {
        drivers: &["hana"],
        list: "SELECT u.user_name, 1, 0, CASE u.user_deactivated WHEN 'TRUE' THEN 'DEACTIVATED' END, \
               (SELECT STRING_AGG(g.role_name, ',') FROM sys.granted_roles g WHERE g.grantee = u.user_name) FROM sys.users u \
               UNION ALL SELECT role_name, 0, 0, NULL, NULL FROM sys.roles ORDER BY 2 DESC, 1",
        me: "SELECT CURRENT_USER FROM dummy",
        grants: "SELECT CASE WHEN object_name IS NOT NULL THEN 'table' WHEN schema_name IS NOT NULL THEN 'schema' ELSE 'server' END, \
                 COALESCE(schema_name || COALESCE('.' || object_name, ''), ''), privilege, CASE is_grantable WHEN 'TRUE' THEN 1 ELSE 0 END \
                 FROM sys.granted_privileges WHERE grantee = {n} ORDER BY 1, 2, 3",
        // Passwords go between double quotes there.
        create: &["CREATE USER {w} PASSWORD {q}"],
        password: "ALTER USER {w} PASSWORD {q}",
        ..NOTHING
    },
    Accounts {
        drivers: &["vertica"],
        list: "SELECT user_name, 1, CASE WHEN is_super_user THEN 1 ELSE 0 END, CASE WHEN is_locked THEN 'LOCKED' END, all_roles FROM v_catalog.users \
               UNION ALL SELECT name, 0, 0, NULL, assigned_roles FROM v_catalog.roles ORDER BY 2 DESC, 1",
        me: "SELECT CURRENT_USER()",
        grants: "SELECT CASE object_type WHEN 'SCHEMA' THEN 'schema' WHEN 'DATABASE' THEN 'database' ELSE 'table' END, \
                 COALESCE(object_schema || '.', '') || object_name, privileges_description, 0 FROM v_catalog.grants WHERE grantee = {n} ORDER BY 1, 2",
        create: &["CREATE USER {w} IDENTIFIED BY {p}"],
        password: "ALTER USER {w} IDENTIFIED BY {p}",
        upper: false,
        ..NOTHING
    },
    Accounts {
        drivers: &["exasol"],
        list: "SELECT user_name, 1, 0, CAST(NULL AS VARCHAR(10)), CAST(NULL AS VARCHAR(10)) FROM exa_dba_users \
               UNION ALL SELECT role_name, 0, 0, NULL, NULL FROM exa_dba_roles ORDER BY 2 DESC, 1",
        grants: "SELECT CASE object_type WHEN 'SCHEMA' THEN 'schema' ELSE 'table' END, COALESCE(object_schema || '.', '') || object_name, privilege, 0 \
                 FROM exa_dba_obj_privs WHERE grantee = {n} ORDER BY 1, 2, 3",
        create: &["CREATE USER {w} IDENTIFIED BY {q}", "GRANT CREATE SESSION TO {w}"],
        password: "ALTER USER {w} IDENTIFIED BY {q}",
        ..NOTHING
    },
    Accounts {
        drivers: &["snowflake"],
        list: "SELECT grantee_name, 1, MAX(IFF(role = 'ACCOUNTADMIN', 1, 0)), NULL, LISTAGG(role, ',') \
               FROM snowflake.account_usage.grants_to_users WHERE deleted_on IS NULL GROUP BY grantee_name \
               UNION ALL SELECT role_name, 0, 0, NULL, NULL FROM information_schema.applicable_roles ORDER BY 2 DESC, 1",
        me: "SELECT CURRENT_USER()",
        grants: "SELECT 'role', role, 'role', 0 FROM snowflake.account_usage.grants_to_users WHERE deleted_on IS NULL AND grantee_name = {n} ORDER BY 2",
        create: &["CREATE USER {w} PASSWORD = {p}"],
        password: "ALTER USER {w} SET PASSWORD = {p}",
        role: Some(("GRANT ROLE {r} TO USER {w}", "REVOKE ROLE {r} FROM USER {w}")),
        ..NOTHING
    },
    // Db2 leaves the accounts to the operating system; only what they may do
    // is in the database.
    Accounts {
        drivers: &["db2"],
        list: "SELECT RTRIM(grantee), CASE granteetype WHEN 'R' THEN 0 ELSE 1 END, MAX(CASE dbadmauth WHEN 'Y' THEN 1 ELSE 0 END), CAST(NULL AS VARCHAR(10)), CAST(NULL AS VARCHAR(10)) \
               FROM syscat.dbauth GROUP BY grantee, granteetype ORDER BY 2 DESC, 1",
        me: "VALUES SESSION_USER",
        grants: "SELECT 'table', RTRIM(tabschema) || '.' || tabname, p.name, CASE p.has WHEN 'G' THEN 1 ELSE 0 END FROM syscat.tabauth t, \
                 LATERAL (VALUES ('SELECT', t.selectauth), ('INSERT', t.insertauth), ('UPDATE', t.updateauth), ('DELETE', t.deleteauth), ('ALTER', t.alterauth), ('CONTROL', t.controlauth)) AS p (name, has) \
                 WHERE t.grantee = {n} AND p.has <> 'N' ORDER BY 2, 3",
        create: &[],
        password: "",
        drop: &[],
        ..NOTHING
    },
];

/// In SQL Server each database keeps its own permissions, and `grants` only
/// sees the one of the connection up to here.
const ELSEWHERE: &str = " UNION ALL SELECT 'role'";

/// Runs a statement of SQL Server inside another of its databases.
fn inside(db: &str, sql: &str) -> String {
    format!(
        "EXEC {}.sys.sp_executesql N'{}'",
        quote_ident(db, Dialect::Sqlserver),
        sql.replace('\'', "''")
    )
}

/// The page of the book for this database.
pub fn of(pool: &dyn Database) -> Option<&'static Accounts> {
    let (product, d) = (pool.product(), pool.dialect());
    // PostgreSQL through JDBC is as good as the native one.
    if product.is_empty() || !d.over_jdbc() {
        return None;
    }
    BOOK.iter().find(|a| a.drivers.contains(&product))
}

fn on(v: String) -> bool {
    matches!(v.as_str(), "1" | "1.0" | "true")
}

pub async fn users(pool: &dyn Database) -> Result<UserList> {
    let a = of(pool).ok_or_else(unsupported)?;
    let mut conn = pool.acquire().await?;
    let me = conn.fetch(a.me, 1).await.unwrap_or_default();
    let me = me.first().map(|r| text(r.first())).unwrap_or_default();
    let list = match conn.fetch(a.list, 10_000).await {
        Ok(list) => list,
        Err(e) => {
            return Ok(UserList {
                limited: true,
                note: Some(crate::trf!(
                    "Esta conta não pode ler a lista de usuários: {}",
                    "This account can't read the user list: {}",
                    e.message
                )),
                users: vec![DbUser {
                    name: me,
                    can_login: true,
                    current: true,
                    ..Default::default()
                }],
            })
        }
    };
    let users = list
        .iter()
        .map(|r| {
            let name = text(r.first());
            let fact = text(r.get(3));
            DbUser {
                current: !me.is_empty() && name.eq_ignore_ascii_case(&me),
                can_login: on(text(r.get(1))),
                superuser: on(text(r.get(2))),
                flags: (!fact.is_empty())
                    .then(|| fact.to_lowercase())
                    .into_iter()
                    .collect(),
                member_of: text(r.get(4))
                    .split(',')
                    .map(|s| s.trim().trim_end_matches('*').to_string())
                    .filter(|s| !s.is_empty())
                    .collect(),
                name,
                ..Default::default()
            }
        })
        .collect();
    Ok(UserList {
        users,
        limited: false,
        note: a.create.is_empty().then(|| {
            crate::i18n::tr(
                "Neste banco, as contas e senhas são do sistema operacional do servidor. Aqui dá para ver e mudar as permissões.",
                "In this database, accounts and passwords belong to the server's operating system. Here you can see and change the permissions.",
            )
            .into()
        }),
    })
}

pub async fn privileges(pool: &dyn Database, name: &str) -> Result<Vec<Privilege>> {
    let a = of(pool).ok_or_else(unsupported)?;
    let mut conn = pool.acquire().await?;
    let sql = a.grants.replace("{n}", &string_literal(name, a.dialect));
    let mut rows = conn
        .fetch(&sql, 50_000)
        .await
        .map_err(|e| anyhow!("{}", e.message))?;
    if a.dialect == Dialect::Sqlserver {
        let others = conn
            .fetch(
                "SELECT name FROM sys.databases WHERE HAS_DBACCESS(name) = 1 AND name <> DB_NAME() AND name NOT IN ('tempdb', 'model') ORDER BY name",
                1000,
            )
            .await
            .unwrap_or_default();
        let one = sql.split(ELSEWHERE).next().unwrap_or_default();
        for db in &others {
            // A database that went offline meanwhile doesn't hide the others.
            let more = conn.fetch(&inside(&text(db.first()), one), 50_000).await;
            rows.extend(more.unwrap_or_default());
        }
    }
    let mut out: Vec<Privilege> = vec![];
    for r in &rows {
        let (scope, object, grantable) = (text(r.first()), text(r.get(1)), on(text(r.get(3))));
        let what = match scope.as_str() {
            "role" => crate::i18n::tr("papel", "role").to_string(),
            _ => text(r.get(2)),
        };
        let same = out
            .iter_mut()
            .find(|p| p.scope == scope && p.object == object && p.grantable == grantable);
        match same {
            Some(p) if p.privileges.contains(&what) => {}
            Some(p) => p.privileges.push(what),
            None => out.push(Privilege {
                scope,
                object,
                privileges: vec![what],
                grantable,
            }),
        }
    }
    Ok(out)
}

/// The statements for a change, and the same ones with the password hidden.
pub fn plan(c: &UserChange, pool: &dyn Database) -> Result<(Vec<String>, Vec<String>)> {
    write(c, of(pool).ok_or_else(unsupported)?)
}

fn write(c: &UserChange, a: &Accounts) -> Result<(Vec<String>, Vec<String>)> {
    let d = a.dialect;
    let ident = |s: &str| quote_ident(s, d);
    // A new account typed as `ana` is the ANA that logs in as `ana`.
    let fresh = |s: &str| {
        let plain = s.starts_with(|c: char| c.is_ascii_alphabetic())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if a.upper && plain && !s.chars().any(|c| c.is_ascii_uppercase()) {
            s.to_uppercase()
        } else {
            s.to_string()
        }
    };
    let place = |o: &str| {
        place_parts(o)
            .iter()
            .map(|p| quote_ident(p, d))
            .collect::<Vec<_>>()
            .join(".")
    };
    let missing = |ok: bool, pt: &'static str, en: &'static str| {
        if ok {
            Ok(())
        } else {
            Err(anyhow!("{}", crate::i18n::tr(pt, en)))
        }
    };
    let named = |n: &str| {
        missing(
            !n.trim().is_empty(),
            "Escreva o nome do usuário.",
            "Enter the user name.",
        )
    };
    let secret = |p: &str| {
        missing(
            !p.is_empty(),
            "Este banco pede uma senha.",
            "This database needs a password.",
        )
    };
    let by_system = || {
        missing(
            !a.create.is_empty(),
            "Neste banco, contas e senhas são do sistema operacional do servidor.",
            "In this database, accounts and passwords belong to the server's operating system.",
        )
    };
    let fill = |format: &str, name: &str, password: Option<&str>| {
        let (p, q) = match password {
            Some(p) => {
                // Oracle takes the password as a name, between double quotes.
                let quoted = format!("\"{}\"", p.replace('"', "\"\""));
                let text = if d == Dialect::Oracle {
                    quoted.clone()
                } else {
                    string_literal(p, d)
                };
                (text, quoted)
            }
            None => (HIDDEN.to_string(), HIDDEN.to_string()),
        };
        // The password goes last: it may have braces of its own.
        format
            .replace("{w}", &ident(name.trim()))
            .replace("{p}", &p)
            .replace("{q}", &q)
    };
    let mut real = vec![];
    let mut shown = vec![];
    match c {
        UserChange::Create {
            name,
            password,
            login,
            ..
        } => {
            named(name)?;
            let name = &fresh(name.trim());
            if *login {
                by_system()?;
                let p = password.as_deref().unwrap_or("");
                secret(p)?;
                real.extend(a.create.iter().map(|f| fill(f, name, Some(p))));
                shown.extend(a.create.iter().map(|f| fill(f, name, None)));
            } else {
                real.push(fill(a.create_role, name, None));
            }
        }
        UserChange::Password { name, password, .. } => {
            named(name)?;
            by_system()?;
            secret(password)?;
            real.push(fill(a.password, name, Some(password)));
            shown.push(fill(a.password, name, None));
        }
        UserChange::Drop { name, role, .. } => {
            named(name)?;
            if *role == Some(true) {
                real.push(fill(a.drop_role, name, None));
            } else {
                by_system()?;
                real.extend(a.drop.iter().map(|f| fill(f, name, None)));
            }
        }
        UserChange::Grant {
            name,
            privileges,
            scope,
            object,
            grantable,
            revoke,
            ..
        } => {
            named(name)?;
            missing(
                !privileges.is_empty(),
                "Marque pelo menos um privilégio.",
                "Select at least one privilege.",
            )?;
            for p in privileges {
                // Keywords only: they go into the statement as they are.
                let word = |c: char| c.is_ascii_alphabetic() || c == ' ' || c == '_';
                if !p.chars().all(word) {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("Privilégio inválido: {p}", "Invalid privilege: {p}")
                    ));
                }
            }
            let target = match (d, scope.as_str()) {
                (_, "server") | (Dialect::Sqlserver, "database") => String::new(),
                (Dialect::Sqlserver, "schema" | "schema_tables") => {
                    format!(" ON SCHEMA::{}", ident(place_parts(object).last().unwrap()))
                }
                (_, "schema" | "schema_tables") if a.schema_grants => {
                    format!(" ON SCHEMA {}", place(object))
                }
                (_, "table") => format!(" ON {}", place(object)),
                (_, other) => {
                    return Err(anyhow!(
                        "{}",
                        crate::trf!("Alcance desconhecido: {other}", "Unknown scope: {other}")
                    ))
                }
            };
            // Taking back a refusal is a REVOKE too.
            let names: Vec<&str> = privileges
                .iter()
                .map(|p| p.strip_prefix("DENY ").unwrap_or(p))
                .collect();
            let (w, privs) = (ident(name), names.join(", "));
            // `loja.dbo.pedidos`: the permission lives in the database `loja`.
            let parts = place_parts(object);
            let database = match scope.as_str() {
                _ if d != Dialect::Sqlserver || object.trim().is_empty() => None,
                "database" => parts.first(),
                "schema" | "schema_tables" if parts.len() > 1 => parts.first(),
                "table" if parts.len() > 2 => parts.first(),
                _ => None,
            };
            let target = match database {
                Some(_) if scope == "table" => format!(
                    " ON {}",
                    parts[1..]
                        .iter()
                        .map(|p| ident(p))
                        .collect::<Vec<_>>()
                        .join(".")
                ),
                _ => target,
            };
            let sql = match (*revoke, *grantable) {
                // SQL Server only takes it all back with CASCADE.
                (true, true) if d == Dialect::Sqlserver => {
                    format!("REVOKE {privs}{target} FROM {w} CASCADE")
                }
                (true, _) => format!("REVOKE {privs}{target} FROM {w}{}", a.revoke_end),
                (false, true) if scope == "server" && d == Dialect::Oracle => {
                    format!("GRANT {privs}{target} TO {w} WITH ADMIN OPTION")
                }
                (false, true) => format!("GRANT {privs}{target} TO {w} WITH GRANT OPTION"),
                (false, false) => format!("GRANT {privs}{target} TO {w}"),
            };
            real.push(match database {
                None => sql,
                Some(db) if *revoke => inside(db, &sql),
                // The login may not have entered that database yet.
                Some(db) => {
                    let n = string_literal(name, d);
                    inside(
                        db,
                        &format!("IF DATABASE_PRINCIPAL_ID({n}) IS NULL AND SUSER_ID({n}) IS NOT NULL CREATE USER {w} FOR LOGIN {w}; {sql}"),
                    )
                }
            });
        }
        UserChange::Role {
            name, role, revoke, ..
        } => {
            named(name)?;
            let (give, take) = a
                .role
                .unwrap_or(("GRANT {r} TO {w}", "REVOKE {r} FROM {w}"));
            let format = if *revoke { take } else { give };
            real.push(
                format
                    .replace("{r}", &quote_ident(role, d))
                    .replace("{w}", &ident(name)),
            );
        }
    }
    if shown.is_empty() {
        shown = real.clone();
    }
    Ok((real, shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(driver: &str) -> &'static Accounts {
        BOOK.iter().find(|a| a.drivers.contains(&driver)).unwrap()
    }

    /// The screens offer the accounts of exactly these databases.
    #[test]
    fn the_interface_knows_them() {
        let ts = include_str!("../../../../frontend/src/features/admin/serverSql.ts");
        let line = ts.lines().find(|l| l.contains("const ACCOUNTS")).unwrap();
        for id in BOOK.iter().flat_map(|a| a.drivers) {
            assert!(line.contains(&format!("'{id}'")), "{id}");
        }
    }

    #[test]
    fn each_database_has_its_own_words() {
        let create = UserChange::Create {
            name: "ana".into(),
            host: None,
            password: Some("se'g{w}\"o".into()),
            login: true,
            options: vec![],
        };
        let (real, shown) = write(&create, page("oracle")).unwrap();
        assert_eq!(
            real[0],
            "CREATE USER \"ANA\" IDENTIFIED BY \"se'g{w}\"\"o\""
        );
        assert_eq!(real[1], "GRANT CREATE SESSION TO \"ANA\"");
        assert_eq!(
            shown[0],
            format!("CREATE USER \"ANA\" IDENTIFIED BY {HIDDEN}")
        );
        let (real, _) = write(&create, page("sqlserver")).unwrap();
        assert!(
            real[0].starts_with("CREATE LOGIN [ana] WITH PASSWORD = "),
            "{}",
            real[0]
        );
        assert!(real[0].contains("se''g{w}\"o"));
        assert!(write(&create, page("db2")).is_err());
        let grant = |scope: &str, object: &str, p: &str| UserChange::Grant {
            name: if p == "SELECT" && object.contains("dbo") {
                "ana"
            } else {
                "ANA"
            }
            .into(),
            host: None,
            privileges: vec![p.into()],
            scope: scope.into(),
            object: object.into(),
            grantable: false,
            revoke: false,
        };
        let one = |c: &UserChange, driver: &str| write(c, page(driver)).map(|p| p.0[0].clone());
        assert_eq!(
            one(&grant("schema", "loja.dbo", "SELECT"), "sqlserver").unwrap(),
            "EXEC [loja].sys.sp_executesql N'IF DATABASE_PRINCIPAL_ID(''ana'') IS NULL AND SUSER_ID(''ana'') IS NOT NULL CREATE USER [ana] FOR LOGIN [ana]; GRANT SELECT ON SCHEMA::[dbo] TO [ana]'"
        );
        assert!(
            one(&grant("table", "loja.dbo.pedidos", "SELECT"), "sqlserver")
                .unwrap()
                .ends_with("GRANT SELECT ON [dbo].[pedidos] TO [ana]'")
        );
        assert_eq!(
            one(&grant("table", "dbo.pedidos", "SELECT"), "sqlserver").unwrap(),
            "GRANT SELECT ON [dbo].[pedidos] TO [ana]"
        );
        assert_eq!(page("sqlserver").grants.matches(ELSEWHERE).count(), 1);
        assert_eq!(
            one(&grant("table", "LOJA.PEDIDOS", "SELECT"), "oracle").unwrap(),
            r#"GRANT SELECT ON "LOJA"."PEDIDOS" TO "ANA""#
        );
        assert_eq!(
            one(&grant("server", "", "CREATE TABLE"), "oracle").unwrap(),
            r#"GRANT CREATE TABLE TO "ANA""#
        );
        assert!(one(&grant("schema", "LOJA", "SELECT"), "oracle").is_err());
        assert!(one(&grant("table", "a.b", "SELECT; DROP"), "h2").is_err());
        let role = UserChange::Role {
            name: "ana".into(),
            host: None,
            role: "db_owner".into(),
            revoke: false,
        };
        assert_eq!(
            one(&role, "sqlserver").unwrap(),
            "ALTER ROLE [db_owner] ADD MEMBER [ana]"
        );
    }
}
