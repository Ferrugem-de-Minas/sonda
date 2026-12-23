/** SQL that removes, empties and renames objects, for the tree and the MCP. */
import { overJdbc, qualified, quoteIdent } from '../../lib/dialects.svelte';
import type { ObjectInfo } from '../../api/types';

/** The kinds that can be dropped and renamed, with the word each one uses. */
export const DROP: Record<string, string> = { table: 'TABLE', partitioned: 'TABLE', view: 'VIEW', matview: 'MATERIALIZED VIEW', dictionary: 'DICTIONARY', foreign: 'FOREIGN TABLE', function: 'FUNCTION', procedure: 'PROCEDURE', sequence: 'SEQUENCE', trigger: 'TRIGGER', package: 'PACKAGE', synonym: 'SYNONYM', type: 'TYPE', event: 'EVENT', extension: 'EXTENSION' };

type Target = Pick<ObjectInfo, 'name' | 'kind'>;
const full = (driver: string, schema: string, name: string) => qualified(schema, name, driver);

export const dropSql = (driver: string, schema: string, o: Target) =>
  `DROP ${driver === 'clickhouse' && o.kind === 'matview' ? 'VIEW' : DROP[o.kind]} ${full(driver, schema, o.name)};`;

export const emptySql = (driver: string, schema: string, o: Target) =>
  driver === 'sqlite' ? `DELETE FROM ${full(driver, schema, o.name)};` : `TRUNCATE TABLE ${full(driver, schema, o.name)};`;

export function renameSql(driver: string, schema: string, o: Target, to: string) {
  if (driver === 'mysql' || driver === 'clickhouse') return `RENAME ${o.kind === 'dictionary' ? 'DICTIONARY' : 'TABLE'} ${full(driver, schema, o.name)} TO ${full(driver, schema, to)};`;
  if (driver === 'sqlserver') return `EXEC sp_rename N'${full(driver, schema, o.name).replace(/'/g, "''")}', N'${to.replace(/'/g, "''")}';`;
  return `ALTER ${driver === 'postgres' ? (DROP[o.kind] ?? 'TABLE') : 'TABLE'} ${full(driver, schema, o.name)} RENAME TO ${quoteIdent(to, driver)};`;
}
