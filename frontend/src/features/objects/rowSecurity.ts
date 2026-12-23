/** PostgreSQL's row security: what a table has and the statements that change it. */
import { qualified, quoteIdent } from '../../lib/dialects.svelte';
import type { Cell } from '../../api/types';

const text = (t: string) => `'${t.replace(/'/g, "''")}'`;

export const STATE_SQL = (schema: string, table: string) => `SELECT c.relrowsecurity AS enabled, c.relforcerowsecurity AS forced
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE n.nspname = ${text(schema)} AND c.relname = ${text(table)}`;

export const POLICIES_SQL = (schema: string, table: string) => `SELECT policyname AS name, permissive = 'PERMISSIVE' AS permissive, cmd AS command, array_to_string(roles, ', ') AS roles, qual AS "using", with_check AS "check"
FROM pg_policies WHERE schemaname = ${text(schema)} AND tablename = ${text(table)} ORDER BY policyname`;

export interface Policy {
  name: string;
  permissive: boolean;
  command: string;
  roles: string;
  using: string | null;
  check: string | null;
}
export const policiesOf = (rows: Cell[][]): Policy[] => rows.map((r) => ({ name: String(r[0]), permissive: r[1] === true, command: String(r[2]), roles: String(r[3]), using: r[4] == null ? null : String(r[4]), check: r[5] == null ? null : String(r[5]) }));

export type Switch = 'enable' | 'disable' | 'force' | 'no_force';
export const switchSql = (schema: string, table: string, what: Switch) => `ALTER TABLE ${qualified(schema, table, 'postgres')} ${what === 'no_force' ? 'NO FORCE' : what.toUpperCase()} ROW LEVEL SECURITY`;
export const dropPolicySql = (schema: string, table: string, name: string) => `DROP POLICY ${quoteIdent(name, 'postgres')} ON ${qualified(schema, table, 'postgres')}`;
