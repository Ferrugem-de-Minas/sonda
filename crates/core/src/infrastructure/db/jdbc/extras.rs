//! Triggers, sequences, routines and views of the databases whose driver
//! doesn't list them, or doesn't show their code. In the queries, `{s}` is
//! the schema and `{n}` the object, both as texts.

use super::Pool;
use crate::domain::sql::literal::string_literal;
use crate::domain::sql::quote::{place_parts, qualified};
use serde_json::Value;

pub struct Extras {
    drivers: &'static [&'static str],
    /// Name, kind and comment.
    list: &'static [&'static str],
    /// Kind and the query that gives its code, in one or more rows. A code
    /// without its `CREATE` is only the body.
    code: &'static [(&'static str, &'static str)],
}

const PG_LIST: &[&str] = &[
    "SELECT p.proname, CASE WHEN pg_get_function_result(p.oid) IS NULL THEN 'procedure' ELSE 'function' END, obj_description(p.oid, 'pg_proc') FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {s}",
    "SELECT c.relname, 'sequence', obj_description(c.oid, 'pg_class') FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {s} AND c.relkind = 'S'",
    "SELECT DISTINCT t.tgname, 'trigger', c.relname FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {s} AND NOT t.tgisinternal",
];
const PG_CODE: &[(&str, &str)] = &[
    ("function", "SELECT pg_get_functiondef(p.oid) || ';' FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {s} AND p.proname = {n}"),
    ("procedure", "SELECT pg_get_functiondef(p.oid) || ';' FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {s} AND p.proname = {n}"),
    ("trigger", "SELECT pg_get_triggerdef(t.oid) || ';' FROM pg_trigger t JOIN pg_class c ON c.oid = t.tgrelid JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {s} AND t.tgname = {n}"),
    ("view", "SELECT pg_get_viewdef(c.oid) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {s} AND c.relname = {n}"),
];

const BOOK: &[Extras] = &[
    Extras {
        drivers: &["yugabyte", "opengauss", "kingbase"],
        list: PG_LIST,
        code: PG_CODE,
    },
    Extras {
        drivers: &["redshift"],
        list: &[],
        code: &[("view", "SELECT pg_get_viewdef(c.oid) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace WHERE n.nspname = {s} AND c.relname = {n}"),
            ("function", "SELECT prosrc FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {s} AND p.proname = {n}"),
            ("procedure", "SELECT prosrc FROM pg_proc_info p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = {s} AND p.proname = {n}")],
    },
    Extras {
        drivers: &["db2"],
        list: &[
            "SELECT routinename, CASE routinetype WHEN 'P' THEN 'procedure' ELSE 'function' END, remarks FROM syscat.routines WHERE routineschema = {s} AND origin IN ('E', 'Q')",
            "SELECT trigname, 'trigger', remarks FROM syscat.triggers WHERE trigschema = {s}",
            "SELECT seqname, 'sequence', remarks FROM syscat.sequences WHERE seqschema = {s} AND seqtype = 'S'",
        ],
        code: &[
            ("procedure", "SELECT text FROM syscat.routines WHERE routineschema = {s} AND routinename = {n}"),
            ("function", "SELECT text FROM syscat.routines WHERE routineschema = {s} AND routinename = {n}"),
            ("trigger", "SELECT text FROM syscat.triggers WHERE trigschema = {s} AND trigname = {n}"),
            ("view", "SELECT text FROM syscat.views WHERE viewschema = {s} AND viewname = {n}"),
            ("sequence", "SELECT 'START WITH ' || RTRIM(CHAR(start)) || ' INCREMENT BY ' || RTRIM(CHAR(increment)) FROM syscat.sequences WHERE seqschema = {s} AND seqname = {n}"),
        ],
    },
    Extras {
        drivers: &["firebird"],
        list: &[
            "SELECT TRIM(rdb$trigger_name), 'trigger', TRIM(rdb$relation_name) FROM rdb$triggers WHERE COALESCE(rdb$system_flag, 0) = 0",
            "SELECT TRIM(rdb$generator_name), 'sequence', NULL FROM rdb$generators WHERE COALESCE(rdb$system_flag, 0) = 0",
            "SELECT TRIM(rdb$procedure_name), 'procedure', NULL FROM rdb$procedures WHERE COALESCE(rdb$system_flag, 0) = 0 AND rdb$package_name IS NULL",
            "SELECT TRIM(rdb$function_name), 'function', NULL FROM rdb$functions WHERE COALESCE(rdb$system_flag, 0) = 0 AND rdb$package_name IS NULL",
            "SELECT TRIM(rdb$package_name), 'package', NULL FROM rdb$packages WHERE COALESCE(rdb$system_flag, 0) = 0",
        ],
        code: &[
            ("trigger", "SELECT 'CREATE TRIGGER \"' || TRIM(rdb$trigger_name) || '\" FOR \"' || TRIM(rdb$relation_name) || '\" ' || IIF(rdb$trigger_inactive = 1, 'INACTIVE ', '') \
                || CASE rdb$trigger_type WHEN 1 THEN 'BEFORE INSERT' WHEN 2 THEN 'AFTER INSERT' WHEN 3 THEN 'BEFORE UPDATE' WHEN 4 THEN 'AFTER UPDATE' WHEN 5 THEN 'BEFORE DELETE' WHEN 6 THEN 'AFTER DELETE' \
                   WHEN 17 THEN 'BEFORE INSERT OR UPDATE' WHEN 18 THEN 'AFTER INSERT OR UPDATE' WHEN 25 THEN 'BEFORE INSERT OR DELETE' WHEN 26 THEN 'AFTER INSERT OR DELETE' \
                   WHEN 27 THEN 'BEFORE UPDATE OR DELETE' WHEN 28 THEN 'AFTER UPDATE OR DELETE' WHEN 113 THEN 'BEFORE INSERT OR UPDATE OR DELETE' WHEN 114 THEN 'AFTER INSERT OR UPDATE OR DELETE' ELSE '' END \
                || ' POSITION ' || rdb$trigger_sequence || ASCII_CHAR(10) || rdb$trigger_source FROM rdb$triggers WHERE rdb$trigger_name = {n}"),
            ("procedure", "SELECT rdb$procedure_source FROM rdb$procedures WHERE rdb$procedure_name = {n} AND rdb$package_name IS NULL"),
            ("function", "SELECT rdb$function_source FROM rdb$functions WHERE rdb$function_name = {n} AND rdb$package_name IS NULL"),
            ("package", "SELECT 'CREATE PACKAGE \"' || TRIM(rdb$package_name) || '\" AS' || ASCII_CHAR(10) || rdb$package_header_source FROM rdb$packages WHERE rdb$package_name = {n}"),
            ("view", "SELECT rdb$view_source FROM rdb$relations WHERE rdb$relation_name = {n}"),
            ("sequence", "SELECT 'START WITH ' || COALESCE(rdb$initial_value, 1) || ' INCREMENT BY ' || COALESCE(rdb$generator_increment, 1) FROM rdb$generators WHERE rdb$generator_name = {n}"),
        ],
    },
    Extras {
        drivers: &["h2", "h2-server"],
        list: &[
            "SELECT sequence_name, 'sequence', remarks FROM information_schema.sequences WHERE sequence_schema = {s} AND sequence_name NOT LIKE 'SYSTEM_SEQUENCE%'",
            "SELECT trigger_name, 'trigger', event_object_table FROM information_schema.triggers WHERE trigger_schema = {s}",
        ],
        code: &[
            ("sequence", "SELECT 'START WITH ' || start_value || ' INCREMENT BY ' || increment FROM information_schema.sequences WHERE sequence_schema = {s} AND sequence_name = {n}"),
            ("trigger", "SELECT 'CREATE TRIGGER \"' || trigger_schema || '\".\"' || trigger_name || '\" ' || action_timing || ' ' || event_manipulation || ' ON \"' || event_object_schema || '\".\"' || event_object_table || '\"' || CASE action_orientation WHEN 'ROW' THEN ' FOR EACH ROW' ELSE '' END || ' CALL ''' || java_class || ''';' FROM information_schema.triggers WHERE trigger_schema = {s} AND trigger_name = {n}"),
        ],
    },
    Extras {
        drivers: &["hsqldb"],
        list: &[
            "SELECT sequence_name, 'sequence', CAST(NULL AS VARCHAR(10)) FROM information_schema.sequences WHERE sequence_schema = {s}",
            "SELECT trigger_name, 'trigger', event_object_table FROM information_schema.triggers WHERE trigger_schema = {s}",
        ],
        code: &[
            ("sequence", "SELECT 'START WITH ' || start_value || ' INCREMENT BY ' || increment FROM information_schema.sequences WHERE sequence_schema = {s} AND sequence_name = {n}"),
            ("trigger", "SELECT 'CREATE TRIGGER \"' || trigger_schema || '\".\"' || trigger_name || '\" ' || action_timing || ' ' || event_manipulation || ' ON \"' || event_object_schema || '\".\"' || event_object_table || '\"' \
                || CASE WHEN COALESCE(action_reference_old_row, action_reference_new_row, action_reference_old_table, action_reference_new_table) IS NULL THEN '' ELSE ' REFERENCING' END \
                || COALESCE(' OLD ROW AS ' || action_reference_old_row, '') || COALESCE(' NEW ROW AS ' || action_reference_new_row, '') || COALESCE(' OLD TABLE AS ' || action_reference_old_table, '') || COALESCE(' NEW TABLE AS ' || action_reference_new_table, '') \
                || ' FOR EACH ' || action_orientation || ' ' || action_statement FROM information_schema.triggers WHERE trigger_schema = {s} AND trigger_name = {n}"),
        ],
    },
    Extras {
        drivers: &["derby", "derby-server"],
        list: &[
            "SELECT t.triggername, 'trigger', b.tablename FROM sys.systriggers t JOIN sys.sysschemas s ON s.schemaid = t.schemaid JOIN sys.systables b ON b.tableid = t.tableid WHERE s.schemaname = {s}",
            "SELECT q.sequencename, 'sequence', CAST(NULL AS VARCHAR(10)) FROM sys.syssequences q JOIN sys.sysschemas s ON s.schemaid = q.schemaid WHERE s.schemaname = {s}",
        ],
        code: &[
            ("trigger", "SELECT 'CREATE TRIGGER \"' || t.triggername || '\" ' || CASE t.firingtime WHEN 'B' THEN 'NO CASCADE BEFORE ' ELSE 'AFTER ' END || CASE t.event WHEN 'I' THEN 'INSERT' WHEN 'D' THEN 'DELETE' ELSE 'UPDATE' END || ' ON \"' || s.schemaname || '\".\"' || b.tablename || '\" FOR EACH ' || CASE t.type WHEN 'R' THEN 'ROW ' ELSE 'STATEMENT ' END, t.triggerdefinition FROM sys.systriggers t JOIN sys.sysschemas s ON s.schemaid = t.schemaid JOIN sys.systables b ON b.tableid = t.tableid WHERE s.schemaname = {s} AND t.triggername = {n}"),
            ("view", "SELECT v.viewdefinition FROM sys.sysviews v JOIN sys.systables t ON t.tableid = v.tableid JOIN sys.sysschemas s ON s.schemaid = t.schemaid WHERE s.schemaname = {s} AND t.tablename = {n}"),
            ("sequence", "SELECT 'START WITH ' || TRIM(CAST(CAST(q.startvalue AS CHAR(20)) AS VARCHAR(20))) || ' INCREMENT BY ' || TRIM(CAST(CAST(q.increment AS CHAR(20)) AS VARCHAR(20))) FROM sys.syssequences q JOIN sys.sysschemas s ON s.schemaid = q.schemaid WHERE s.schemaname = {s} AND q.sequencename = {n}"),
        ],
    },
    Extras {
        drivers: &["duckdb"],
        list: &[
            "SELECT sequence_name, 'sequence', comment FROM duckdb_sequences() WHERE schema_name = {s}",
            "SELECT DISTINCT function_name, 'function', NULL FROM duckdb_functions() WHERE schema_name = {s} AND NOT internal AND function_type IN ('macro', 'table_macro')",
        ],
        code: &[
            ("sequence", "SELECT sql FROM duckdb_sequences() WHERE schema_name = {s} AND sequence_name = {n}"),
            ("function", "SELECT 'CREATE MACRO \"' || function_name || '\"(' || array_to_string(parameters, ', ') || ') AS ' || CASE function_type WHEN 'table_macro' THEN 'TABLE ' ELSE '' END || macro_definition || ';' FROM duckdb_functions() WHERE schema_name = {s} AND function_name = {n}"),
            ("view", "SELECT sql FROM duckdb_views() WHERE schema_name = {s} AND view_name = {n}"),
        ],
    },
    Extras {
        drivers: &["informix"],
        list: &[
            "SELECT TRIM(procname), CASE isproc WHEN 't' THEN 'procedure' ELSE 'function' END, '' FROM sysprocedures WHERE owner = {s} AND mode IN ('O', 'o', 'D', 'd', 'R', 'r')",
            "SELECT TRIM(trigname), 'trigger', '' FROM systriggers WHERE owner = {s}",
        ],
        code: &[
            ("procedure", "SELECT b.data FROM sysprocbody b JOIN sysprocedures p ON p.procid = b.procid WHERE p.owner = {s} AND p.procname = {n} AND b.datakey = 'T' ORDER BY b.seqno"),
            ("function", "SELECT b.data FROM sysprocbody b JOIN sysprocedures p ON p.procid = b.procid WHERE p.owner = {s} AND p.procname = {n} AND b.datakey = 'T' ORDER BY b.seqno"),
            ("trigger", "SELECT b.data FROM systrigbody b JOIN systriggers t ON t.trigid = b.trigid WHERE t.owner = {s} AND t.trigname = {n} AND b.datakey IN ('D', 'A') ORDER BY b.datakey DESC, b.seqno"),
            ("view", "SELECT v.viewtext FROM sysviews v JOIN systables t ON t.tabid = v.tabid WHERE t.owner = {s} AND t.tabname = {n} ORDER BY v.seqno"),
        ],
    },
    Extras {
        drivers: &["hana"],
        list: &[
            "SELECT sequence_name, 'sequence', NULL FROM sys.sequences WHERE schema_name = {s}",
            "SELECT trigger_name, 'trigger', subject_table_name FROM sys.triggers WHERE schema_name = {s}",
        ],
        code: &[
            ("procedure", "SELECT definition FROM sys.procedures WHERE schema_name = {s} AND procedure_name = {n}"),
            ("function", "SELECT definition FROM sys.functions WHERE schema_name = {s} AND function_name = {n}"),
            ("trigger", "SELECT definition FROM sys.triggers WHERE schema_name = {s} AND trigger_name = {n}"),
            ("view", "SELECT definition FROM sys.views WHERE schema_name = {s} AND view_name = {n}"),
            ("sequence", "SELECT 'START WITH ' || start_number || ' INCREMENT BY ' || increment_by FROM sys.sequences WHERE schema_name = {s} AND sequence_name = {n}"),
        ],
    },
    Extras {
        drivers: &["snowflake"],
        list: &["SELECT sequence_name, 'sequence', comment FROM information_schema.sequences WHERE sequence_schema = {s}"],
        code: &[
            ("view", "SELECT GET_DDL('VIEW', '\"' || {s} || '\".\"' || {n} || '\"')"),
            ("sequence", "SELECT GET_DDL('SEQUENCE', '\"' || {s} || '\".\"' || {n} || '\"')"),
            ("function", "SELECT function_definition FROM information_schema.functions WHERE function_schema = {s} AND function_name = {n}"),
            ("procedure", "SELECT procedure_definition FROM information_schema.procedures WHERE procedure_schema = {s} AND procedure_name = {n}"),
        ],
    },
    Extras {
        drivers: &["vertica"],
        list: &["SELECT sequence_name, 'sequence', NULL FROM v_catalog.sequences WHERE sequence_schema = {s} AND identity_table_name IS NULL"],
        code: &[
            ("view", "SELECT EXPORT_OBJECTS('', {s} || '.' || {n})"),
            ("sequence", "SELECT EXPORT_OBJECTS('', {s} || '.' || {n})"),
            ("function", "SELECT function_definition FROM v_catalog.user_functions WHERE schema_name = {s} AND function_name = {n}"),
        ],
    },
    Extras {
        drivers: &["exasol"],
        list: &["SELECT script_name, 'procedure', script_comment FROM exa_all_scripts WHERE script_schema = {s}",
            "SELECT function_name, 'function', function_comment FROM exa_all_functions WHERE function_schema = {s}"],
        code: &[
            ("procedure", "SELECT script_text FROM exa_all_scripts WHERE script_schema = {s} AND script_name = {n}"),
            ("function", "SELECT function_text FROM exa_all_functions WHERE function_schema = {s} AND function_name = {n}"),
            ("view", "SELECT view_text FROM exa_all_views WHERE view_schema = {s} AND view_name = {n}"),
        ],
    },
    Extras {
        drivers: &["teradata"],
        list: &["SELECT TRIM(tablename), CASE tablekind WHEN 'P' THEN 'procedure' WHEN 'G' THEN 'trigger' ELSE 'function' END, commentstring FROM dbc.tablesv WHERE databasename = {s} AND tablekind IN ('P', 'G', 'F')"],
        code: &[
            ("view", "SELECT requesttext FROM dbc.tablesv WHERE databasename = {s} AND tablename = {n}"),
            ("trigger", "SELECT requesttext FROM dbc.tablesv WHERE databasename = {s} AND tablename = {n}"),
        ],
    },
    Extras {
        drivers: &["cubrid"],
        list: &["SELECT trigger_name, 'trigger', target_class_name FROM db_trigger",
            "SELECT name, 'sequence', NULL FROM db_serial WHERE class_name IS NULL"],
        code: &[
            ("view", "SELECT vclass_def FROM db_vclass WHERE vclass_name = {n}"),
            ("sequence", "SELECT CONCAT('START WITH ', start_val, ' INCREMENT BY ', increment_val) FROM db_serial WHERE name = {n}"),
        ],
    },
    Extras {
        drivers: &["sybase"],
        list: &[],
        code: &[
            ("view", "SELECT c.text FROM syscomments c JOIN sysobjects o ON o.id = c.id WHERE o.name = {n} ORDER BY c.number, c.colid"),
            ("procedure", "SELECT c.text FROM syscomments c JOIN sysobjects o ON o.id = c.id WHERE o.name = {n} ORDER BY c.number, c.colid"),
            ("trigger", "SELECT c.text FROM syscomments c JOIN sysobjects o ON o.id = c.id WHERE o.name = {n} ORDER BY c.number, c.colid"),
        ],
    },
];

fn page(p: &Pool) -> Option<&'static Extras> {
    BOOK.iter().find(|e| e.drivers.contains(&p.product()))
}

fn fill(p: &Pool, sql: &str, schema: &str, name: &str) -> String {
    let owner = place_parts(schema).pop().unwrap_or_default();
    // The name goes last: it may have braces of its own.
    sql.replace("{s}", &string_literal(&owner, p.dialect()))
        .replace("{n}", &string_literal(name, p.dialect()))
}

/// Name, kind and comment of what the driver left out.
pub async fn list(p: &Pool, schema: &str) -> Vec<(String, String, Option<String>)> {
    let mut out = vec![];
    for sql in page(p).map(|e| e.list).unwrap_or_default() {
        for r in p.rows(&fill(p, sql, schema, "")).await.unwrap_or_default() {
            let at = |i: usize| super::text(r.get(i).unwrap_or(&Value::Null)).unwrap_or_default();
            let comment = Some(at(2)).filter(|c| !c.trim().is_empty());
            out.push((at(0), at(1).trim().to_string(), comment));
        }
    }
    out
}

/// The code of an object, with its `CREATE`.
pub async fn code(p: &Pool, schema: &str, name: &str, kind: &str) -> Option<String> {
    let (_, sql) = page(p)?.code.iter().find(|(k, _)| *k == kind)?;
    let rows = p.rows(&fill(p, sql, schema, name)).await.ok()?;
    let whole: String = rows
        .iter()
        .flatten()
        .filter_map(super::text)
        .collect::<Vec<_>>()
        .concat();
    let body = whole.trim();
    if body.is_empty() {
        return None;
    }
    let upper = body.to_ascii_uppercase();
    if ["CREATE", "ALTER", "REPLACE"]
        .iter()
        .any(|w| upper.starts_with(w))
    {
        return Some(if body.ends_with(';') {
            body.into()
        } else {
            format!("{body};")
        });
    }
    let full = qualified(schema, name, p.dialect());
    Some(match kind {
        "sequence" => format!("CREATE SEQUENCE {full} {body};"),
        "view" => format!("CREATE VIEW {full} AS\n{};", body.trim_end_matches(';')),
        // Only the body is kept; the parameters are elsewhere.
        _ => format!(
            "{}\n{body}",
            crate::trf!(
                "-- O banco guarda só o corpo de {name}.",
                "-- The database keeps only the body of {name}."
            )
        ),
    })
}
