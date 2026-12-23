/** SQL that removes, empties and renames objects, for the tree and the MCP. */
import { overJdbc, placeParts, qualified, quoteIdent } from '../../lib/dialects.svelte';
import type { ObjectInfo } from '../../api/types';

/** The kinds that can be dropped, with the word each one uses. */
export const DROP: Record<string, string> = { table: 'TABLE', partitioned: 'TABLE', view: 'VIEW', matview: 'MATERIALIZED VIEW', dictionary: 'DICTIONARY', foreign: 'FOREIGN TABLE', function: 'FUNCTION', procedure: 'PROCEDURE', sequence: 'SEQUENCE', trigger: 'TRIGGER', package: 'PACKAGE', synonym: 'SYNONYM', type: 'TYPE', event: 'EVENT', extension: 'EXTENSION' };

type Target = Pick<ObjectInfo, 'name' | 'kind'> & { detail?: string | null };
const full = (driver: string, schema: string, name: string) => qualified(schema, name, driver);

export function canDrop(driver: string, kind: string) {
  if (!(kind in DROP)) return false;
  if (kind === 'extension') return driver === 'postgres';
  if (kind === 'event') return driver === 'mysql';
  if (kind === 'dictionary') return driver === 'clickhouse';
  if (driver === 'mysql' || driver === 'sqlite') return kind !== 'matview' && kind !== 'sequence' && kind !== 'type';
  return true;
}

const TABLES = ['table', 'partitioned'];
export function canRename(driver: string, kind: string, product?: string) {
  if (product === 'firebird') return false;
  switch (driver) {
    case 'postgres':
      return [...TABLES, 'view', 'matview', 'foreign', 'sequence', 'type', 'function', 'procedure'].includes(kind);
    case 'mysql':
      return [...TABLES, 'view'].includes(kind);
    case 'clickhouse':
      return [...TABLES, 'view', 'matview', 'dictionary'].includes(kind);
    default:
      return TABLES.includes(kind);
  }
}

/** A PostgreSQL routine is told apart by its arguments. */
const args = (driver: string, o: Target) => (driver === 'postgres' && (o.kind === 'function' || o.kind === 'procedure') ? `(${o.detail ?? ''})` : '');

/** `ddl` is the trigger's own code, which says the table PostgreSQL asks for. */
export function dropSql(driver: string, schema: string, o: Target, ddl?: string | null) {
  const word = driver === 'clickhouse' && o.kind === 'matview' ? 'VIEW' : DROP[o.kind];
  if (o.kind === 'extension') return `DROP EXTENSION ${quoteIdent(o.name, driver)};`;
  if (o.kind === 'trigger' && driver === 'postgres') {
    const on = /\bON\s+((?:"(?:[^"]|"")+"|[\w$]+)(?:\.(?:"(?:[^"]|"")+"|[\w$]+))?)/i.exec(ddl ?? '')?.[1];
    if (!on) throw new Error(`no table in the code of the trigger ${o.name}`);
    return `DROP TRIGGER ${quoteIdent(o.name, driver)} ON ${on};`;
  }
  if (driver === 'clickhouse' && o.kind === 'function') return `DROP FUNCTION ${quoteIdent(o.name, driver)};`;
  // SQL Server refuses the database in front of anything that is not a table.
  const parts = placeParts(schema);
  if (driver === 'sqlserver' && !TABLES.includes(o.kind) && parts.length > 1) {
    return `USE ${quoteIdent(parts[0], driver)};\nDROP ${word} ${quoteIdent(parts[1], driver)}.${quoteIdent(o.name, driver)};`;
  }
  return `DROP ${word} ${full(driver, schema, o.name)}${args(driver, o)};`;
}

export function emptySql(driver: string, schema: string, o: Target) {
  // Deleting row by row is the only way every database behind a driver has.
  if (driver === 'sqlite' || driver === 'ansi') return `DELETE FROM ${full(driver, schema, o.name)};`;
  return `TRUNCATE TABLE ${full(driver, schema, o.name)};`;
}

// Kept in step with `rename_table` in domain/flavor.rs.
const RENAME_TABLE = ['db2', 'derby', 'derby-server', 'informix', 'hana', 'exasol'];
const RENAME_WHOLE = ['teradata', 'cubrid'];
const RENAME_TO_WHOLE = ['snowflake', 'trino', 'presto', 'databricks', 'spark'];
export function renameSql(driver: string, schema: string, o: Target, to: string, product = '') {
  const at = full(driver, schema, o.name);
  if (RENAME_TABLE.includes(product)) return `RENAME TABLE ${at} TO ${quoteIdent(to, driver)};`;
  if (RENAME_WHOLE.includes(product)) return `RENAME TABLE ${at} TO ${full(driver, schema, to)};`;
  if (RENAME_TO_WHOLE.includes(product)) return `ALTER TABLE ${at} RENAME TO ${full(driver, schema, to)};`;
  if (driver === 'mysql' || driver === 'clickhouse') return `RENAME ${o.kind === 'dictionary' ? 'DICTIONARY' : 'TABLE'} ${full(driver, schema, o.name)} TO ${full(driver, schema, to)};`;
  if (driver === 'sqlserver') {
    const [db] = placeParts(schema).length > 1 ? placeParts(schema) : [''];
    return `EXEC ${db ? `${quoteIdent(db, driver)}..` : ''}sp_rename N'${qualified(placeParts(schema).pop() ?? '', o.name, driver).replace(/'/g, "''")}', N'${to.replace(/'/g, "''")}';`;
  }
  return `ALTER ${driver === 'postgres' ? (DROP[o.kind] ?? 'TABLE') : 'TABLE'} ${full(driver, schema, o.name)}${args(driver, o)} RENAME TO ${quoteIdent(to, driver)};`;
}

/** Objects whose code can be changed and run again. */
export const editableCode = (driver: string, kind: string) =>
  driver === 'sqlite' ? ['view', 'trigger'].includes(kind) : ['function', 'procedure', 'trigger', 'package', 'view', 'matview'].includes(kind) && !(overJdbc(driver) && !['oracle', 'sqlserver'].includes(driver) && kind !== 'view');
