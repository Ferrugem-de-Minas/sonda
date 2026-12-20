/** SQL that removes, empties and renames objects, for the tree and the MCP. */
import { quoteIdent } from '../../state/app.svelte';
import type { ObjectInfo } from '../../api/types';

/** The kinds that can be dropped and renamed, with the word each one uses. */
export const DROP: Record<string, string> = { table: 'TABLE', partitioned: 'TABLE', view: 'VIEW', matview: 'MATERIALIZED VIEW', dictionary: 'DICTIONARY', foreign: 'FOREIGN TABLE' };

type Target = Pick<ObjectInfo, 'name' | 'kind'>;
const full = (driver: string, schema: string, name: string) => `${quoteIdent(schema, driver)}.${quoteIdent(name, driver)}`;

export const dropSql = (driver: string, schema: string, o: Target) =>
  `DROP ${driver === 'clickhouse' && o.kind === 'matview' ? 'VIEW' : DROP[o.kind]} ${full(driver, schema, o.name)};`;

export const emptySql = (driver: string, schema: string, o: Target) =>
  driver === 'sqlite' ? `DELETE FROM ${full(driver, schema, o.name)};` : `TRUNCATE TABLE ${full(driver, schema, o.name)};`;

export function renameSql(driver: string, schema: string, o: Target, to: string) {
  if (driver === 'mysql' || driver === 'clickhouse') return `RENAME ${o.kind === 'dictionary' ? 'DICTIONARY' : 'TABLE'} ${full(driver, schema, o.name)} TO ${full(driver, schema, to)};`;
  return `ALTER ${driver === 'postgres' ? (DROP[o.kind] ?? 'TABLE') : 'TABLE'} ${full(driver, schema, o.name)} RENAME TO ${quoteIdent(to, driver)};`;
}
