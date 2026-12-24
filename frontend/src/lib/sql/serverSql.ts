/** SQL that asks each kind of server about its sessions and locks, for the screens and the MCP. */
import { tr } from '../i18n';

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
  sybase: `SELECT p.spid AS id, SUSER_NAME(p.suid) AS usuario, DB_NAME(p.dbid) AS banco, p.program_name AS aplicacao, p.hostname AS cliente,
  CASE WHEN p.cmd = 'AWAITING COMMAND' THEN CASE WHEN p.tran_name <> '' THEN 'idle in transaction' ELSE 'idle' END ELSE 'active' END AS estado,
  CASE WHEN p.blocked > 0 THEN 'lock' END AS espera, p.time_blocked AS segundos, NULL AS transacao, p.cmd AS consulta
FROM master..sysprocesses p WHERE p.suid > 0 AND p.spid <> @@spid`,
  dameng: `SELECT SESS_ID AS id, USER_NAME AS usuario, CURR_SCH AS banco, APPNAME AS aplicacao, CLNT_IP AS cliente,
  CASE STATE WHEN 'ACTIVE' THEN 'active' ELSE 'idle' END AS estado, NULL AS espera,
  DATEDIFF(SECOND, LAST_RECV_TIME, SYSDATE) AS segundos, NULL AS transacao, SQL_TEXT AS consulta
FROM V$SESSIONS WHERE SESS_ID <> SESSID() ORDER BY STATE`,
  h2: `SELECT session_id AS id, user_name AS usuario, NULL AS banco, client_info AS aplicacao, client_addr AS cliente,
  CASE WHEN executing_statement IS NOT NULL THEN 'active' WHEN contains_uncommitted THEN 'idle in transaction' ELSE 'idle' END AS estado,
  CASE WHEN blocker_id IS NOT NULL THEN 'lock: ' || blocker_id END AS espera,
  DATEDIFF('SECOND', COALESCE(executing_statement_start, sleep_since, session_start), CURRENT_TIMESTAMP) AS segundos, NULL AS transacao, executing_statement AS consulta
FROM information_schema.sessions WHERE session_id <> SESSION_ID() ORDER BY executing_statement IS NULL, session_id`,
  hsqldb: `SELECT session_id AS id, user_name AS usuario, schema AS banco, CAST(NULL AS VARCHAR(10)) AS aplicacao, CAST(NULL AS VARCHAR(10)) AS cliente,
  CASE WHEN current_statement <> '' THEN 'active' WHEN transaction THEN 'idle in transaction' ELSE 'idle' END AS estado,
  this_waiting_for AS espera, CAST(NULL AS INTEGER) AS segundos, CAST(NULL AS INTEGER) AS transacao, current_statement AS consulta
FROM information_schema.system_sessions WHERE session_id <> SESSION_ID() ORDER BY session_id`,
  firebird: `SELECT a.mon$attachment_id AS id, TRIM(a.mon$user) AS usuario, NULL AS banco, a.mon$remote_process AS aplicacao, a.mon$remote_address AS cliente,
  CASE WHEN a.mon$state = 1 THEN 'active' ELSE 'idle' END AS estado, NULL AS espera,
  DATEDIFF(SECOND FROM COALESCE(s.mon$timestamp, a.mon$timestamp) TO CURRENT_TIMESTAMP) AS segundos,
  (SELECT MAX(DATEDIFF(SECOND FROM t.mon$timestamp TO CURRENT_TIMESTAMP)) FROM mon$transactions t WHERE t.mon$attachment_id = a.mon$attachment_id AND t.mon$state = 1) AS transacao,
  s.mon$sql_text AS consulta
FROM mon$attachments a
LEFT JOIN mon$statements s ON s.mon$attachment_id = a.mon$attachment_id AND s.mon$state = 1
WHERE a.mon$system_flag = 0 AND a.mon$attachment_id <> CURRENT_CONNECTION
ORDER BY a.mon$state DESC`,
  db2: `SELECT c.application_handle AS id, c.session_auth_id AS usuario, CURRENT SERVER AS banco, c.application_name AS aplicacao, c.client_ipaddr AS cliente,
  CASE c.workload_occurrence_state WHEN 'UOWEXEC' THEN 'active' WHEN 'UOWWAIT' THEN 'idle in transaction' ELSE 'idle' END AS estado,
  CASE WHEN c.num_locks_waiting > 0 THEN 'lock' END AS espera, a.elapsed_time_sec AS segundos,
  CASE WHEN c.uow_start_time IS NOT NULL AND c.uow_stop_time IS NULL THEN TIMESTAMPDIFF(2, CHAR(CURRENT TIMESTAMP - c.uow_start_time)) END AS transacao, a.stmt_text AS consulta
FROM TABLE(MON_GET_CONNECTION(CAST(NULL AS BIGINT), -1)) c
LEFT JOIN sysibmadm.mon_current_sql a ON a.application_handle = c.application_handle
WHERE c.application_handle <> MON_GET_APPLICATION_HANDLE()`,
  informix: `SELECT s.sid AS id, s.username AS usuario, '' AS banco, s.progname AS aplicacao, s.hostname AS cliente,
  CASE WHEN q.sqs_statement IS NOT NULL THEN 'active' ELSE 'idle' END AS estado, '' AS espera,
  CAST(CURRENT YEAR TO SECOND - DBINFO('utc_to_datetime', s.connected) AS INTERVAL SECOND(9) TO SECOND)::CHAR(20)::INT AS segundos, NULL::INT AS transacao, q.sqs_statement AS consulta
FROM sysmaster:syssessions s LEFT JOIN sysmaster:syssqlstat q ON q.sqs_sessionid = s.sid
WHERE s.sid <> DBINFO('sessionid')`,
  hana: `SELECT c.connection_id AS id, c.user_name AS usuario, c.current_schema_name AS banco, a.value AS aplicacao, c.client_host AS cliente,
  CASE c.connection_status WHEN 'RUNNING' THEN 'active' ELSE 'idle' END AS estado,
  CASE WHEN EXISTS (SELECT 1 FROM m_blocked_transactions b WHERE b.blocked_connection_id = c.connection_id) THEN 'lock' END AS espera,
  SECONDS_BETWEEN(COALESCE(s.last_executed_time, c.start_time), CURRENT_TIMESTAMP) AS segundos, NULL AS transacao, s.statement_string AS consulta
FROM m_connections c
LEFT JOIN m_active_statements s ON s.connection_id = c.connection_id AND s.host = c.host AND s.port = c.port
LEFT JOIN m_session_context a ON a.connection_id = c.connection_id AND a.host = c.host AND a.port = c.port AND a.key = 'APPLICATION'
WHERE c.connection_id > 0 AND c.connection_id <> CURRENT_CONNECTION`,
  redshift: `SELECT s.process AS id, TRIM(s.user_name) AS usuario, TRIM(s.db_name) AS banco, NULL AS aplicacao, NULL AS cliente,
  CASE WHEN q.pid IS NOT NULL THEN 'active' ELSE 'idle' END AS estado, NULL AS espera,
  DATEDIFF(second, COALESCE(q.starttime, s.starttime), GETDATE()) AS segundos, NULL AS transacao, TRIM(q.text) AS consulta
FROM stv_sessions s LEFT JOIN stv_inflight q ON q.pid = s.process AND q.slice = 0
WHERE s.process <> pg_backend_pid() ORDER BY q.pid IS NULL`,
  vertica: `SELECT session_id AS id, user_name AS usuario, NULL AS banco, client_type AS aplicacao, client_hostname AS cliente,
  CASE WHEN current_statement <> '' THEN 'active' WHEN transaction_id > 0 THEN 'idle in transaction' ELSE 'idle' END AS estado, NULL AS espera,
  DATEDIFF('second', COALESCE(statement_start, login_timestamp), SYSDATE()) AS segundos, DATEDIFF('second', transaction_start, SYSDATE()) AS transacao, current_statement AS consulta
FROM v_monitor.sessions WHERE session_id <> CURRENT_SESSION()`,
  exasol: `SELECT TO_CHAR(session_id) AS id, user_name AS usuario, scope_schema AS banco, client AS aplicacao, host AS cliente,
  CASE WHEN status = 'IDLE' THEN 'idle' ELSE 'active' END AS estado, activity AS espera, NULL AS segundos, NULL AS transacao, sql_text AS consulta
FROM exa_dba_sessions WHERE session_id <> CURRENT_SESSION`,
  snowflake: `SELECT query_id AS id, user_name AS usuario, database_name AS banco, warehouse_name AS aplicacao, NULL AS cliente, 'active' AS estado,
  execution_status AS espera, DATEDIFF('second', start_time, CURRENT_TIMESTAMP()) AS segundos, NULL AS transacao, query_text AS consulta
FROM TABLE(information_schema.query_history(RESULT_LIMIT => 1000))
WHERE execution_status IN ('RUNNING', 'QUEUED', 'BLOCKED') AND session_id <> CURRENT_SESSION()`,
  trino: `SELECT query_id AS id, "user" AS usuario, NULL AS banco, source AS aplicacao, NULL AS cliente, 'active' AS estado, state AS espera,
  date_diff('second', created, now()) AS segundos, NULL AS transacao, query AS consulta
FROM system.runtime.queries WHERE state NOT IN ('FINISHED', 'FAILED') AND query NOT LIKE '%system.runtime.queries%'`,
  crate: `SELECT id, username AS usuario, NULL AS banco, NULL AS aplicacao, node['name'] AS cliente, 'active' AS estado, NULL AS espera,
  (extract(epoch from now()) - extract(epoch from started)) AS segundos, NULL AS transacao, stmt AS consulta
FROM sys.jobs WHERE stmt NOT LIKE '%sys.jobs%'`,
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
  sybase: `SELECT w.spid AS w_id, SUSER_NAME(w.suid) AS w_user, w.cmd AS w_query, w.time_blocked AS w_secs,
  b.spid AS b_id, SUSER_NAME(b.suid) AS b_user, b.status AS b_state, b.cmd AS b_query, NULL AS b_xact, NULL AS object, NULL AS mode
FROM master..sysprocesses w JOIN master..sysprocesses b ON b.spid = w.blocked`,
  h2: `SELECT w.session_id AS w_id, w.user_name AS w_user, w.executing_statement AS w_query, DATEDIFF('SECOND', w.executing_statement_start, CURRENT_TIMESTAMP) AS w_secs,
  b.session_id AS b_id, b.user_name AS b_user, b.session_state AS b_state, b.executing_statement AS b_query, NULL AS b_xact, NULL AS object, NULL AS "mode"
FROM information_schema.sessions w JOIN information_schema.sessions b ON b.session_id = w.blocker_id`,
  db2: `SELECT w.req_application_handle AS w_id, w.req_userid AS w_user, w.req_stmt_text AS w_query, w.lock_wait_elapsed_time AS w_secs,
  w.hld_application_handle AS b_id, w.hld_userid AS b_user, NULL AS b_state, w.hld_current_stmt_text AS b_query, NULL AS b_xact,
  RTRIM(w.tabschema) || '.' || w.tabname AS object, w.lock_mode_requested AS mode
FROM sysibmadm.mon_lockwaits w`,
  hana: `SELECT w.blocked_connection_id AS w_id, c.user_name AS w_user, NULL AS w_query, SECONDS_BETWEEN(w.blocked_time, CURRENT_TIMESTAMP) AS w_secs,
  w.lock_owner_connection_id AS b_id, o.user_name AS b_user, o.connection_status AS b_state, NULL AS b_query, NULL AS b_xact,
  w.waiting_schema_name || '.' || w.waiting_object_name AS object, w.lock_mode AS "MODE"
FROM m_blocked_transactions w
LEFT JOIN m_connections c ON c.connection_id = w.blocked_connection_id LEFT JOIN m_connections o ON o.connection_id = w.lock_owner_connection_id`,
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
  h2: `SELECT l.session_id AS id, s.user_name AS usuario, l.table_schema || '.' || l.table_name AS objeto, l.lock_type AS modo, 1 AS concedida, 1 AS quantas,
  s.session_state AS estado, NULL AS transacao, s.executing_statement AS consulta
FROM information_schema.locks l JOIN information_schema.sessions s ON s.session_id = l.session_id WHERE l.session_id <> SESSION_ID()`,
  db2: `SELECT l.application_handle AS id, c.session_auth_id AS usuario, COALESCE(RTRIM(t.tabschema) || '.' || t.tabname, l.lock_object_type) AS objeto, l.lock_mode AS modo,
  CASE l.lock_status WHEN 'G' THEN 1 ELSE 0 END AS concedida, COUNT(*) AS quantas, NULL AS estado, NULL AS transacao, NULL AS consulta
FROM TABLE(MON_GET_LOCKS(NULL, -2)) l
LEFT JOIN syscat.tables t ON t.tableid = l.tab_file_id AND t.tbspaceid = l.tbsp_id
LEFT JOIN TABLE(MON_GET_CONNECTION(CAST(NULL AS BIGINT), -1)) c ON c.application_handle = l.application_handle
WHERE l.application_handle <> MON_GET_APPLICATION_HANDLE()
GROUP BY l.application_handle, c.session_auth_id, t.tabschema, t.tabname, l.lock_object_type, l.lock_mode, l.lock_status`,
};

// Sessions and locks are read every few seconds while they are on screen. In the servers that list their heavy
// queries, each one says that it is ours; in the middle, because servers drop a comment at the beginning.
for (const book of [SESSIONS, WAITS, HELD])
  for (const engine of ['postgres', 'mysql', 'clickhouse', 'oracle', 'sqlserver']) if (book[engine]) book[engine] = book[engine].replace(/^(\w+) /, '$1 /* Sonda */ ');

// The statements that cost the server most, counted by itself. Every engine answers with the same column names;
// heavy.ts changes the order, the period and, in PostgreSQL, the schema of the extension.
export const HEAVY: Record<string, string> = {
  postgres: `SELECT s.queryid::text AS id, s.query AS consulta, NULL::text AS exemplo, s.calls AS vezes,
  COALESCE(j->>'total_exec_time', j->>'total_time')::float8 AS total_ms, COALESCE(j->>'mean_exec_time', j->>'mean_time')::float8 AS media_ms,
  COALESCE(j->>'max_exec_time', j->>'max_time')::float8 AS max_ms, s.rows AS linhas, s.shared_blks_hit + s.shared_blks_read AS lidas,
  pg_get_userbyid(s.userid) AS usuario, d.datname AS banco, d.datname = current_database() AS aqui, NULL::text AS ultima
FROM pg_stat_statements s CROSS JOIN LATERAL to_jsonb(s) j JOIN pg_database d ON d.oid = s.dbid
ORDER BY total_ms DESC
LIMIT 100`,
  mysql: `SELECT CONCAT(COALESCE(SCHEMA_NAME, ''), ':', DIGEST) AS id, DIGEST_TEXT AS consulta, QUERY_SAMPLE_TEXT AS exemplo, COUNT_STAR AS vezes,
  SUM_TIMER_WAIT / 1e9 AS total_ms, AVG_TIMER_WAIT / 1e9 AS media_ms, MAX_TIMER_WAIT / 1e9 AS max_ms,
  SUM_ROWS_SENT + SUM_ROWS_AFFECTED AS linhas, SUM_ROWS_EXAMINED AS lidas, SUM_NO_INDEX_USED AS sem_indice, SUM_ERRORS AS erros,
  SCHEMA_NAME AS banco, CAST(LAST_SEEN AS CHAR(19)) AS ultima
FROM performance_schema.events_statements_summary_by_digest
WHERE DIGEST_TEXT IS NOT NULL AND COALESCE(SCHEMA_NAME, '') NOT IN ('mysql', 'sys', 'performance_schema', 'information_schema')
ORDER BY total_ms DESC
LIMIT 100`,
  clickhouse: `SELECT toString(normalized_query_hash) AS id, any(normalizeQuery(query)) AS consulta, argMax(query, query_duration_ms) AS exemplo, countIf(position(query, '/* Sonda */') > 0) AS nossa, count() AS vezes,
  toFloat64(sum(query_duration_ms)) AS total_ms, avg(query_duration_ms) AS media_ms, toFloat64(max(query_duration_ms)) AS max_ms,
  sum(result_rows) AS linhas, sum(read_rows) AS lidas, max(memory_usage) AS memoria, countIf(exception_code != 0) AS erros,
  arrayStringConcat(groupUniqArray(3)(user), ', ') AS usuario, any(current_database) AS banco, toString(max(event_time)) AS ultima
FROM system.query_log
WHERE event_date >= toDate(now() - INTERVAL 24 HOUR) AND event_time >= now() - INTERVAL 24 HOUR AND type != 'QueryStart' AND is_initial_query
GROUP BY normalized_query_hash
ORDER BY total_ms DESC
LIMIT 100`,
  oracle: `SELECT * FROM (SELECT q.sql_id AS id, MAX(q.sql_text) AS consulta, SUM(q.executions) AS vezes,
  SUM(q.elapsed_time) / 1000 AS total_ms, SUM(q.elapsed_time) / 1000 / SUM(q.executions) AS media_ms, NULL AS max_ms,
  SUM(q.rows_processed) AS linhas, SUM(q.buffer_gets) AS lidas, MAX(q.parsing_schema_name) AS usuario,
  TO_CHAR(MAX(q.last_active_time), 'YYYY-MM-DD HH24:MI:SS') AS ultima
FROM v$sql q WHERE q.executions > 0 AND q.parsing_schema_name <> 'SYS'
GROUP BY q.sql_id
ORDER BY total_ms DESC) WHERE ROWNUM <= 100`,
  sqlserver: `SELECT TOP 100 CONVERT(varchar(20), s.query_hash, 1) AS id,
  MAX(SUBSTRING(t.text, s.statement_start_offset / 2 + 1, (CASE s.statement_end_offset WHEN -1 THEN DATALENGTH(t.text) ELSE s.statement_end_offset END - s.statement_start_offset) / 2 + 1)) AS consulta,
  SUM(s.execution_count) AS vezes, SUM(s.total_elapsed_time) / 1000.0 AS total_ms, SUM(s.total_elapsed_time) / 1000.0 / SUM(s.execution_count) AS media_ms,
  MAX(s.max_elapsed_time) / 1000.0 AS max_ms, SUM(s.total_rows) AS linhas, SUM(s.total_logical_reads) AS lidas, MAX(DB_NAME(t.dbid)) AS banco,
  CONVERT(varchar(19), MAX(s.last_execution_time), 120) AS ultima
FROM sys.dm_exec_query_stats s CROSS APPLY sys.dm_exec_sql_text(s.sql_handle) t
GROUP BY s.query_hash
ORDER BY total_ms DESC`,
  // Query Store keeps the history on disk, for the databases where it is on.
  sqlserver_store: `SELECT TOP 100 CONVERT(varchar(20), q.query_hash, 1) AS id, MAX(t.query_sql_text) AS consulta,
  SUM(r.count_executions) AS vezes, SUM(r.avg_duration * r.count_executions) / 1000.0 AS total_ms,
  SUM(r.avg_duration * r.count_executions) / 1000.0 / SUM(r.count_executions) AS media_ms, MAX(r.max_duration) / 1000.0 AS max_ms,
  SUM(r.avg_rowcount * r.count_executions) AS linhas, SUM(r.avg_logical_io_reads * r.count_executions) AS lidas, DB_NAME() AS banco,
  CONVERT(varchar(19), MAX(r.last_execution_time), 120) AS ultima
FROM sys.query_store_query q
JOIN sys.query_store_query_text t ON t.query_text_id = q.query_text_id
JOIN sys.query_store_plan p ON p.query_id = q.query_id
JOIN sys.query_store_runtime_stats r ON r.plan_id = p.plan_id
JOIN sys.query_store_runtime_stats_interval i ON i.runtime_stats_interval_id = r.runtime_stats_interval_id
WHERE i.end_time >= DATEADD(HOUR, -24, SYSDATETIMEOFFSET())
GROUP BY q.query_hash
ORDER BY total_ms DESC`,
};

/** How each server stops a query, or drops the whole session; what is missing, it can't do. */
const END: Record<string, { query?: (id: string) => string; whole?: (id: string) => string }> = {
  postgres: { query: (id) => `SELECT pg_cancel_backend(${+id})`, whole: (id) => `SELECT pg_terminate_backend(${+id})` },
  redshift: { query: (id) => `SELECT pg_cancel_backend(${+id})`, whole: (id) => `SELECT pg_terminate_backend(${+id})` },
  mysql: { query: (id) => `KILL QUERY ${+id}`, whole: (id) => `KILL ${+id}` },
  clickhouse: { query: (id) => `KILL QUERY WHERE query_id = '${id.replace(/'/g, "''")}' ASYNC` },
  sqlserver: { whole: (id) => `KILL ${+id}` },
  sybase: { whole: (id) => `KILL ${+id}` },
  oracle: { query: (id) => `ALTER SYSTEM CANCEL SQL '${id.replace(/[^\d,]/g, '')}'`, whole: (id) => `ALTER SYSTEM KILL SESSION '${id.replace(/[^\d,]/g, '')}' IMMEDIATE` },
  dameng: { whole: (id) => `CALL SP_CLOSE_SESSION(${digits(id)})` },
  h2: { query: (id) => `SELECT CANCEL_SESSION(${+id})`, whole: (id) => `SELECT ABORT_SESSION(${+id})` },
  hsqldb: { query: (id) => `ALTER SESSION ${+id} END STATEMENT`, whole: (id) => `ALTER SESSION ${+id} CLOSE` },
  firebird: { query: (id) => `DELETE FROM mon$statements WHERE mon$attachment_id = ${+id}`, whole: (id) => `DELETE FROM mon$attachments WHERE mon$attachment_id = ${+id}` },
  db2: { whole: (id) => `CALL SYSPROC.ADMIN_CMD('FORCE APPLICATION (${+id})')` },
  informix: { whole: (id) => `EXECUTE FUNCTION sysadmin:task('onmode', 'z', '${+id}')` },
  hana: { query: (id) => `ALTER SYSTEM CANCEL WORK IN SESSION '${+id}'`, whole: (id) => `ALTER SYSTEM DISCONNECT SESSION '${+id}'` },
  vertica: { whole: (id) => `SELECT CLOSE_SESSION('${id.replace(/'/g, "''")}')` },
  exasol: { query: (id) => `KILL STATEMENT IN SESSION ${digits(id)}`, whole: (id) => `KILL SESSION ${digits(id)}` },
  snowflake: { query: (id) => `SELECT SYSTEM$CANCEL_QUERY('${id.replace(/'/g, "''")}')` },
  trino: { query: (id) => `CALL system.runtime.kill_query(query_id => '${id.replace(/'/g, "''")}', message => 'Canceled in Sonda')` },
  crate: { query: (id) => `KILL '${id.replace(/'/g, "''")}'` },
};
/** Ids larger than a JavaScript number can hold. */
function digits(id: string) {
  return id.replace(/\D/g, '') || '0';
}

/** Stops a session's query, or the whole session. */
export const endSessionSql = (engine: string, id: string, whole: boolean): string => END[engine]?.[whole ? 'whole' : 'query']?.(id) ?? '';
export const canCancelQuery = (engine: string) => !!END[engine]?.query;
export const canEndSession = (engine: string) => !!END[engine]?.whole;
/** Servers that only list what is running: there is no idle session to see. */
export const onlyRunning = (engine: string) => ['clickhouse', 'snowflake', 'trino', 'crate'].includes(engine);

/** Which entry of these lists speaks to a connection: databases with the same dialect may be quite different. */
export function engineOf(c: { driver: string; jdbc?: { driver: string } | null } | null | undefined): string {
  const id = c?.jdbc?.driver ?? c?.driver ?? '';
  const same: Record<string, string> = { postgresql: 'postgres', yugabyte: 'postgres', opengauss: 'postgres', kingbase: 'postgres', 'h2-server': 'h2', presto: 'trino' };
  return same[id] ?? id;
}
/** Databases whose sessions, or locks, Sonda knows how to read. */
export const hasSessions = (engine: string) => engine in SESSIONS;
export const hasLocks = (engine: string) => engine in WAITS || engine in HELD;
export const hasHeavy = (engine: string) => engine in HEAVY;
/** ClickHouse has no locks to show: it has mutations that wait in line. */
export const hasMutations = (engine: string) => engine === 'clickhouse';
/** What to do when the account can't see the locks. */
export const locksProblem = (engine: string, msg: string) =>
  engine === 'mysql' && /PROCESS|performance_schema|denied/i.test(msg)
    ? tr('Esta conta não pode ver as travas. O MySQL pede o privilégio PROCESS e leitura no performance_schema.', "This account can't see the locks. MySQL requires the PROCESS privilege and read access to performance_schema.")
    : msg;
/** ClickHouse keeps its own metrics over time, and the queries that draw them. */
export const hasCharts = (engine: string) => engine === 'clickhouse';

// Kept equal to application/accounts.rs, by a test there.
const ACCOUNTS = ['postgres', 'mysql', 'clickhouse', 'postgresql', 'oracle', 'sqlserver', 'h2', 'h2-server', 'hsqldb', 'firebird', 'yugabyte', 'opengauss', 'kingbase', 'redshift', 'hana', 'vertica', 'exasol', 'snowflake', 'db2'];
/** Databases whose accounts Sonda knows how to manage. */
export const hasAccounts = (c: { driver: string; jdbc?: { driver: string } | null } | null | undefined) => !!c && ACCOUNTS.includes(c.jdbc?.driver ?? c.driver);
