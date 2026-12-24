/** The query that looks for the lines of a spreadsheet in a table of another database. */
import type { FieldType } from '../extraction/spec';
import { quoteIdent } from '../dialects.svelte';

export type Show = 'all' | 'found' | 'missing';
export interface Side {
  /** As written in the FROM. */
  table: string;
  columns: string[];
  key: string;
}
export interface Cross {
  sheet: Side & { types: Record<string, FieldType> };
  other: Side;
  show: Show;
  /** Compares only what matters in a document: no punctuation, spaces or zeros at the left. */
  loose: boolean;
  /** What the first column says: found, missing. */
  words: [string, string];
  /** The name of that column. */
  title: string;
}

const q = (c: string) => quoteIdent(c, 'postgres');
const LOOSE = ['.', '-', '/', ' '];
/** A key as text, so that a number finds a text. */
function keyOf(side: 's' | 'b', column: string, loose: boolean) {
  const text = `trim(CAST(${side}.${q(column)} AS TEXT))`;
  return loose ? `ltrim(${LOOSE.reduce((x, c) => `replace(${x}, '${c}', '')`, text)}, '0')` : text;
}
/** SQLite has no dates or exact decimals: they get their type back here. */
const TYPES: Partial<Record<FieldType, string>> = { date: 'DATE', datetime: 'TIMESTAMP', decimal: 'DECIMAL(18, 4)' };

const on = (c: Cross) => `${keyOf('b', c.other.key, c.loose)} = ${keyOf('s', c.sheet.key, c.loose)}`;

export function crossSql(c: Cross): string {
  const taken = new Set(c.sheet.columns.map((x) => x.toLowerCase()));
  const sheet = c.sheet.columns.map((x) => (TYPES[c.sheet.types[x]] ? `CAST(s.${q(x)} AS ${TYPES[c.sheet.types[x]]}) AS ${q(x)}` : `s.${q(x)}`));
  const other = c.other.columns.map((x) => {
    let name = x;
    for (let i = 1; taken.has(name.toLowerCase()); i++) name = `${x}_db${i > 1 ? i : ''}`;
    taken.add(name.toLowerCase());
    return `b.${q(x)}${name === x ? '' : ` AS ${q(name)}`}`;
  });
  const [yes, no] = c.words.map((w) => `'${w.replaceAll("'", "''")}'`);
  const list = [
    ...(c.show === 'all' ? [`CASE WHEN b.${q(c.other.key)} IS NULL THEN ${no} ELSE ${yes} END AS ${q(c.title)}`] : []),
    ...sheet,
    ...(c.show === 'missing' ? [] : other),
  ];
  return [
    `SELECT ${list.join(',\n       ')}`,
    `FROM ${c.sheet.table} s`,
    `${c.show === 'found' ? 'JOIN' : 'LEFT JOIN'} ${c.other.table} b ON ${on(c)}`,
    ...(c.show === 'missing' ? [`WHERE b.${q(c.other.key)} IS NULL`] : []),
  ].join('\n');
}

/** How many lines there are and how many are found. A line found twice counts once. */
export function countSql(c: Cross): string {
  return `SELECT COUNT(*) AS total, COUNT(b.k) AS found\nFROM ${c.sheet.table} s\nLEFT JOIN (SELECT DISTINCT ${keyOf('b', c.other.key, c.loose)} AS k FROM ${c.other.table} b) b ON b.k = ${keyOf('s', c.sheet.key, c.loose)}`;
}
