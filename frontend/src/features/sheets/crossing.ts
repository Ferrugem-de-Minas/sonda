/** What the crossing window and its terminal tool do with a spreadsheet and a table of another database. */
import { rpc } from '../../api';
import type { SavedConnection } from '../../api/types';
import { tr } from '../../lib/i18n';
import { countSql, type Cross, type Show } from '../../lib/sql/cross';
import { joinHints } from '../../lib/sql/joins';
import { connections } from '../../state/connections.svelte';
import { sheets } from '../../state/sheets.svelte';
import { droppedName, joinTogether } from '../connections/together';

export interface Wanted {
  /** The table of the spreadsheet. */
  table: string;
  key: string;
  connId: string;
  schema: string;
  other: string;
  columns: string[];
  otherKey: string;
  show: Show;
  loose: boolean;
}

/** The columns that seem to be the same thing on both sides: what their names say. */
export function guessKeys(table: string, mine: string[], other: string, columns: string[]): [string, string] | null {
  const same = mine.flatMap((m) => columns.filter((c) => c.toLowerCase() === m.toLowerCase()).map((c) => [m, c] as [string, string]));
  const document = same.find(([m]) => /cpf|cnpj|cod|e[-_]?mail|sku|ean|chave|key/i.test(m));
  if (document) return document;
  // Documents have a different name in each place.
  const kinds = [/cpf|cnpj|documento|document|tax_?id/i, /e[-_ ]?mail/i, /phone|telefone|celular|fone/i, /sku|ean|gtin|barcode|cod.*barra/i];
  for (const k of kinds) {
    const [m, c] = [mine.find((x) => k.test(x)), columns.find((x) => k.test(x))];
    if (m && c) return [m, c];
  }
  const a = { id: 'sheet', name: table, columns: mine };
  const b = { id: 'other', name: other, columns };
  const hint = joinHints([{ names: ['b'], called: 'b' }, { names: ['s'], called: 's' }], (n) => (n[0] === 's' ? a : b), [], (c) => c)[0]?.text.match(/^s\.(\S+) = b\.(\S+)$/);
  return hint ? [hint[1], hint[2]] : (same[0] ?? null);
}

/** The connection that joins the two, already open, and what to ask it. Null when the person has to finish opening it. */
export async function crossing(w: Wanted): Promise<{ joined: SavedConnection; cross: Cross } | null> {
  const c = connections.get(w.connId);
  const fields = sheets.get(w.table)?.spec.fields;
  if (!fields) throw new Error(tr(`Não encontrei o arquivo ${w.table}.`, `Couldn't find the file ${w.table}.`));
  const own = await sheets.connection();
  const joined = c && (await joinTogether([connections.get(own.id)!, c]));
  if (!joined) return null;
  const name = (id: string, s: string, t: string) => {
    const d = droppedName({ connId: id, schema: s, name: t }, joined.id);
    if ('problem' in d) throw new Error(d.problem);
    return d.text;
  };
  return {
    joined,
    cross: {
      sheet: { table: name(own.id, 'main', w.table), columns: fields.map((f) => f.name), key: w.key, types: Object.fromEntries(fields.map((f) => [f.name, f.type])) },
      other: { table: name(w.connId, w.schema, w.other), columns: w.columns, key: w.otherKey },
      show: w.show,
      loose: w.loose,
      words: [tr('achou', 'found'), tr('não achou', 'missing')],
      title: tr('situacao', 'situation'),
    },
  };
}

export interface Counts {
  total: number;
  /** Lines with a match comparing the keys as they are, and only by what matters in them. */
  exact: number;
  loose: number;
}
export async function countMatches(joined: SavedConnection, cross: Cross): Promise<Counts> {
  const session = 'sonda:cross';
  const one = async (loose: boolean) => {
    const { results } = await rpc('query', { id: joined.id, session, sql: countSql({ ...cross, loose }), mode: 'exact', schema: null, limit: 1 });
    if (results[0]?.error) throw new Error(results[0].error.message);
    return results[0].rows[0].map(Number);
  };
  try {
    const [total, exact] = await one(false);
    return { total, exact, loose: (await one(true))[1] };
  } finally {
    void rpc('closeSession', { id: joined.id, session }).catch(() => {});
  }
}
