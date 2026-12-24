/** What the tools share: finding and opening connections, running SQL and turning results into text. */
import { traits } from '../lib/traits';
import { invoke } from '@tauri-apps/api/core';
import { rpc } from '../api';
import { tr } from '../lib/i18n';
import { qualified } from '../lib/dialects.svelte';
import { catalog } from '../state/catalog.svelte';
import { connections } from '../state/connections.svelte';
import { loader } from '../state/loader.svelte';
import { editCount, type TableTab } from '../state/types';
import { ui } from '../state/ui.svelte';
import { workspace } from '../state/workspace.svelte';
import type { Cell, ColumnInfo, DbError, ObjectInfo, ResultSet, SavedConnection } from '../api/types';
import { DECLINED, find, hide, HIDDEN, hideText, type Args, type Call } from './bridge';

/** Plain data, without Svelte's proxies. */
export const plain = <T>(v: T): T => JSON.parse(JSON.stringify(v)) as T;
export const given = (o: Args): Args => Object.fromEntries(Object.entries(o).filter(([, v]) => v !== undefined));
export const message = (e: unknown) => String((e as Error)?.message ?? e);
export const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
/** For the confirmation window: long SQL is cut, and says so. */
export const sqlItem = (sql: string, max = 6000) => (sql.length > max ? `${sql.slice(0, max)}\n… ${tr(`e mais ${sql.length - max} caracteres`, `and ${sql.length - max} more characters`)}` : sql);

export const connection = (wanted: string): SavedConnection => find(connections.all, wanted, (c) => [c.id, c.name], 'connection');
/** How a connection is named in the window, with its server: names may mislead. */
export const label = (c: SavedConnection) => `${c.name} (${c.jdbc?.sources?.length ? c.jdbc.sources.map((s) => s.alias).join(' + ') : c.jdbc?.url ? hideText(c.jdbc.url) : traits(c.driver).file || (c.jdbc && c.file) ? c.file : `${c.host}${c.database ? `/${c.database}` : ''}`})`;

const opening = new Map<string, Promise<void>>();

/** Opens the connection if needed. A password that isn't saved is typed in the window. */
export async function open(wanted: string, call: Call): Promise<SavedConnection> {
  const c = connection(wanted);
  if (connections.servers[c.id]) return c;
  // Two reads at the same time share one attempt, and one password question.
  let attempt = opening.get(c.id);
  if (!attempt) {
    attempt = (async () => {
      let password: string | undefined;
      if (connections.needsPassword(c.id)) {
        ({ password } = await call.ask(tr(`Conectar em ${c.name}`, `Connect to ${c.name}`), [label(c)], tr('Conectar', 'Connect'), [{ key: 'password', label: tr('Senha do banco', 'Database password'), secret: true, optional: true }]));
      }
      if (!(await connections.connect(c.id, password))) throw new Error(`couldn't connect to "${c.name}": ${connections.connectErrors[c.id]}`);
    })().finally(() => opening.delete(c.id));
    opening.set(c.id, attempt);
  }
  await attempt;
  return c;
}

export function writable(c: SavedConnection) {
  if (c.readOnly) throw new Error(`"${c.name}" is a read-only connection; the user can change that in edit_connection`);
}

/** A value the app hid must never be written back over the real one. */
export function noHidden(value: unknown) {
  if (JSON.stringify(value)?.includes(HIDDEN)) throw new Error(`"${HIDDEN}" is a value the app hid; it can't be written`);
}

export const errorText = (e: DbError) => [e.message, e.code && `code ${e.code}`, e.position && `position ${e.position}`, e.detail, e.hint].filter(Boolean).join('; ');

const cell = (v: Cell, name: string) => {
  if (v === null) return 'NULL';
  const text = String(hide(v, name)).replace(/\t/g, ' ').replace(/\r?\n/g, '⏎');
  return text.length > 1000 ? `${text.slice(0, 1000)}… (${text.length} characters)` : text;
};

export const rowsText = (columns: string[], rows: Cell[][]) => [columns.join('\t'), ...rows.map((r) => r.map((v, i) => cell(v, columns[i])).join('\t'))].join('\n');

export function resultText(rs: ResultSet): string {
  if (rs.error) return `error: ${errorText(rs.error)}`;
  const said = rs.messages?.length ? `\nmessages:\n${hideText(rs.messages.join('\n'))}` : '';
  if (!rs.isQuery) return (rs.rowsAffected === null ? 'done' : `${rs.rowsAffected} row(s) affected`) + said;
  return `${rowsText(rs.columns.map((c) => c.name), rs.rows)}\n(${rs.rows.length} row(s)${rs.truncated ? `; there are more, use offset ${rs.offset + rs.rows.length}` : ''}, ${Math.round(rs.durationMs)} ms)${said}`;
}

export const fullName = (c: SavedConnection, schema: string, name: string) => qualified(schema, name, c.driver);

const READ = 'terminal:read';

/** Runs SQL that must only read. The database itself refuses writes, for functions that change data. */
export async function read(c: SavedConnection, sql: string, call: Call, opts: { schema?: string; limit?: number; offset?: number; mode?: string } = {}): Promise<ResultSet[]> {
  const wrap: [string[], string[]] = traits(c.driver).readOnly;
  // A session of its own: two reads at once would mix their transactions.
  const session = `${READ}:${crypto.randomUUID()}`;
  call.onCancel(() => void rpc('cancel', { id: c.id, session }).catch(() => {}));
  const run = async (text: string, mode: string) => (await rpc('query', { id: c.id, session, sql: text, mode, schema: opts.schema ?? null, limit: opts.limit ?? 100, offset: mode === 'all' && !opts.offset ? undefined : opts.offset })).results;
  try {
    for (const s of wrap[0]) {
      const [r] = await run(s, 'exact');
      if (r?.error) throw new Error(`couldn't open the read-only transaction: ${errorText(r.error)}`);
    }
    return await run(sql, opts.mode ?? 'all');
  } finally {
    for (const s of wrap[1]) await run(s, 'exact').catch(() => {});
    void rpc('closeSession', { id: c.id, session }).catch(() => {});
  }
}

/** The one result of a read, or its error. */
export async function readOne(c: SavedConnection, sql: string, call: Call, opts: { schema?: string; limit?: number; offset?: number } = {}): Promise<ResultSet> {
  const [rs] = await read(c, sql, call, { ...opts, mode: 'exact' });
  if (!rs) throw new Error('the database did not respond');
  if (rs.error) throw new Error(errorText(rs.error));
  return rs;
}

/** Rows as objects, by lower-case column name. */
export const records = (rs: ResultSet): Record<string, Cell>[] => rs.rows.map((r) => Object.fromEntries(rs.columns.map((c, i) => [c.name.toLowerCase(), r[i]])));

/** Runs one change the person already confirmed. */
export async function change(c: SavedConnection, sql: string, call: Call, schema?: string): Promise<ResultSet> {
  const session = 'terminal:change';
  call.onCancel(() => void rpc('cancel', { id: c.id, session }).catch(() => {}));
  try {
    const [rs] = (await rpc('query', { id: c.id, session, sql, mode: 'exact', limit: 100, schema: schema ?? null })).results;
    if (!rs) throw new Error('the database did not respond');
    if (rs.error) throw new Error(errorText(rs.error));
    return rs;
  } finally {
    void rpc('closeSession', { id: c.id, session }).catch(() => {});
  }
}

export async function object(c: SavedConnection, schema: string, name: string): Promise<ObjectInfo> {
  const list = await rpc('objects', { id: c.id, schema });
  // Functions with the same name and other arguments are one entry here.
  const same = list.filter((o) => o.name === name);
  if (same.length) return same[0];
  return find(list, name, (o) => [o.name], `object in ${schema}`);
}

/** After a change: the tree, and the tabs that show these tables. */
export function refresh(c: SavedConnection, schema: string, names: string[] = [], gone = false) {
  void catalog.loadObjects(c.id, schema, true);
  for (const n of names) delete catalog.tableCache[`${c.id}|${schema}|${n}`];
  for (const t of [...workspace.tabs]) {
    if (t.kind !== 'table' || t.connId !== c.id || t.schema !== schema || !names.includes(t.name)) continue;
    if (gone) workspace.closeTab(t.id);
    else reloadTab(t);
  }
}

/** What the person is editing stays on the screen. */
function reloadTab(t: TableTab) {
  if (!editCount(t.edits)) void loader.refreshTable(t);
}

/** After free SQL: every open table of the connection, because triggers and cascades reach tables the SQL doesn't name. */
export function refreshTables(c: SavedConnection) {
  for (const t of workspace.tabs) if (t.kind === 'table' && t.connId === c.id) reloadTab(t);
}

/** Replacing a file asks first. */
export async function target(path: string, call: Call) {
  if (await invoke<boolean>('path_exists', { path })) await call.confirm(tr('Substituir este arquivo?', 'Replace this file?'), [path], tr('Substituir', 'Replace'));
}

export const columnsOf = async (c: SavedConnection, schema: string, table: string, call: Call): Promise<ColumnInfo[]> => (await readOne(c, `SELECT * FROM ${fullName(c, schema, table)}`, call, { limit: 1 })).columns;
export { hideText };

/** Confirms a change; in production, what reaches a whole table also asks for its name to be typed. */
export async function confirmChange(c: SavedConnection, title: string, items: string[], yes: string, sql: string, call: Call): Promise<void> {
  const input = connections.isProduction(c.id) ? ui.typeToConfirm(c.id, await rpc('wipes', { sql, dialect: c.driver })) : undefined;
  if (!input) return call.confirm(title, items, yes);
  const typed = await call.ask(title, items, yes, [{ key: 'name', label: input.label, match: input.match }]);
  if (typed.name?.trim() !== input.match) throw new Error(DECLINED);
}
