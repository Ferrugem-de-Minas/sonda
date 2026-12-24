/** Runs what the "create" window and the MCP wrote, and finds the options of its fields. */
import { traits } from '../../lib/traits';
import { rpc } from '../../api';
import type { Cell, SavedConnection } from '../../api/types';
import { catalog } from '../../state/catalog.svelte';
import { journal } from '../../state/journal.svelte';
import type { Field } from '../../lib/sql/newObject';

/** All of them or none, where the database allows it. */
export async function runAll(c: SavedConnection, statements: string[]): Promise<void> {
  const session = `create-${Date.now()}`;
  const begin = traits(c.driver).undoesStructure;
  const together = statements.length > 1 && !!begin;
  const run = async (sql: string) => {
    const at = Date.now();
    const rs = (await rpc('query', { id: c.id, session, sql, mode: 'exact', limit: 1 })).results[0];
    return { rs, at };
  };
  try {
    if (together) await run(begin);
    for (const sql of statements) {
      const { rs, at } = await run(sql);
      journal.remember({ sql, connId: c.id, at, ms: rs?.durationMs ?? 0, ok: !rs?.error });
      if (rs?.error) {
        if (together) await run('ROLLBACK').catch(() => {});
        throw new Error(rs.error.message);
      }
    }
    if (together) {
      const { rs } = await run('COMMIT');
      if (rs?.error) throw new Error(rs.error.message);
    }
  } finally {
    void rpc('closeSession', { id: c.id, session }).catch(() => {});
  }
}

/** The first column of a query, for lists of options; empty when it fails. */
export async function column(c: SavedConnection, sql: string): Promise<string[]> {
  const session = `options-${crypto.randomUUID()}`;
  try {
    const rs = (await rpc('query', { id: c.id, session, sql, mode: 'exact', limit: 2000 })).results[0];
    return rs?.error ? [] : (rs?.rows ?? []).map((r: Cell[]) => String(r[0]));
  } catch {
    return [];
  } finally {
    void rpc('closeSession', { id: c.id, session }).catch(() => {});
  }
}

const text = (t: string) => `'${t.replace(/'/g, "''")}'`;

export async function optionsOf(c: SavedConnection, schema: string, from: Field['from']): Promise<string[]> {
  switch (from) {
    case 'tables': {
      await catalog.loadObjects(c.id, schema);
      const l = catalog.objects[`${c.id}|${schema}`];
      return Array.isArray(l) ? l.filter((o) => ['table', 'partitioned', 'view', 'foreign'].includes(o.kind)).map((o) => o.name) : [];
    }
    case 'schemas':
      return (catalog.schemas[c.id] ?? []).map((s) => s.name);
    case 'roles':
      return traits(c.driver).rowSecurity ? column(c, "SELECT rolname FROM pg_roles WHERE rolname !~ '^pg_' ORDER BY 1") : [];
    case 'extensions':
      return column(c, 'SELECT name FROM pg_available_extensions WHERE installed_version IS NULL ORDER BY 1');
    case 'tablespaces':
      return column(c, 'SELECT spcname FROM pg_tablespace ORDER BY 1');
    case 'triggerFunctions':
      return column(c, `SELECT p.proname FROM pg_proc p JOIN pg_namespace n ON n.oid = p.pronamespace WHERE p.prorettype = 'trigger'::regtype AND n.nspname = ${text(schema)} ORDER BY 1`);
    default:
      return [];
  }
}
