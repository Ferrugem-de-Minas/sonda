import { traits } from '../../lib/traits';
import { tr } from '../../lib/i18n';
import { placeParts, qualified, quoteIdent, isJoined } from '../../lib/dialects.svelte';
import { catalog } from '../../state/catalog.svelte';
import { connections } from '../../state/connections.svelte';
import { ui } from '../../state/ui.svelte';
import { workspace } from '../../state/workspace.svelte';
import type { JoinedConnection } from '../../api/generated/JoinedConnection';
import type { ConnectionConfig, SavedConnection } from '../../api/types';
import { drivers } from '../../state/drivers.svelte';
import { aliasFor } from './alias';


/** The saved connection that already joins these, and only these. */
export const joinOf = (list: SavedConnection[]) => connections.all.find((c) => isJoined(c) && c.jdbc?.sources?.length === list.length && list.every((s) => c.jdbc?.sources?.some((x) => x.connectionId === s.id)));

/** `A + B + C`, and with more than that `A + B + 3`. */
const nameOf = (list: SavedConnection[]) => (list.length > 3 ? [...list.slice(0, 2).map((c) => c.name), list.length - 2] : list.map((c) => c.name)).join(' + ');

/** The names these connections would have in the SQL, in order. */
export function aliasesOf(list: SavedConnection[]) {
  const out: string[] = [];
  for (const c of list) out.push(aliasFor(c.name, out));
  return out;
}

/** An editor where these databases can be used in the same query. */
export async function queryTogether(list: SavedConnection[]) {
  const c = await joinTogether(list);
  if (c) workspace.newSqlTab(c.id);
}

/**
 * The open connection that joins these databases. The first time it is created, and only reads; if that
 * fails, its dialog opens filled in, to be corrected.
 */
export async function joinTogether(list: SavedConnection[]): Promise<SavedConnection | null> {
  const joined = joinOf(list);
  if (joined) {
    connections.activeId = joined.id;
    return (await connections.ensureConnected(joined.id)) ? joined : null;
  }
  // A password that isn't saved is asked once, by its own connection.
  const locked = list.find((c) => connections.needsPassword(c.id) && !connections.servers[c.id]);
  if (locked) {
    ui.notify(tr(`Entre em ${locked.name} e escolha de novo “Consultar juntos”.`, `Sign in to ${locked.name} and choose “Query together” again.`), 'info');
    ui.dialog = { kind: 'password', connId: locked.id };
    return null;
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
    made = await connections.save({ id: '', host: '', port: 0, user: '', password: null, database: '', file: null, savePassword: true, readOnly: false, ssh: null, folder: '', ...config } as ConnectionConfig);
    if (await connections.connect(made.id)) return made;
  } catch (e) {
    ui.notify(String((e as Error).message ?? e), 'error');
  }
  if (made) await connections.remove(made.id).catch(() => {});
  ui.dialog = { kind: 'connection', config };
  return null;
}

/** The schema of a joined database that its short name, `alias.table`, reaches. */
export function isDefaultSchema(c: SavedConnection, schema: string) {
  const [alias, ...rest] = placeParts(schema);
  const source = connections.get(c.jdbc?.sources?.find((s) => s.alias === alias)?.connectionId ?? '');
  if (!source || rest.length !== 1) return false;
  const is = traits(source.driver).mainSchema ?? (traits(source.driver).schemaIsDatabase && !source.jdbc ? source.database : '');
  return !!is && rest[0] === is;
}

/** How a table is written in the FROM of a connection. */
export function nameIn(c: SavedConnection, schema: string, table: string, current?: string) {
  if (!isJoined(c)) return schema === current || traits(c.driver).file ? quoteIdent(table, c.driver) : qualified(schema, table, c.driver);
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
  const c = connections.get(connId);
  const from = connections.get(t.connId);
  if (!c || !from) return { problem: '' };
  if (c.id === from.id) return { text: nameIn(c, t.schema, t.name, current) };
  const source = isJoined(c) ? c.jdbc?.sources?.find((s) => s.connectionId === from.id) : undefined;
  if (source) {
    const known = (catalog.schemas[c.id] ?? []).map((s) => s.name).find((s) => {
      const p = placeParts(s);
      return p[0] === source.alias && p.slice(1).join('.') === placeParts(t.schema).join('.');
    });
    return { text: nameIn(c, known ?? `${source.alias}.${t.schema}`, t.name) };
  }
  return { problem: tr(`${t.name} é de ${from.name}, e este editor é de ${c.name}. Para usar os dois na mesma consulta, escolha as conexões na árvore com Ctrl+clique e use “Consultar juntos”.`, `${t.name} belongs to ${from.name}, and this editor to ${c.name}. To use both in one query, pick the connections in the tree with Ctrl+click and use “Query together”.`) };
}
