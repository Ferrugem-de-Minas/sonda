/** Tablespaces and filegroups: where each server keeps its tables on disk. */
import { quoteIdent } from '../dialects.svelte';
import { tr } from '../i18n';

/** Name, where, bytes in use, bytes set aside (when it differs), a fact, and whether it came with the server. */
export const SPACES: Record<string, string> = {
  postgres: `SELECT spcname AS name, NULLIF(pg_tablespace_location(oid), '') AS place, pg_tablespace_size(oid)::float8 AS used, NULL AS total, pg_get_userbyid(spcowner) AS fact, spcname IN ('pg_default', 'pg_global') AS builtin
FROM pg_tablespace ORDER BY 3 DESC`,
  mysql: `SELECT s.NAME AS name, (SELECT GROUP_CONCAT(f.FILE_NAME) FROM information_schema.FILES f WHERE f.TABLESPACE_NAME = s.NAME) AS place, s.FILE_SIZE AS used, NULL AS total, s.SPACE_TYPE AS fact, s.SPACE_TYPE <> 'General' OR s.NAME = 'mysql' AS builtin
FROM information_schema.INNODB_TABLESPACES s ORDER BY s.FILE_SIZE DESC LIMIT 200`,
  oracle: `SELECT t.tablespace_name AS name, (SELECT MIN(f.file_name) FROM dba_data_files f WHERE f.tablespace_name = t.tablespace_name) AS place,
  (SELECT SUM(f.bytes) FROM dba_data_files f WHERE f.tablespace_name = t.tablespace_name) - NVL((SELECT SUM(e.bytes) FROM dba_free_space e WHERE e.tablespace_name = t.tablespace_name), 0) AS used,
  (SELECT SUM(f.bytes) FROM dba_data_files f WHERE f.tablespace_name = t.tablespace_name) AS total,
  t.contents || ' ' || t.status AS fact, CASE WHEN t.tablespace_name IN ('SYSTEM', 'SYSAUX') OR t.contents <> 'PERMANENT' THEN 1 ELSE 0 END AS builtin
FROM dba_tablespaces t ORDER BY 4 DESC NULLS LAST`,
  sqlserver: `SELECT g.name AS name, MIN(f.physical_name) AS place, CAST(SUM(CAST(FILEPROPERTY(f.name, 'SpaceUsed') AS float)) * 8192 AS float) AS used, SUM(CAST(f.size AS float)) * 8192 AS total,
  CASE WHEN g.is_default = 1 THEN 'default' END AS fact, 1 AS builtin
FROM sys.filegroups g JOIN sys.database_files f ON f.data_space_id = g.data_space_id GROUP BY g.name, g.is_default ORDER BY 4 DESC`,
  db2: `SELECT tbsp_name AS name, CAST(NULL AS VARCHAR(10)) AS place, SUM(BIGINT(tbsp_used_pages) * tbsp_page_size) AS used, SUM(BIGINT(tbsp_total_pages) * tbsp_page_size) AS total, MAX(tbsp_type) AS fact,
  CASE WHEN tbsp_name LIKE 'SYS%' OR tbsp_name IN ('USERSPACE1', 'TEMPSPACE1') THEN 1 ELSE 0 END AS builtin
FROM TABLE(MON_GET_TABLESPACE('', -1)) GROUP BY tbsp_name ORDER BY 4 DESC`,
};
export const hasSpaces = (engine: string) => engine in SPACES;

export function dropSpaceSql(engine: string, driver: string, name: string, contents = false) {
  return `DROP TABLESPACE ${quoteIdent(name, driver)}${engine === 'oracle' && contents ? ' INCLUDING CONTENTS AND DATAFILES' : ''}`;
}

/** Takes a table to another tablespace. */
export function moveSql(engine: string, table: string, space: string, driver: string) {
  const to = quoteIdent(space, driver);
  if (engine === 'oracle') return `ALTER TABLE ${table} MOVE ONLINE TABLESPACE ${to}`;
  if (engine === 'mysql') return `ALTER TABLE ${table} TABLESPACE ${to}`;
  return `ALTER TABLE ${table} SET TABLESPACE ${to}`;
}
/** SQL Server has filegroups, which are not created or deleted here. */
export const areFilegroups = (engine: string) => engine === 'sqlserver';
export const canMove = (engine: string) => ['postgres', 'mysql', 'oracle'].includes(engine);
export const DROP_NOTE = () => tr('O servidor recusa se ainda houver tabelas nele.', 'The server refuses if there are still tables in it.');
