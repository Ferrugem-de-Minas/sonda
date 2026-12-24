//! What the server panel asks the databases reached through JDBC. Every query
//! answers with the same three columns: what it is about (`metric`, `size`,
//! `setting`, `uptime` or `max`), its name and its value.

use crate::application::ports::{Database, DatabaseSession};
use crate::application::rows::text;
use crate::application::server_stats::{metric, num, NamedSize, ServerStats};
use crate::i18n::tr;

const BOOK: &[(&[&str], &[&str])] = &[
    (
        &["oracle"],
        &[
            "SELECT 'uptime', 'up', ROUND((SYSDATE - startup_time) * 86400) FROM v$instance",
            "SELECT 'max', 'sessions', TO_NUMBER(value) FROM v$parameter WHERE name = 'sessions'",
            "SELECT 'metric', 'connections', COUNT(*) FROM v$session WHERE type = 'USER' \
             UNION ALL SELECT 'metric', 'active', COUNT(*) FROM v$session WHERE type = 'USER' AND status = 'ACTIVE' \
             UNION ALL SELECT 'metric', 'waiting_locks', COUNT(*) FROM v$session WHERE blocking_session IS NOT NULL",
            "SELECT 'metric', DECODE(name, 'user commits', 'commits', 'user rollbacks', 'rollbacks', 'execute count', 'queries', 'physical reads', 'disk_reads', 'redo size', 'log_written'), value \
             FROM v$sysstat WHERE name IN ('user commits', 'user rollbacks', 'execute count', 'physical reads', 'redo size') \
             UNION ALL SELECT 'metric', 'cache_miss', value FROM v$sysstat WHERE name = 'physical reads cache' \
             UNION ALL SELECT 'metric', 'cache_hit', SUM(CASE WHEN name = 'physical reads cache' THEN -value ELSE value END) FROM v$sysstat WHERE name IN ('session logical reads', 'physical reads cache')",
            "SELECT 'metric', 'memory', (SELECT SUM(value) FROM v$sga) + (SELECT value FROM v$pgastat WHERE name = 'total PGA allocated') FROM dual",
            "SELECT 'size', tablespace_name, SUM(bytes) FROM dba_data_files GROUP BY tablespace_name ORDER BY 3 DESC",
            "SELECT 'setting', name, value FROM v$parameter WHERE value IS NOT NULL ORDER BY name",
        ],
    ),
    (
        &["sqlserver"],
        &[
            "SELECT 'uptime', 'up', CAST(DATEDIFF(SECOND, sqlserver_start_time, GETDATE()) AS float) FROM sys.dm_os_sys_info",
            "SELECT 'max', 'connections', CAST(@@MAX_CONNECTIONS AS float)",
            "SELECT 'metric', 'connections', CAST(COUNT(*) AS float) FROM sys.dm_exec_sessions WHERE is_user_process = 1 \
             UNION ALL SELECT 'metric', 'active', CAST(COUNT(*) AS float) FROM sys.dm_exec_requests r JOIN sys.dm_exec_sessions s ON s.session_id = r.session_id WHERE s.is_user_process = 1 \
             UNION ALL SELECT 'metric', 'waiting_locks', CAST(COUNT(*) AS float) FROM sys.dm_exec_requests WHERE blocking_session_id > 0 \
             UNION ALL SELECT 'metric', 'memory', CAST(physical_memory_in_use_kb AS float) * 1024 FROM sys.dm_os_process_memory",
            "SELECT 'metric', CASE RTRIM(counter_name) WHEN 'Batch Requests/sec' THEN 'queries' WHEN 'Transactions/sec' THEN 'transactions' WHEN 'Page reads/sec' THEN 'disk_reads' WHEN 'Page writes/sec' THEN 'disk_writes' ELSE 'deadlocks' END, CAST(cntr_value AS float) \
             FROM sys.dm_os_performance_counters WHERE RTRIM(counter_name) IN ('Batch Requests/sec', 'Page reads/sec', 'Page writes/sec') \
             OR (RTRIM(counter_name) IN ('Transactions/sec', 'Number of Deadlocks/sec') AND RTRIM(instance_name) = '_Total' AND object_name NOT LIKE '%XTP%')",
            "SELECT 'size', DB_NAME(database_id), SUM(CAST(size AS float)) * 8192 FROM sys.master_files GROUP BY database_id ORDER BY 3 DESC",
            "SELECT 'setting', name, CAST(value_in_use AS nvarchar(200)) FROM sys.configurations ORDER BY name",
        ],
    ),
    (
        &["yugabyte", "opengauss", "kingbase"],
        &[
            "SELECT 'uptime', 'up', EXTRACT(EPOCH FROM now() - pg_postmaster_start_time())",
            "SELECT 'max', 'connections', current_setting('max_connections')::float8",
            "SELECT 'metric', 'connections', count(*)::float8 FROM pg_stat_activity UNION ALL SELECT 'metric', 'active', count(*)::float8 FROM pg_stat_activity WHERE state = 'active'",
            "SELECT 'metric', 'commits', sum(xact_commit)::float8 FROM pg_stat_database UNION ALL SELECT 'metric', 'rollbacks', sum(xact_rollback)::float8 FROM pg_stat_database \
             UNION ALL SELECT 'metric', 'cache_hit', sum(blks_hit)::float8 FROM pg_stat_database UNION ALL SELECT 'metric', 'cache_miss', sum(blks_read)::float8 FROM pg_stat_database",
            "SELECT 'size', datname, pg_database_size(oid)::float8 FROM pg_database WHERE NOT datistemplate ORDER BY 3 DESC",
            "SELECT 'setting', name, setting FROM pg_settings ORDER BY name",
        ],
    ),
    (
        &["redshift"],
        &[
            "SELECT 'metric', 'connections', COUNT(*) FROM stv_sessions UNION ALL SELECT 'metric', 'active', COUNT(*) FROM stv_inflight",
            "SELECT 'size', \"schema\" || '.' || \"table\", size * 1048576 FROM svv_table_info ORDER BY size DESC LIMIT 50",
            "SELECT 'setting', name, setting FROM pg_settings ORDER BY name",
        ],
    ),
    (
        &["h2", "h2-server"],
        &[
            "SELECT 'metric', 'connections', COUNT(*) FROM information_schema.sessions UNION ALL SELECT 'metric', 'active', COUNT(*) FROM information_schema.sessions WHERE executing_statement IS NOT NULL \
             UNION ALL SELECT 'metric', 'waiting_locks', COUNT(*) FROM information_schema.sessions WHERE blocker_id IS NOT NULL",
            "SELECT 'metric', 'memory', MEMORY_USED() * 1024",
            "SELECT 'size', table_schema || '.' || table_name, DISK_SPACE_USED('\"' || REPLACE(table_schema, '\"', '\"\"') || '\".\"' || REPLACE(table_name, '\"', '\"\"') || '\"') FROM information_schema.tables WHERE table_type = 'BASE TABLE' AND table_schema <> 'INFORMATION_SCHEMA' ORDER BY 3 DESC LIMIT 50",
            "SELECT 'setting', setting_name, setting_value FROM information_schema.settings ORDER BY setting_name",
        ],
    ),
    (
        &["hsqldb"],
        &[
            "SELECT 'metric', 'connections', COUNT(*) FROM information_schema.system_sessions UNION ALL SELECT 'metric', 'waiting_locks', COUNT(*) FROM information_schema.system_sessions WHERE this_waiting_for <> ''",
            "SELECT 'setting', property_name, property_value FROM information_schema.system_properties ORDER BY property_name",
        ],
    ),
    (
        &["derby", "derby-server"],
        &[
            "SELECT 'metric', 'transactions_open', COUNT(*) FROM syscs_diag.transaction_table WHERE type = 'UserTransaction'",
            "SELECT 'metric', 'waiting_locks', COUNT(*) FROM syscs_diag.lock_table WHERE state = 'WAIT'",
            "SELECT 'size', t.tablename, SUM(v.numallocatedpages * v.pagesize) FROM sys.systables t, TABLE (syscs_diag.space_table(t.tablename)) v WHERE t.tabletype = 'T' GROUP BY t.tablename",
        ],
    ),
    (
        &["duckdb"],
        &[
            "SELECT 'metric', 'memory', SUM(memory_usage_bytes) FROM duckdb_memory()",
            "SELECT 'metric', 'file_size', block_size * total_blocks FROM pragma_database_size()",
            "SELECT 'setting', name, value FROM duckdb_settings() ORDER BY name",
        ],
    ),
    (
        &["firebird"],
        &[
            "SELECT 'metric', 'connections', COUNT(*) FROM mon$attachments WHERE mon$system_flag = 0 UNION ALL SELECT 'metric', 'active', COUNT(*) FROM mon$attachments WHERE mon$system_flag = 0 AND mon$state = 1 \
             UNION ALL SELECT 'metric', 'memory', mon$memory_used FROM mon$memory_usage WHERE mon$stat_group = 0",
            "SELECT 'metric', 'cache_hit', mon$page_fetches - mon$page_reads FROM mon$io_stats WHERE mon$stat_group = 0 UNION ALL SELECT 'metric', 'cache_miss', mon$page_reads FROM mon$io_stats WHERE mon$stat_group = 0 \
             UNION ALL SELECT 'metric', 'disk_writes', mon$page_writes FROM mon$io_stats WHERE mon$stat_group = 0",
            "SELECT 'metric', 'file_size', CAST(mon$pages AS DOUBLE PRECISION) * mon$page_size FROM mon$database",
            "SELECT 'setting', rdb$config_name, rdb$config_value FROM rdb$config ORDER BY rdb$config_name",
        ],
    ),
    (
        &["db2"],
        &[
            "SELECT 'uptime', 'up', TIMESTAMPDIFF(2, CHAR(CURRENT TIMESTAMP - db2start_time)) FROM TABLE(MON_GET_INSTANCE(-1)) FETCH FIRST 1 ROW ONLY",
            "SELECT 'metric', 'connections', SUM(appls_cur_cons) FROM TABLE(MON_GET_DATABASE(-1)) UNION ALL SELECT 'metric', 'active', SUM(appls_in_db2) FROM TABLE(MON_GET_DATABASE(-1)) \
             UNION ALL SELECT 'metric', 'waiting_locks', SUM(num_locks_waiting) FROM TABLE(MON_GET_DATABASE(-1)) UNION ALL SELECT 'metric', 'commits', SUM(total_app_commits) FROM TABLE(MON_GET_DATABASE(-1)) \
             UNION ALL SELECT 'metric', 'rollbacks', SUM(total_app_rollbacks) FROM TABLE(MON_GET_DATABASE(-1)) UNION ALL SELECT 'metric', 'deadlocks', SUM(deadlocks) FROM TABLE(MON_GET_DATABASE(-1))",
            "SELECT 'size', tbsp_name, SUM(BIGINT(tbsp_total_pages) * tbsp_page_size) FROM TABLE(MON_GET_TABLESPACE('', -1)) GROUP BY tbsp_name ORDER BY 3 DESC",
            "SELECT 'setting', name, value FROM sysibmadm.dbcfg ORDER BY name",
        ],
    ),
    (
        &["hana"],
        &[
            "SELECT 'uptime', 'up', SECONDS_BETWEEN(MIN(start_time), CURRENT_TIMESTAMP) FROM m_database",
            "SELECT 'metric', 'connections', COUNT(*) FROM m_connections WHERE connection_id > 0 UNION ALL SELECT 'metric', 'active', COUNT(*) FROM m_connections WHERE connection_status = 'RUNNING' \
             UNION ALL SELECT 'metric', 'waiting_locks', COUNT(*) FROM m_blocked_transactions UNION ALL SELECT 'metric', 'memory', SUM(total_memory_used_size) FROM m_service_memory",
            "SELECT 'size', schema_name, SUM(memory_size_in_total) FROM m_cs_tables GROUP BY schema_name ORDER BY 3 DESC LIMIT 50",
            "SELECT 'setting', section || '.' || key, value FROM m_inifile_contents WHERE layer_name <> 'DEFAULT' ORDER BY 2",
        ],
    ),
    (
        &["vertica"],
        &[
            "SELECT 'metric', 'connections', COUNT(*) FROM v_monitor.sessions UNION ALL SELECT 'metric', 'active', COUNT(*) FROM v_monitor.sessions WHERE current_statement <> ''",
            "SELECT 'size', anchor_table_schema || '.' || anchor_table_name, SUM(used_bytes) FROM v_monitor.projection_storage GROUP BY 1, 2 ORDER BY 3 DESC LIMIT 50",
            "SELECT 'setting', parameter_name, MAX(current_value) FROM v_monitor.configuration_parameters GROUP BY parameter_name ORDER BY 2",
        ],
    ),
    (
        &["exasol"],
        &[
            "SELECT 'metric', 'connections', COUNT(*) FROM exa_dba_sessions UNION ALL SELECT 'metric', 'active', COUNT(*) FROM exa_dba_sessions WHERE status <> 'IDLE'",
            "SELECT 'size', object_name, mem_object_size FROM exa_dba_object_sizes WHERE object_type = 'SCHEMA' ORDER BY 3 DESC",
            "SELECT 'setting', parameter_name, system_value FROM exa_parameters ORDER BY parameter_name",
        ],
    ),
    (
        &["snowflake"],
        &[
            "SELECT 'size', table_schema || '.' || table_name, bytes FROM information_schema.tables WHERE bytes IS NOT NULL ORDER BY bytes DESC LIMIT 50",
        ],
    ),
    (
        &["trino", "presto"],
        &[
            "SELECT 'metric', 'active', COUNT(*) FROM system.runtime.queries WHERE state = 'RUNNING' UNION ALL SELECT 'metric', 'nodes', COUNT(*) FROM system.runtime.nodes WHERE state = 'active'",
        ],
    ),
];

/// Label, unit and whether it only grows.
fn about(key: &str) -> (&'static str, &'static str, bool) {
    match key {
        "connections" => (tr("Conexões", "Connections"), "count", false),
        "active" => (tr("Executando agora", "Running now"), "count", false),
        "waiting_locks" => (tr("Esperando trava", "Waiting for a lock"), "count", false),
        "memory" => (tr("Memória em uso", "Memory in use"), "bytes", false),
        "file_size" => (tr("Tamanho do arquivo", "File size"), "bytes", false),
        "transactions_open" => (
            tr("Transações abertas", "Open transactions"),
            "count",
            false,
        ),
        "nodes" => (tr("Nós ativos", "Active nodes"), "count", false),
        "commits" => (
            tr("Transações confirmadas", "Committed transactions"),
            "count",
            true,
        ),
        "rollbacks" => (
            tr("Transações desfeitas", "Undone transactions"),
            "count",
            true,
        ),
        "transactions" => (tr("Transações", "Transactions"), "count", true),
        "queries" => (tr("Comandos", "Statements"), "count", true),
        "disk_reads" => (
            tr("Blocos lidos do disco", "Blocks read from disk"),
            "count",
            true,
        ),
        "disk_writes" => (
            tr("Blocos gravados no disco", "Blocks written to disk"),
            "count",
            true,
        ),
        "log_written" => (tr("Log gravado", "Log written"), "bytes", true),
        "deadlocks" => (
            tr("Travas cruzadas (deadlocks)", "Deadlocks"),
            "count",
            true,
        ),
        "cache_hit" => (tr("Lidos do cache", "Read from the cache"), "count", true),
        "cache_miss" => (tr("Lidos do disco", "Read from disk"), "count", true),
        _ => ("", "count", false),
    }
}

/// The ones that a live reading leaves out: sizes and settings.
fn is_slow(sql: &str) -> bool {
    sql.starts_with("SELECT 'size'") || sql.starts_with("SELECT 'setting'")
}

pub async fn read(
    pool: &dyn Database,
    conn: &mut Box<dyn DatabaseSession>,
    st: &mut ServerStats,
    live: bool,
) {
    let product = pool.product();
    let Some((_, queries)) = BOOK.iter().find(|(ids, _)| ids.contains(&product)) else {
        return;
    };
    for sql in queries.iter().filter(|q| !(live && is_slow(q))) {
        let list = match conn.fetch(sql, 5000).await {
            Ok(list) => list,
            Err(e) => {
                st.notes.push(crate::trf!(
                    "Uma parte do painel não pôde ser lida: {}",
                    "A part of the panel couldn't be read: {}",
                    e.message
                ));
                continue;
            }
        };
        for r in &list {
            // Constants in a UNION may come padded with spaces.
            let (name, value) = (text(r.get(1)).trim().to_string(), num(r.get(2)));
            match (text(r.first()).trim(), value) {
                ("uptime", v) => st.uptime_secs = v,
                ("max", v) => st.max_connections = v.filter(|v| *v > 0.0),
                ("size", Some(bytes)) => st.sizes.push(NamedSize { name, bytes }),
                ("metric", Some(v)) => {
                    let (label, unit, counter) = about(&name);
                    st.metrics.push(metric(&name, label, v, unit, counter));
                }
                ("setting", _) => st.settings.push((name, text(r.get(2)))),
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A live reading may only miss what hardly changes.
    #[test]
    fn slow_queries_bring_no_metric() {
        for (ids, queries) in BOOK {
            for q in *queries {
                let slow = q.contains("'size',") || q.contains("SELECT 'setting',");
                assert_eq!(is_slow(q), slow, "{ids:?}: {q}");
                assert!(!(slow && q.contains("'metric',")), "{ids:?}: {q}");
            }
        }
    }

    /// Every name the queries give a metric has a label.
    #[test]
    fn every_metric_has_a_label() {
        for (ids, queries) in BOOK {
            for q in *queries {
                for part in q.split("SELECT 'metric', '").skip(1) {
                    let key = part.split('\'').next().unwrap();
                    assert!(!about(key).0.is_empty(), "{ids:?}: {key}");
                }
            }
        }
    }
}
