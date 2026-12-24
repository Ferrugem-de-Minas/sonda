import { catalog } from '../../state/catalog.svelte';
import type { VirtualKey } from '../../state/types';
import type { TableDetails } from '../../api/types';
import { rpc } from '../../api';
import type { ErLink } from '../../api/generated/ErLink';

export type Incoming = ErLink;
const known = new Map<string, { at: number; links: Promise<ErLink[]> }>();

/** The foreign keys of a schema; read once a minute at most. */
export function linksOf(connId: string, schema: string): Promise<ErLink[]> {
  const key = `${connId}|${schema}`;
  let k = known.get(key);
  if (!k || Date.now() - k.at > 60_000) {
    k = { at: Date.now(), links: rpc('erModel', { id: connId, schema, views: false }).then((m) => m.links) };
    known.set(key, k);
    k.links.catch(() => known.delete(key));
  }
  return k.links;
}

/** The foreign keys of the schema that point to a table. */
export async function incoming(connId: string, schema: string, table: string): Promise<Incoming[]> {
  const mine = catalog.virtualKeys.filter((v) => v.connId === connId && v.schema === schema && v.to === table).map((v): Incoming => ({ name: '', from: v.from, fromColumns: [...v.fromColumns], to: v.to, toColumns: [...v.toColumns], optional: true, oneToOne: false }));
  return [...(await linksOf(connId, schema)).filter((l) => l.to === table), ...mine];
}

export interface ForeignKey {
  name: string;
  columns: string[];
  refSchema: string | null;
  refTable: string;
  refColumns: string[];
  onDelete?: string | null;
  /** Noted by the user; the database doesn't know it. */
  mine?: VirtualKey;
}

/** Where a table points to: the keys of the database and the ones the user noted. */
export function foreignKeys(connId: string, schema: string, table: string, d: TableDetails | null): ForeignKey[] {
  const real = (d?.constraints ?? []).flatMap((c): ForeignKey[] => (c.kind === 'foreign' && c.refTable ? [{ name: c.name, columns: c.columns, refSchema: c.refSchema, refTable: c.refTable, refColumns: c.refColumns.length ? c.refColumns : c.columns }] : []));
  return [...real, ...catalog.virtualKeys.filter((v) => v.connId === connId && v.schema === schema && v.from === table).map((v): ForeignKey => ({ name: v.fromColumns.join() + v.to, columns: v.fromColumns, refSchema: schema, refTable: v.to, refColumns: v.toColumns, mine: v }))];
}
