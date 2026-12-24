//! The numbers the server panel shows.

use anyhow::{anyhow, Result};
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

use crate::application::ports::{Database, Session};
use crate::application::rows::{self, text};
use crate::application::server_facts;
use crate::domain::sql::split::Dialect;

// ================================================================= server panel

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct Metric {
    pub key: String,
    pub label: String,
    pub value: f64,
    /// count | bytes | seconds
    pub unit: String,
    /// The value only grows; the panel shows how fast.
    pub counter: bool,
}

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct NamedSize {
    pub name: String,
    pub bytes: f64,
}

#[derive(Debug, Clone, Default, Serialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ServerStats {
    pub version: String,
    pub uptime_secs: Option<f64>,
    pub max_connections: Option<f64>,
    pub metrics: Vec<Metric>,
    pub sizes: Vec<NamedSize>,
    pub settings: Vec<(String, String)>,
    /// What this account could not read, in plain words.
    pub notes: Vec<String>,
}

pub fn num(v: Option<&Value>) -> Option<f64> {
    match v? {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        _ => None,
    }
}

pub fn metric(key: &str, label: &str, value: f64, unit: &str, counter: bool) -> Metric {
    Metric {
        key: key.into(),
        label: label.into(),
        value,
        unit: unit.into(),
        counter,
    }
}

/// Says in the statement itself that it is ours, so that whoever looks at the
/// server's own list of queries knows where it comes from. Inside it, because
/// servers drop a comment at the beginning.
fn signed(sql: &str) -> String {
    sql.replacen(' ', " /* Sonda */ ", 1)
}

/// What a live reading leaves out.
async fn slow(live: bool, conn: &mut Session, sql: &str) -> Vec<Vec<Value>> {
    if live {
        return Vec::new();
    }
    rows(conn, sql).await
}

async fn rows(conn: &mut Session, sql: &str) -> Vec<Vec<Value>> {
    rows::rows(conn, &signed(sql)).await
}

/// One reading; the panel calls it every few seconds and works out rates.
/// `live` leaves out the sizes and the settings: they hardly change, and
/// adding up the sizes makes a big server work.
pub async fn server_stats(pool: &dyn Database, live: bool) -> Result<ServerStats> {
    let d = pool.dialect();
    let mut conn = pool.acquire().await?;
    let mut st = ServerStats::default();
    match d {
        Dialect::Postgres => {
            let r = rows(
                &mut conn,
                "SELECT current_setting('server_version'),
                        EXTRACT(EPOCH FROM now() - pg_postmaster_start_time())::float8,
                        current_setting('max_connections')::float8,
                        (SELECT count(*) FROM pg_stat_activity WHERE backend_type = 'client backend')::float8,
                        (SELECT count(*) FROM pg_stat_activity WHERE backend_type = 'client backend' AND state = 'active')::float8,
                        (SELECT count(*) FROM pg_stat_activity WHERE state LIKE 'idle in transaction%')::float8,
                        (SELECT count(*) FROM pg_locks WHERE NOT granted)::float8",
            )
            .await;
            let r = r.first().ok_or_else(|| {
                anyhow!(
                    "{}",
                    crate::trf!(
                        "O servidor não respondeu à leitura do painel.",
                        "The server didn't respond to the dashboard reading."
                    )
                )
            })?;
            st.version = format!("PostgreSQL {}", text(r.first()));
            st.uptime_secs = num(r.get(1));
            st.max_connections = num(r.get(2));
            st.metrics.push(metric(
                "connections",
                crate::i18n::tr("Conexões", "Connections"),
                num(r.get(3)).unwrap_or(0.0),
                "count",
                false,
            ));
            st.metrics.push(metric(
                "active",
                crate::i18n::tr("Executando agora", "Running now"),
                num(r.get(4)).unwrap_or(0.0),
                "count",
                false,
            ));
            st.metrics.push(metric(
                "idle_tx",
                crate::i18n::tr("Paradas em transação", "Idle in transaction"),
                num(r.get(5)).unwrap_or(0.0),
                "count",
                false,
            ));
            st.metrics.push(metric(
                "waiting_locks",
                crate::i18n::tr("Esperando trava", "Waiting for a lock"),
                num(r.get(6)).unwrap_or(0.0),
                "count",
                false,
            ));
            let s = rows(
                &mut conn,
                "SELECT sum(xact_commit)::float8, sum(xact_rollback)::float8, sum(blks_hit)::float8, sum(blks_read)::float8,
                        sum(tup_returned + tup_fetched)::float8, sum(tup_inserted)::float8, sum(tup_updated)::float8,
                        sum(tup_deleted)::float8, sum(deadlocks)::float8, sum(temp_bytes)::float8
                 FROM pg_stat_database",
            )
            .await;
            if let Some(r) = s.first() {
                let names = [
                    ("commits", crate::i18n::tr("Confirmações", "Commits")),
                    ("rollbacks", crate::i18n::tr("Desfeitas", "Rollbacks")),
                    (
                        "cache_hit",
                        crate::i18n::tr("Leituras do cache", "Cache reads"),
                    ),
                    (
                        "cache_miss",
                        crate::i18n::tr("Leituras do disco", "Disk reads"),
                    ),
                    ("rows_read", crate::i18n::tr("Linhas lidas", "Rows read")),
                    (
                        "rows_inserted",
                        crate::i18n::tr("Linhas inseridas", "Rows inserted"),
                    ),
                    (
                        "rows_updated",
                        crate::i18n::tr("Linhas alteradas", "Rows updated"),
                    ),
                    (
                        "rows_deleted",
                        crate::i18n::tr("Linhas apagadas", "Rows deleted"),
                    ),
                    (
                        "deadlocks",
                        crate::i18n::tr("Impasses de trava", "Deadlocks"),
                    ),
                    (
                        "temp_bytes",
                        crate::i18n::tr("Arquivos temporários", "Temporary files"),
                    ),
                ];
                for (i, (k, l)) in names.iter().enumerate() {
                    let unit = if *k == "temp_bytes" { "bytes" } else { "count" };
                    st.metrics
                        .push(metric(k, l, num(r.get(i)).unwrap_or(0.0), unit, true));
                }
            }
            for r in slow(
                live,
                &mut conn,
                "SELECT datname::text, pg_database_size(oid)::float8 FROM pg_database
                 WHERE NOT datistemplate AND has_database_privilege(oid, 'CONNECT') ORDER BY 2 DESC LIMIT 12",
            )
            .await
            {
                st.sizes.push(NamedSize { name: text(r.first()), bytes: num(r.get(1)).unwrap_or(0.0) });
            }
            for r in slow(
                live,
                &mut conn,
                "SELECT name, setting || COALESCE(' ' || unit, '') FROM pg_settings
                 WHERE name IN ('shared_buffers', 'work_mem', 'maintenance_work_mem', 'effective_cache_size',
                                'max_connections', 'TimeZone', 'statement_timeout', 'wal_level', 'server_encoding')
                 ORDER BY name",
            )
            .await
            {
                st.settings.push((text(r.first()), pg_setting(&text(r.get(1)))));
            }
        }
        Dialect::Mysql => {
            let r = rows(&mut conn, "SELECT VERSION(), @@max_connections").await;
            if let Some(r) = r.first() {
                st.version = format!("MySQL {}", text(r.first()));
                st.max_connections = num(r.get(1));
            }
            let status = rows(&mut conn, "SHOW GLOBAL STATUS").await;
            let get = |k: &str| {
                status
                    .iter()
                    .find(|r| text(r.first()).eq_ignore_ascii_case(k))
                    .and_then(|r| num(r.get(1)))
            };
            st.uptime_secs = get("Uptime");
            let gauges = [
                (
                    "connections",
                    "Threads_connected",
                    crate::i18n::tr("Conexões", "Connections"),
                ),
                (
                    "active",
                    "Threads_running",
                    crate::i18n::tr("Executando agora", "Running now"),
                ),
                (
                    "waiting_locks",
                    "Innodb_row_lock_current_waits",
                    crate::i18n::tr("Esperando trava", "Waiting for a lock"),
                ),
            ];
            for (k, v, l) in gauges {
                if let Some(x) = get(v) {
                    st.metrics.push(metric(k, l, x, "count", false));
                }
            }
            let counters = [
                (
                    "queries",
                    "Questions",
                    crate::i18n::tr("Consultas", "Queries"),
                    "count",
                ),
                (
                    "commits",
                    "Com_commit",
                    crate::i18n::tr("Confirmações", "Commits"),
                    "count",
                ),
                (
                    "rollbacks",
                    "Com_rollback",
                    crate::i18n::tr("Desfeitas", "Rollbacks"),
                    "count",
                ),
                (
                    "rows_read",
                    "Innodb_rows_read",
                    crate::i18n::tr("Linhas lidas", "Rows read"),
                    "count",
                ),
                (
                    "rows_inserted",
                    "Innodb_rows_inserted",
                    crate::i18n::tr("Linhas inseridas", "Rows inserted"),
                    "count",
                ),
                (
                    "rows_updated",
                    "Innodb_rows_updated",
                    crate::i18n::tr("Linhas alteradas", "Rows updated"),
                    "count",
                ),
                (
                    "rows_deleted",
                    "Innodb_rows_deleted",
                    crate::i18n::tr("Linhas apagadas", "Rows deleted"),
                    "count",
                ),
                (
                    "cache_hit",
                    "Innodb_buffer_pool_read_requests",
                    crate::i18n::tr("Leituras do cache", "Cache reads"),
                    "count",
                ),
                (
                    "cache_miss",
                    "Innodb_buffer_pool_reads",
                    crate::i18n::tr("Leituras do disco", "Disk reads"),
                    "count",
                ),
                (
                    "net_in",
                    "Bytes_received",
                    crate::i18n::tr("Rede recebida", "Network received"),
                    "bytes",
                ),
                (
                    "net_out",
                    "Bytes_sent",
                    crate::i18n::tr("Rede enviada", "Network sent"),
                    "bytes",
                ),
                (
                    "slow",
                    "Slow_queries",
                    crate::i18n::tr("Consultas lentas", "Slow queries"),
                    "count",
                ),
                (
                    "deadlocks",
                    "Innodb_deadlocks",
                    crate::i18n::tr("Impasses de trava", "Deadlocks"),
                    "count",
                ),
            ];
            for (k, v, l, u) in counters {
                if let Some(x) = get(v) {
                    st.metrics.push(metric(k, l, x, u, true));
                }
            }
            if status.is_empty() {
                st.notes.push(
                    crate::i18n::tr(
                        "Esta conta não pode ler os contadores do servidor.",
                        "This account can't read the server counters.",
                    )
                    .into(),
                );
            }
            for r in slow(
                live,
                &mut conn,
                "SELECT TABLE_SCHEMA, SUM(DATA_LENGTH + INDEX_LENGTH) FROM information_schema.TABLES
                 WHERE TABLE_SCHEMA NOT IN ('mysql', 'sys', 'performance_schema', 'information_schema')
                 GROUP BY TABLE_SCHEMA ORDER BY 2 DESC LIMIT 12",
            )
            .await
            {
                st.sizes.push(NamedSize { name: text(r.first()), bytes: num(r.get(1)).unwrap_or(0.0) });
            }
            for r in slow(
                live,
                &mut conn,
                "SELECT 'innodb_buffer_pool_size', @@innodb_buffer_pool_size UNION ALL
                 SELECT 'max_connections', @@max_connections UNION ALL
                 SELECT 'time_zone', @@time_zone UNION ALL
                 SELECT 'character_set_server', @@character_set_server UNION ALL
                 SELECT 'sql_mode', @@sql_mode UNION ALL
                 SELECT 'log_bin', @@log_bin UNION ALL
                 SELECT 'long_query_time', @@long_query_time",
            )
            .await
            {
                let k = text(r.first());
                let v = text(r.get(1));
                let v = if k == "innodb_buffer_pool_size" {
                    v.parse::<f64>().map(human_bytes).unwrap_or(v)
                } else {
                    v
                };
                st.settings.push((k, v));
            }
        }
        Dialect::Clickhouse => {
            let r = rows(&mut conn, "SELECT version(), uptime()").await;
            if let Some(r) = r.first() {
                st.version = format!("ClickHouse {}", text(r.first()));
                st.uptime_secs = num(r.get(1));
            }
            let gauges = rows(
                &mut conn,
                "SELECT metric, value FROM system.metrics
                 WHERE metric IN ('Query', 'TCPConnection', 'HTTPConnection', 'MemoryTracking', 'Merge', 'PartMutation')",
            )
            .await;
            let g = |k: &str| {
                gauges
                    .iter()
                    .find(|r| text(r.first()) == k)
                    .and_then(|r| num(r.get(1)))
            };
            let conns = g("TCPConnection").unwrap_or(0.0) + g("HTTPConnection").unwrap_or(0.0);
            st.metrics.push(metric(
                "connections",
                crate::i18n::tr("Conexões", "Connections"),
                conns,
                "count",
                false,
            ));
            st.metrics.push(metric(
                "active",
                crate::i18n::tr("Consultas rodando", "Queries running"),
                g("Query").unwrap_or(0.0),
                "count",
                false,
            ));
            if let Some(m) = g("MemoryTracking") {
                st.metrics.push(metric(
                    "memory",
                    crate::i18n::tr("Memória em uso", "Memory in use"),
                    m,
                    "bytes",
                    false,
                ));
            }
            st.metrics.push(metric(
                "merges",
                crate::i18n::tr("Fusões de partes", "Part merges"),
                g("Merge").unwrap_or(0.0),
                "count",
                false,
            ));
            st.metrics.push(metric(
                "mutations",
                crate::i18n::tr("Alterações em andamento", "Mutations in progress"),
                g("PartMutation").unwrap_or(0.0),
                "count",
                false,
            ));
            let events = rows(
                &mut conn,
                "SELECT event, value FROM system.events
                 WHERE event IN ('Query', 'SelectQuery', 'InsertQuery', 'FailedQuery', 'InsertedRows',
                                 'SelectedRows', 'NetworkReceiveBytes', 'NetworkSendBytes',
                                 'MarkCacheHits', 'MarkCacheMisses', 'ReadCompressedBytes')",
            )
            .await;
            let e = |k: &str| {
                events
                    .iter()
                    .find(|r| text(r.first()) == k)
                    .and_then(|r| num(r.get(1)))
            };
            let counters = [
                (
                    "queries",
                    "Query",
                    crate::i18n::tr("Consultas", "Queries"),
                    "count",
                ),
                (
                    "selects",
                    "SelectQuery",
                    crate::i18n::tr("Leituras", "Selects"),
                    "count",
                ),
                (
                    "inserts",
                    "InsertQuery",
                    crate::i18n::tr("Inserções", "Inserts"),
                    "count",
                ),
                (
                    "failed",
                    "FailedQuery",
                    crate::i18n::tr("Consultas com erro", "Failed queries"),
                    "count",
                ),
                (
                    "rows_read",
                    "SelectedRows",
                    crate::i18n::tr("Linhas lidas", "Rows read"),
                    "count",
                ),
                (
                    "rows_inserted",
                    "InsertedRows",
                    crate::i18n::tr("Linhas inseridas", "Rows inserted"),
                    "count",
                ),
                (
                    "cache_hit",
                    "MarkCacheHits",
                    crate::i18n::tr("Leituras do cache", "Cache reads"),
                    "count",
                ),
                (
                    "cache_miss",
                    "MarkCacheMisses",
                    crate::i18n::tr("Leituras do disco", "Disk reads"),
                    "count",
                ),
                (
                    "disk_read",
                    "ReadCompressedBytes",
                    crate::i18n::tr("Lido do disco", "Read from disk"),
                    "bytes",
                ),
                (
                    "net_in",
                    "NetworkReceiveBytes",
                    crate::i18n::tr("Rede recebida", "Network received"),
                    "bytes",
                ),
                (
                    "net_out",
                    "NetworkSendBytes",
                    crate::i18n::tr("Rede enviada", "Network sent"),
                    "bytes",
                ),
            ];
            for (k, v, l, u) in counters {
                // ClickHouse leaves out events that never happened.
                st.metrics.push(metric(k, l, e(v).unwrap_or(0.0), u, true));
            }
            for r in slow(
                live,
                &mut conn,
                "SELECT database, toFloat64(sum(bytes_on_disk)) FROM system.parts WHERE active
                 GROUP BY database ORDER BY 2 DESC LIMIT 12",
            )
            .await
            {
                st.sizes.push(NamedSize {
                    name: text(r.first()),
                    bytes: num(r.get(1)).unwrap_or(0.0),
                });
            }
            for r in slow(
                live,
                &mut conn,
                "SELECT name, value FROM system.settings
                 WHERE name IN ('max_memory_usage', 'max_threads', 'max_execution_time', 'readonly', 'session_timezone')
                 ORDER BY name",
            )
            .await
            {
                st.settings.push((text(r.first()), text(r.get(1))));
            }
        }
        // Each of these has its own way to tell; what all of them have is
        // the version.
        Dialect::Oracle | Dialect::Sqlserver | Dialect::Ansi | Dialect::Hive => {
            let info = pool.server_info().await?;
            st.version = info.version;
            server_facts::read(pool, &mut conn, &mut st, live).await;
        }
        Dialect::Sqlite => {
            let r = rows(
                &mut conn,
                "SELECT sqlite_version(), (SELECT page_count FROM pragma_page_count()), (SELECT page_size FROM pragma_page_size()),
                        (SELECT freelist_count FROM pragma_freelist_count()), (SELECT journal_mode FROM pragma_journal_mode()),
                        (SELECT foreign_keys FROM pragma_foreign_keys()), (SELECT auto_vacuum FROM pragma_auto_vacuum()),
                        (SELECT encoding FROM pragma_encoding())",
            )
            .await;
            if let Some(r) = r.first() {
                st.version = format!("SQLite {}", text(r.first()));
                let pages = num(r.get(1)).unwrap_or(0.0);
                let size = num(r.get(2)).unwrap_or(0.0);
                let free = num(r.get(3)).unwrap_or(0.0);
                st.metrics.push(metric(
                    "file_size",
                    crate::i18n::tr("Tamanho do arquivo", "File size"),
                    pages * size,
                    "bytes",
                    false,
                ));
                st.metrics.push(metric(
                    "free_space",
                    crate::i18n::tr("Espaço livre no arquivo", "Free space in the file"),
                    free * size,
                    "bytes",
                    false,
                ));
                st.sizes.push(NamedSize {
                    name: "main".into(),
                    bytes: pages * size,
                });
                st.settings.push(("journal_mode".into(), text(r.get(4))));
                st.settings.push((
                    "foreign_keys".into(),
                    if text(r.get(5)) == "1" {
                        crate::i18n::tr("ligado", "on").into()
                    } else {
                        crate::i18n::tr("desligado", "off").into()
                    },
                ));
                st.settings.push((
                    "auto_vacuum".into(),
                    match text(r.get(6)).as_str() {
                        "1" => "full".into(),
                        "2" => "incremental".into(),
                        _ => crate::i18n::tr("desligado", "off").into(),
                    },
                ));
                st.settings.push(("encoding".into(), text(r.get(7))));
                st.settings.push(("page_size".into(), human_bytes(size)));
            }
        }
    }
    Ok(st)
}

/// `16384 8kB` (pages of 8 kB) reads better as `128 MB`.
fn pg_setting(v: &str) -> String {
    let mut it = v.splitn(2, ' ');
    let n = it.next().unwrap_or("");
    let unit = it.next().unwrap_or("");
    let Ok(x) = n.parse::<f64>() else {
        return v.to_string();
    };
    let mult = match unit {
        "8kB" => 8192.0,
        "kB" => 1024.0,
        "MB" => 1024.0 * 1024.0,
        "B" => 1.0,
        "ms" if x >= 1000.0 => return format!("{} s", x / 1000.0),
        "ms" | "s" | "min" => return format!("{n} {unit}"),
        "" => return n.to_string(),
        _ => return v.to_string(),
    };
    human_bytes(x * mult)
}

pub fn human_bytes(b: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 || v >= 100.0 {
        format!("{:.0} {}", v, units[i])
    } else {
        format!("{:.1} {}", v, units[i]).replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_settings_read_like_people_write_them() {
        assert_eq!(human_bytes(1536.0), "1,5 KB");
        assert_eq!(pg_setting("16384 8kB"), "128 MB");
    }
}
