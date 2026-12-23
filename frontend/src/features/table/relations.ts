import { rpc } from '../../api';
import type { ErLink } from '../../api/generated/ErLink';

export type Incoming = ErLink;
const known = new Map<string, { at: number; links: Promise<ErLink[]> }>();

/** The foreign keys of the schema that point to a table; read once a minute at most. */
export async function incoming(connId: string, schema: string, table: string): Promise<Incoming[]> {
  const key = `${connId}|${schema}`;
  let k = known.get(key);
  if (!k || Date.now() - k.at > 60_000) {
    k = { at: Date.now(), links: rpc('erModel', { id: connId, schema, views: false }).then((m) => m.links) };
    known.set(key, k);
    k.links.catch(() => known.delete(key));
  }
  return (await k.links).filter((l) => l.to === table);
}
