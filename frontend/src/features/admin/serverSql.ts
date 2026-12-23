/** SQL that asks each kind of server about its sessions and locks, for the screens and the MCP. */
import { tr } from '../../lib/i18n';

// One query per server; each lists the other client connections, not this one.
export const SESSIONS: Record<string, string> = {
  postgres: `SELECT pid AS id, usename AS usuario, datname AS banco, NULLIF(application_name, '') AS aplicacao,
  client_addr::text AS cliente, state AS estado, wait_event_type || ': ' || wait_event AS espera,
  EXTRACT(EPOCH FROM (now() - COALESCE(query_start, backend_start)))::float8 AS segundos,
  EXTRACT(EPOCH FROM (now() - xact_start))::float8 AS transacao, query AS consulta
FROM pg_stat_activity
WHERE pid <> pg_backend_pid() AND backend_type = 'client backend'
ORDER BY state = 'active' DESC, query_start NULLS LAST`,
  mysql: `SELECT ID AS id, USER AS usuario, DB AS banco, NULL AS aplicacao, HOST AS cliente,
  CASE WHEN COMMAND = 'Sleep' THEN 'idle' ELSE 'active' END AS estado, STATE AS espera,
  TIME AS segundos, NULL AS transacao, INFO AS consulta
FROM information_schema.PROCESSLIST
WHERE ID <> CONNECTION_ID()
ORDER BY COMMAND = 'Sleep', TIME DESC`,
  clickhouse: `SELECT query_id AS id, user AS usuario, current_database AS banco, client_name AS aplicacao,
  toString(address) AS cliente, 'active' AS estado,
  concat(formatReadableQuantity(read_rows), '${tr(' linhas lidas, ', ' rows read, ')}', formatReadableSize(memory_usage)) AS espera,
  elapsed AS segundos, NULL AS transacao, query AS consulta
FROM system.processes
WHERE query_id != queryID()
ORDER BY elapsed DESC`,
  // SID and SERIAL# together name a session; the text of the query comes from the shared pool.
  oracle: `SELECT s.sid || ',' || s.serial# AS id, s.username AS usuario, s.service_name AS banco, NVL(s.module, s.program) AS aplicacao,
  s.machine AS cliente, CASE WHEN s.status = 'ACTIVE' THEN 'active' WHEN s.taddr IS NOT NULL THEN 'idle in transaction' ELSE 'idle' END AS estado,
  CASE WHEN s.wait_class <> 'Idle' THEN s.event END AS espera, s.last_call_et AS segundos,
  (SELECT ROUND((SYSDATE - t.start_date) * 86400) FROM v$transaction t WHERE t.addr = s.taddr) AS transacao,
  (SELECT MAX(q.sql_text) FROM v$sql q WHERE q.sql_id = NVL(s.sql_id, s.prev_sql_id)) AS consulta
FROM v$session s
WHERE s.type = 'USER' AND s.audsid <> USERENV('SESSIONID')
ORDER BY CASE WHEN s.status = 'ACTIVE' THEN 0 ELSE 1 END, s.last_call_et DESC`,
  sqlserver: `SELECT s.session_id AS id, s.login_name AS usuario, DB_NAME(s.database_id) AS banco, s.program_name AS aplicacao, s.host_name AS cliente,
  CASE WHEN r.session_id IS NOT NULL THEN 'active' WHEN s.open_transaction_count > 0 THEN 'idle in transaction' ELSE 'idle' END AS estado,
  r.wait_type AS espera, CAST(DATEDIFF(SECOND, COALESCE(r.start_time, s.last_request_end_time), GETDATE()) AS float) AS segundos,
  (SELECT CAST(DATEDIFF(SECOND, MIN(a.transaction_begin_time), GETDATE()) AS float) FROM sys.dm_tran_session_transactions t
     JOIN sys.dm_tran_active_transactions a ON a.transaction_id = t.transaction_id WHERE t.session_id = s.session_id) AS transacao, q.text AS consulta
FROM sys.dm_exec_sessions s
LEFT JOIN sys.dm_exec_requests r ON r.session_id = s.session_id
LEFT JOIN sys.dm_exec_connections c ON c.session_id = s.session_id
OUTER APPLY sys.dm_exec_sql_text(COALESCE(r.sql_handle, c.most_recent_sql_handle)) q
WHERE s.is_user_process = 1 AND s.session_id <> @@SPID
ORDER BY CASE WHEN r.session_id IS NULL THEN 1 ELSE 0 END, s.last_request_start_time DESC`,
};

// Who waits for whom. Every dialect answers with the same column names.
export const WAITS: Record<string, string> = {
  postgres: `SELECT w.pid AS w_id, w.usename AS w_user, w.query AS w_query,
  EXTRACT(EPOCH FROM now() - w.query_start)::float8 AS w_secs,
  b.pid AS b_id, b.usename AS b_user, b.state AS b_state, b.query AS b_query,
  EXTRACT(EPOCH FROM now() - b.xact_start)::float8 AS b_xact,
  COALESCE(
    (SELECT string_agg(DISTINCT n.nspname || '.' || c.relname, ', ')
       FROM pg_locks l JOIN pg_class c ON c.oid = l.relation JOIN pg_namespace n ON n.oid = c.relnamespace
      WHERE l.pid = w.pid AND NOT l.granted),
    -- Waiting on a row: the transaction id is the lock, the tuple lock names the table.
    (SELECT '${tr('linha de ', 'row of ')}' || string_agg(DISTINCT n.nspname || '.' || c.relname, ', ')
       FROM pg_locks l JOIN pg_class c ON c.oid = l.relation JOIN pg_namespace n ON n.oid = c.relnamespace
      WHERE l.pid = w.pid AND l.locktype = 'tuple'),
    (SELECT string_agg(DISTINCT l.locktype, ', ') FROM pg_locks l WHERE l.pid = w.pid AND NOT l.granted)) AS object,
  (SELECT string_agg(DISTINCT l.mode, ', ') FROM pg_locks l WHERE l.pid = w.pid AND NOT l.granted) AS mode
FROM pg_stat_activity w
CROSS JOIN LATERAL unnest(pg_blocking_pids(w.pid)) AS bp(pid)
JOIN pg_stat_activity b ON b.pid = bp.pid
ORDER BY w_secs DESC NULLS LAST`,
  mysql: `SELECT rt.PROCESSLIST_ID AS w_id, rt.PROCESSLIST_USER AS w_user, rt.PROCESSLIST_INFO AS w_query, rt.PROCESSLIST_TIME AS w_secs,
  bt.PROCESSLIST_ID AS b_id, bt.PROCESSLIST_USER AS b_user, bt.PROCESSLIST_COMMAND AS b_state, bt.PROCESSLIST_INFO AS b_query,
  (SELECT TIMESTAMPDIFF(SECOND, x.trx_started, NOW()) FROM information_schema.INNODB_TRX x WHERE x.trx_mysql_thread_id = bt.PROCESSLIST_ID) AS b_xact,
  CONCAT(l.OBJECT_SCHEMA, '.', l.OBJECT_NAME) AS object, l.LOCK_MODE AS mode
FROM performance_schema.data_lock_waits w
JOIN performance_schema.threads rt ON rt.THREAD_ID = w.REQUESTING_THREAD_ID
JOIN performance_schema.threads bt ON bt.THREAD_ID = w.BLOCKING_THREAD_ID
JOIN performance_schema.data_locks l ON l.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID
UNION ALL
SELECT rt.PROCESSLIST_ID, rt.PROCESSLIST_USER, rt.PROCESSLIST_INFO, rt.PROCESSLIST_TIME,
  bt.PROCESSLIST_ID, bt.PROCESSLIST_USER, bt.PROCESSLIST_COMMAND, bt.PROCESSLIST_INFO,
  (SELECT TIMESTAMPDIFF(SECOND, x.trx_started, NOW()) FROM information_schema.INNODB_TRX x WHERE x.trx_mysql_thread_id = bt.PROCESSLIST_ID),
  CONCAT(p.OBJECT_SCHEMA, '.', p.OBJECT_NAME), CONCAT('${tr('metadados ', 'metadata ')}', p.LOCK_TYPE)
FROM performance_schema.metadata_locks p
JOIN performance_schema.metadata_locks g ON g.OBJECT_TYPE = p.OBJECT_TYPE AND g.OBJECT_SCHEMA = p.OBJECT_SCHEMA
  AND g.OBJECT_NAME = p.OBJECT_NAME AND g.LOCK_STATUS = 'GRANTED' AND g.OWNER_THREAD_ID <> p.OWNER_THREAD_ID
JOIN performance_schema.threads rt ON rt.THREAD_ID = p.OWNER_THREAD_ID
JOIN performance_schema.threads bt ON bt.THREAD_ID = g.OWNER_THREAD_ID
WHERE p.LOCK_STATUS = 'PENDING' AND p.OBJECT_TYPE = 'TABLE' AND bt.PROCESSLIST_ID IS NOT NULL`,
  oracle: `SELECT w.sid || ',' || w.serial# AS w_id, w.username AS w_user, (SELECT MAX(q.sql_text) FROM v$sql q WHERE q.sql_id = w.sql_id) AS w_query,
  w.seconds_in_wait AS w_secs, b.sid || ',' || b.serial# AS b_id, b.username AS b_user, LOWER(b.status) AS b_state,
  (SELECT MAX(q.sql_text) FROM v$sql q WHERE q.sql_id = NVL(b.sql_id, b.prev_sql_id)) AS b_query,
  (SELECT ROUND((SYSDATE - t.start_date) * 86400) FROM v$transaction t WHERE t.addr = b.taddr) AS b_xact,
  (SELECT o.owner || '.' || o.object_name FROM all_objects o WHERE o.object_id = w.row_wait_obj#) AS object, w.event AS "MODE"
FROM v$session w JOIN v$session b ON b.sid = w.blocking_session
ORDER BY w.seconds_in_wait DESC`,
  sqlserver: `SELECT r.session_id AS w_id, ws.login_name AS w_user, wq.text AS w_query, r.wait_time / 1000.0 AS w_secs,
  b.session_id AS b_id, b.login_name AS b_user, b.status AS b_state, bq.text AS b_query,
  (SELECT CAST(DATEDIFF(SECOND, MIN(a.transaction_begin_time), GETDATE()) AS float) FROM sys.dm_tran_session_transactions t
     JOIN sys.dm_tran_active_transactions a ON a.transaction_id = t.transaction_id WHERE t.session_id = b.session_id) AS b_xact,
  r.wait_resource AS object, r.wait_type AS mode
FROM sys.dm_exec_requests r
JOIN sys.dm_exec_sessions ws ON ws.session_id = r.session_id
JOIN sys.dm_exec_sessions b ON b.session_id = r.blocking_session_id
LEFT JOIN sys.dm_exec_connections c ON c.session_id = b.session_id
OUTER APPLY sys.dm_exec_sql_text(r.sql_handle) wq
OUTER APPLY sys.dm_exec_sql_text(c.most_recent_sql_handle) bq
WHERE r.blocking_session_id > 0
ORDER BY r.wait_time DESC`,
};

// Locks other connections hold on tables, rows and advisory keys.
export const HELD: Record<string, string> = {
  postgres: `SELECT l.pid AS id, a.usename AS usuario,
  COALESCE(n.nspname || '.' || c.relname, l.locktype || COALESCE(' ' || l.objid, '')) AS objeto,
  l.mode AS modo, l.granted AS concedida, count(*) AS quantas, a.state AS estado,
  EXTRACT(EPOCH FROM now() - a.xact_start)::float8 AS transacao, a.query AS consulta
FROM pg_locks l
JOIN pg_stat_activity a ON a.pid = l.pid
LEFT JOIN pg_class c ON c.oid = l.relation
LEFT JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE l.pid <> pg_backend_pid()
  AND (l.locktype IN ('relation', 'tuple', 'advisory') OR NOT l.granted)
  AND COALESCE(n.nspname, '') NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
  AND COALESCE(c.relkind, 'r') NOT IN ('i', 'I')
GROUP BY 1, 2, 3, 4, 5, 7, 8, 9
ORDER BY concedida, transacao DESC NULLS LAST
LIMIT 500`,
  mysql: `SELECT t.PROCESSLIST_ID AS id, t.PROCESSLIST_USER AS usuario,
  CONCAT(l.OBJECT_SCHEMA, '.', l.OBJECT_NAME, IF(l.INDEX_NAME IS NULL, '', CONCAT(' · ', l.INDEX_NAME))) AS objeto,
  CONCAT(l.LOCK_TYPE, ' ', l.LOCK_MODE) AS modo, l.LOCK_STATUS = 'GRANTED' AS concedida, COUNT(*) AS quantas,
  t.PROCESSLIST_COMMAND AS estado,
  (SELECT TIMESTAMPDIFF(SECOND, x.trx_started, NOW()) FROM information_schema.INNODB_TRX x WHERE x.trx_mysql_thread_id = t.PROCESSLIST_ID) AS transacao,
  t.PROCESSLIST_INFO AS consulta
FROM performance_schema.data_locks l
JOIN performance_schema.threads t ON t.THREAD_ID = l.THREAD_ID
WHERE t.PROCESSLIST_ID IS NULL OR t.PROCESSLIST_ID <> CONNECTION_ID()
GROUP BY t.PROCESSLIST_ID, t.PROCESSLIST_USER, l.OBJECT_SCHEMA, l.OBJECT_NAME, l.INDEX_NAME, l.LOCK_TYPE, l.LOCK_MODE, l.LOCK_STATUS, t.PROCESSLIST_COMMAND, t.PROCESSLIST_INFO
UNION ALL
SELECT t.PROCESSLIST_ID, t.PROCESSLIST_USER, CONCAT(m.OBJECT_SCHEMA, '.', m.OBJECT_NAME), CONCAT('${tr('metadados ', 'metadata ')}', m.LOCK_TYPE),
  m.LOCK_STATUS = 'GRANTED', 1, t.PROCESSLIST_COMMAND, NULL, t.PROCESSLIST_INFO
FROM performance_schema.metadata_locks m
JOIN performance_schema.threads t ON t.THREAD_ID = m.OWNER_THREAD_ID
WHERE m.OBJECT_TYPE = 'TABLE' AND m.OBJECT_SCHEMA NOT IN ('performance_schema', 'mysql', 'information_schema', 'sys')
  AND t.PROCESSLIST_ID <> CONNECTION_ID()
LIMIT 500`,
  clickhouse: `SELECT database, table, mutation_id, command, toString(create_time) AS created,
  dateDiff('second', create_time, now()) AS secs, parts_to_do, latest_fail_reason
FROM system.mutations WHERE NOT is_done ORDER BY create_time`,
  oracle: `SELECT s.sid || ',' || s.serial# AS id, s.username AS usuario, o.owner || '.' || o.object_name AS objeto,
  DECODE(l.locked_mode, 2, 'ROW SHARE', 3, 'ROW EXCLUSIVE', 4, 'SHARE', 5, 'SHARE ROW EXCLUSIVE', 6, 'EXCLUSIVE', TO_CHAR(l.locked_mode)) AS modo,
  1 AS concedida, 1 AS quantas, LOWER(s.status) AS estado,
  (SELECT ROUND((SYSDATE - t.start_date) * 86400) FROM v$transaction t WHERE t.addr = s.taddr) AS transacao,
  (SELECT MAX(q.sql_text) FROM v$sql q WHERE q.sql_id = NVL(s.sql_id, s.prev_sql_id)) AS consulta
FROM v$locked_object l JOIN v$session s ON s.sid = l.session_id JOIN all_objects o ON o.object_id = l.object_id
WHERE s.audsid <> USERENV('SESSIONID')`,
  sqlserver: `SELECT l.request_session_id AS id, s.login_name AS usuario,
  DB_NAME(l.resource_database_id) + COALESCE('.' + CASE WHEN l.resource_type = 'OBJECT' THEN
    OBJECT_SCHEMA_NAME(l.resource_associated_entity_id, l.resource_database_id) + '.' + OBJECT_NAME(l.resource_associated_entity_id, l.resource_database_id) END, ' · ' + l.resource_type) AS objeto,
  l.request_mode AS modo, CASE WHEN l.request_status = 'GRANT' THEN 1 ELSE 0 END AS concedida, COUNT(*) AS quantas, s.status AS estado,
  CAST(NULL AS float) AS transacao, CAST(NULL AS nvarchar(1)) AS consulta
FROM sys.dm_tran_locks l JOIN sys.dm_exec_sessions s ON s.session_id = l.request_session_id
WHERE l.request_session_id <> @@SPID AND l.resource_type <> 'DATABASE'
GROUP BY l.request_session_id, s.login_name, l.resource_database_id, l.resource_type,
  CASE WHEN l.resource_type = 'OBJECT' THEN l.resource_associated_entity_id END, l.resource_associated_entity_id, l.request_mode, l.request_status, s.status
ORDER BY concedida`,
};

/** Stops a session's query, or the whole session. */
export function endSessionSql(dialect: string, id: string, whole: boolean): string {
  if (dialect === 'postgres') return `SELECT ${whole ? 'pg_terminate_backend' : 'pg_cancel_backend'}(${Number(id)})`;
  if (dialect === 'mysql') return `KILL ${whole ? '' : 'QUERY '}${Number(id)}`;
  if (dialect === 'sqlserver') return `KILL ${Number(id)}`;
  if (dialect === 'oracle') return whole ? `ALTER SYSTEM KILL SESSION '${id.replace(/[^\d,]/g, '')}' IMMEDIATE` : `ALTER SYSTEM CANCEL SQL '${id.replace(/[^\d,]/g, '')}'`;
  return `KILL QUERY WHERE query_id = '${id.replace(/'/g, "''")}' ASYNC`;
}

/** Databases whose sessions and locks Sonda knows how to read. */
export const hasSessions = (dialect: string) => dialect in SESSIONS;
/** SQL Server ends the whole session; it can't cancel only the query. */
export const canCancelQuery = (dialect: string) => dialect !== 'sqlserver';
