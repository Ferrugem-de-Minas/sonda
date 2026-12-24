import { tr } from '../../lib/i18n';
import { placeParts, qualified, quoteIdent } from '../../lib/dialects.svelte';
import { app } from '../../state/app.svelte';
import type { JoinedConnection } from '../../api/generated/JoinedConnection';
import type { SavedConnection } from '../../api/types';
import { aliasFor } from './alias';

export const isJoined = (c: SavedConnection | null | undefined) => c?.jdbc?.driver === 'trevo';

/** The saved connection that already joins all of these. */
export const joinOf = (list: SavedConnection[]) => app.connections.find((c) => isJoined(c) && list.every((s) => c.jdbc?.sources?.some((x) => x.connectionId === s.id)));

/** An editor where these databases can be used in the same query, or the dialog that creates its connection. */
export async function queryTogether(list: SavedConnection[]) {
  const joined = joinOf(list);
  if (joined) {
    app.activeConnId = joined.id;
    if (await app.ensureConnected(joined.id)) app.newSqlTab(joined.id);
    return;
  }
  const sources: JoinedConnection[] = [];
  for (const c of list) sources.push({ alias: aliasFor(c.name, sources.map((s) => s.alias)), connectionId: c.id, writable: false });
  const environment = list.some((c) => c.environment === 'production') ? ('production' as const) : undefined;
  app.dialog = { kind: 'connection', config: { name: list.map((c) => c.name).join(' + '), driver: 'ansi', environment, jdbc: { driver: 'trevo', url: null, properties: {}, sources } } };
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
