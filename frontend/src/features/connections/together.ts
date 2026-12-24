import { tr } from '../../lib/i18n';
import { placeParts, qualified, quoteIdent } from '../../lib/dialects.svelte';
import { app } from '../../state/app.svelte';
import type { JoinedConnection } from '../../api/generated/JoinedConnection';
import type { ConnectionConfig, SavedConnection } from '../../api/types';
import { drivers } from '../../state/drivers.svelte';
import { aliasFor } from './alias';

export const isJoined = (c: SavedConnection | null | undefined) => c?.jdbc?.driver === 'trevo';

/** The saved connection that already joins these, and only these. */
export const joinOf = (list: SavedConnection[]) => app.connections.find((c) => isJoined(c) && c.jdbc?.sources?.length === list.length && list.every((s) => c.jdbc?.sources?.some((x) => x.connectionId === s.id)));

/** `A + B + C`, and with more than that `A + B + 3`. */
const nameOf = (list: SavedConnection[]) => (list.length > 3 ? [...list.slice(0, 2).map((c) => c.name), list.length - 2] : list.map((c) => c.name)).join(' + ');

/** The names these connections would have in the SQL, in order. */
export function aliasesOf(list: SavedConnection[]) {
  const out: string[] = [];
  for (const c of list) out.push(aliasFor(c.name, out));
  return out;
}

/**
 * An editor where these databases can be used in the same query. The first time it creates the connection that
 * joins them, which only reads; if that fails, its dialog opens filled in, to be corrected.
 */
export async function queryTogether(list: SavedConnection[]) {
  const joined = joinOf(list);
  if (joined) {
    app.activeConnId = joined.id;
    if (await app.ensureConnected(joined.id)) app.newSqlTab(joined.id);
    return;
  }
  // A password that isn't saved is asked once, by its own connection.
  const locked = list.find((c) => app.needsPassword(c.id) && !app.servers[c.id]);
  if (locked) {
    app.notify(tr(`Entre em ${locked.name} e escolha de novo “Consultar juntos”.`, `Sign in to ${locked.name} and choose “Query together” again.`), 'info');
    app.dialog = { kind: 'password', connId: locked.id };
    return;
  }
  const aliases = aliasesOf(list);
  const sources: JoinedConnection[] = list.map((c, i) => ({ alias: aliases[i], connectionId: c.id, writable: false }));
  const environment = list.some((c) => c.environment === 'production') ? ('production' as const) : (list[0].environment ?? 'none');
  const project = list.every((c) => c.project === list[0].project) ? (list[0].project ?? '') : '';
  const config: Partial<ConnectionConfig> = { name: nameOf(list), driver: 'ansi', environment, project, noPassword: true, jdbc: { driver: 'trevo', url: null, properties: {}, sources } };
  let made: SavedConnection | null = null;
  try {
    if (!drivers.list.length) await drivers.load();
    await drivers.following('trevo', async () => {});
    made = await app.saveConnection({ id: '', host: '', port: 0, user: '', password: null, database: '', file: null, savePassword: true, readOnly: false, ssh: null, folder: '', ...config } as ConnectionConfig);
    if (await app.connect(made.id)) {
      app.newSqlTab(made.id);
      return;
    }
  } catch (e) {
    app.notify(String((e as Error).message ?? e), 'error');
  }
  if (made) await app.deleteConnection(made.id).catch(() => {});
  app.dialog = { kind: 'connection', config };
}

/** The schema of a joined database that its short name, `alias.table`, reaches. */
export function isDefaultSchema(c: SavedConnection, schema: string) {
  const [alias, ...rest] = placeParts(schema);
  const source = app.conn(c.jdbc?.sources?.find((s) => s.alias === alias)?.connectionId ?? '');
  if (!source || rest.length !== 1) return false;
  const is = { postgres: 'public', sqlite: 'main' }[source.driver as string] ?? (['mysql', 'clickhouse'].includes(source.driver) && !source.jdbc ? source.database : '');
  return !!is && rest[0] === is;
}

/** How a table is written in the FROM of a connection. */
export function nameIn(c: SavedConnection, schema: string, table: string, current?: string) {
  if (!isJoined(c)) return schema === current || c.driver === 'sqlite' ? quoteIdent(table, c.driver) : qualified(schema, table, c.driver);
  const parts = placeParts(schema);
  // Trevo reads names as PostgreSQL does: only the odd ones need quotes.
  return [...(isDefaultSchema(c, schema) ? parts.slice(0, 1) : parts), table].map((p) => quoteIdent(p, 'postgres')).join('.');
}

export interface DraggedTable {
  connId: string;
  schema: string;
  name: string;
}

/** What a table dragged from the tree becomes in an editor, or why it can't be used there. */
export function droppedName(t: DraggedTable, connId: string, current?: string): { text: string } | { problem: string } {
  const c = app.conn(connId);
  const from = app.conn(t.connId);
  if (!c || !from) return { problem: '' };
  if (c.id === from.id) return { text: nameIn(c, t.schema, t.name, current) };
  const source = isJoined(c) ? c.jdbc?.sources?.find((s) => s.connectionId === from.id) : undefined;
  if (source) {
    const known = (app.schemas[c.id] ?? []).map((s) => s.name).find((s) => {
      const p = placeParts(s);
      return p[0] === source.alias && p.slice(1).join('.') === placeParts(t.schema).join('.');
    });
    return { text: nameIn(c, known ?? `${source.alias}.${t.schema}`, t.name) };
  }
  return { problem: tr(`${t.name} é de ${from.name}, e este editor é de ${c.name}. Para usar os dois na mesma consulta, escolha as conexões na árvore com Ctrl+clique e use “Consultar juntos”.`, `${t.name} belongs to ${from.name}, and this editor to ${c.name}. To use both in one query, pick the connections in the tree with Ctrl+click and use “Query together”.`) };
}
