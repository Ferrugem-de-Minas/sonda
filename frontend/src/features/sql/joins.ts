/** Suggests the condition of a JOIN, from the keys of the database or from the names of the columns. */

export interface TableRef {
  /** `schema`, `table`, as written. */
  names: string[];
  /** How the query calls it: its alias, or its own name. */
  called: string;
}
export interface JoinTable {
  /** Tells tables apart: connection, schema and name. */
  id: string;
  name: string;
  columns: string[];
}
export interface JoinKey {
  from: string;
  fromColumns: string[];
  to: string;
  toColumns: string[];
}
export interface JoinHint {
  text: string;
  sure: boolean;
}

const PART = '(?:"(?:[^"]|"")+"|`[^`]+`|\\[[^\\]]+\\]|[\\p{L}_][\\p{L}\\p{N}_$#]*)';
const NAME = `${PART}(?:\\s*\\.\\s*${PART})*`;
const NOT_ALIAS = new Set('on using where join left right inner full outer cross natural lateral group order having limit offset union intersect except fetch window for set returning values select tablesample final prewhere sample array global any asof qualify start connect'.split(' '));

/** The same text with comments and quoted texts blanked, so that nothing in them looks like SQL. */
export const blank = (sql: string) => sql.replace(/--[^\n]*|\/\*[\s\S]*?(?:\*\/|$)|'(?:[^']|'')*(?:'|$)/g, (m) => m.replace(/[^\n]/g, ' '));

const plain = (part: string) => (/^["`[]/.test(part) ? part.slice(1, -1).replace(/""/g, '"') : part);

/** The tables that a piece of SQL has read so far. */
export function tablesOf(sql: string): TableRef[] {
  const out: TableRef[] = [];
  const bare = new Map<TableRef, string>();
  const twins: [TableRef, string][] = [];
  const text = blank(sql);
  const table = new RegExp(`(?:\\b(?:from|join)|,)\\s+(${NAME})(?:\\s+(?:as\\s+)?(${PART}))?`, 'giu');
  for (let m = table.exec(text); m; m = table.exec(text)) {
    // A comma separates tables only in the FROM.
    if (m[0][0] === ',' && !/\bfrom\b(?![\s\S]*\b(?:where|group|order|having|select|on|limit|set)\b)/i.test(text.slice(0, m.index))) {
      table.lastIndex = m.index + 1;
      continue;
    }
    const names = [...m[1].matchAll(new RegExp(PART, 'gu'))].map((x) => plain(x[0]));
    const alias = m[2] && !NOT_ALIAS.has(m[2].toLowerCase()) ? m[2] : null;
    const own = [...m[1].matchAll(new RegExp(PART, 'gu'))].at(-1)![0];
    out.push({ names, called: alias ?? own });
    if (!alias) bare.set(out.at(-1)!, m[1].replace(/\s+/g, ''));
  }
  // Two tables with the same name and no alias are told apart by the whole name.
  for (const [t, whole] of bare) if (out.some((o) => o !== t && o.called.toLowerCase() === t.called.toLowerCase())) twins.push([t, whole]);
  for (const [t, whole] of twins) t.called = whole;
  return out;
}

/** Where a condition can be written now: after `JOIN table alias ON`, or while typing that ON. */
export function joinSpot(before: string): { sql: string; typed: string; on: boolean } | null {
  const text = blank(before);
  const sql = text.slice(text.lastIndexOf(';') + 1);
  const m = new RegExp(`\\bjoin\\s+${NAME}(?:\\s+(?:as\\s+)?${PART})?\\s+(on\\s+([\\p{L}\\p{N}_.]*)|on?)$`, 'iu').exec(sql);
  if (!m) return null;
  const on = m[2] !== undefined;
  return { sql: sql.slice(0, sql.length - m[1].length), typed: on ? m[2] : m[1], on };
}

const fold = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
/** A table name and its likely singulars: `clientes` → `cliente`, `categories` → `category`. */
function singulars(name: string): string[] {
  const n = fold(name);
  return [n, n.replace(/s$/, ''), n.replace(/es$/, ''), n.replace(/ies$/, 'y'), n.replace(/oes$/, 'ao'), n.replace(/ns$/, 'm'), n.replace(/ais$/, 'al')];
}
const TELLING = /(^|_)(id|uuid|cpf|cnpj|email|sku|cod|codigo|code|key)(_|$)/;

function guesses(a: JoinTable, b: JoinTable): [string, string][] {
  const out: [string, string][] = [];
  const points = (x: JoinTable, y: JoinTable) => {
    const names = singulars(y.name);
    const id = y.columns.find((c) => fold(c) === 'id');
    for (const c of x.columns) {
      const f = fold(c);
      const of = /^(.+?)_?(?:id|uuid)$/.exec(f)?.[1] ?? /^(?:id|cod|codigo)_(.+)$/.exec(f)?.[1];
      if (!of || !names.includes(of)) continue;
      const there = y.columns.find((k) => fold(k) === f) ?? id;
      if (there) out.push([c, there]);
    }
  };
  points(a, b);
  const back = out.length;
  points(b, a);
  for (let i = back; i < out.length; i++) out[i] = [out[i][1], out[i][0]];
  // `id` in both means nothing by itself.
  for (const c of a.columns) {
    const f = fold(c);
    const same = f !== 'id' && f !== 'uuid' && TELLING.test(f) ? b.columns.find((k) => fold(k) === f) : undefined;
    if (same) out.push([c, same]);
  }
  // The same table in two places: the same row may have the same `id`.
  if (fold(a.name) === fold(b.name) && a.id !== b.id) {
    const id = a.columns.find((c) => fold(c) === 'id');
    const there = b.columns.find((c) => fold(c) === 'id');
    if (id && there) out.push([id, there]);
  }
  return out;
}

/** The conditions that join the last table to the ones before it, best first. */
export function joinHints(refs: TableRef[], find: (names: string[]) => JoinTable | null, keys: JoinKey[], quote: (column: string) => string): JoinHint[] {
  const last = refs.at(-1);
  const mine = last && find(last.names);
  if (!last || !mine) return [];
  const sure: JoinHint[] = [];
  const maybe: JoinHint[] = [];
  const pair = (other: TableRef, cols: [string, string][]) => cols.map(([a, b]) => `${last.called}.${quote(a)} = ${other.called}.${quote(b)}`).join(' AND ');
  for (const other of refs.slice(0, -1).reverse()) {
    const theirs = find(other.names);
    if (!theirs || other.called === last.called) continue;
    for (const k of keys) {
      if (k.from === mine.id && k.to === theirs.id) sure.push({ text: pair(other, k.fromColumns.map((c, i) => [c, k.toColumns[i]])), sure: true });
      if (k.to === mine.id && k.from === theirs.id) sure.push({ text: pair(other, k.toColumns.map((c, i) => [c, k.fromColumns[i]])), sure: true });
    }
    for (const g of guesses(mine, theirs)) maybe.push({ text: pair(other, [g]), sure: false });
  }
  const seen = new Set<string>();
  return [...sure, ...maybe].filter((h) => !seen.has(h.text) && !!seen.add(h.text)).slice(0, 8);
}

/** An `ON` that compares two tables instead of two columns: the tables read up to it, the last being the joined one. */
export function comparedTables(sql: string): TableRef[] | null {
  const text = blank(sql);
  for (const m of text.matchAll(new RegExp(`\\bon\\s+\\(?\\s*(${NAME})\\s*=\\s*(${NAME})(?!\\s*[.(])`, 'giu'))) {
    const refs = tablesOf(text.slice(0, m.index));
    const isTable = (written: string) => {
      const w = written.replace(/[\s"`[\]]/g, '').toLowerCase();
      return refs.some((r) => r.names.join('.').toLowerCase() === w || r.called.replace(/["`[\]]/g, '').toLowerCase() === w);
    };
    if (isTable(m[1]) && isTable(m[2])) return refs;
  }
  return null;
}
