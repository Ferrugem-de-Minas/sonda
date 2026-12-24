/** What the grid does with values, apart from the screen: reading, sorting, counting, grouping and colouring. */
import type { Cell, ColumnInfo } from '../../api/types';
import type { SelectionStats } from '../../lib/format';
import { parseGeometry } from '../../lib/geo';
import { locale, tr } from '../../lib/i18n';

export type Sort = { col: number; dir: 1 | -1 };
export type ValueCount = { value: Cell; count: number };
/** A selection, in display positions, both ends included. */
export interface Range {
  r1: number;
  r2: number;
  c1: number;
  c2: number;
}
export interface Group {
  key: string;
  values: Cell[];
  count: number;
  sum: number;
}

/** Upper-case type names (INT8, VARCHAR) read better in lower case; mixed ones (ClickHouse's `DateTime64(3, 'America/Sao_Paulo')`) keep theirs. */
export const showType = (t: string) => (t === t.toUpperCase() ? t.toLowerCase() : t);

/** A value on the single line of a cell. */
export function display(v: Cell, kind: string): string {
  if (v === null) return 'NULL';
  if (typeof v === 'boolean') return v ? 'true' : 'false';
  let s = String(v);
  if (kind === 'json' && s.length > 2) s = s.replace(/\s*\n\s*/g, ' ');
  if (s.length > 400) s = s.slice(0, 400) + '…';
  return s.replace(/\r?\n/g, ' ⏎ ').replace(/\t/g, ' ');
}
export const rawText = (v: Cell) => (v === null ? '' : String(v));
export const showCell = (v: Cell) => (v === null ? 'NULL' : v === '' ? tr('(vazio)', '(empty)') : String(v));
export function short(v: Cell) {
  const s = v === null ? 'NULL' : String(v);
  return s.length > 24 ? s.slice(0, 23) + '…' : s;
}

let ctx: CanvasRenderingContext2D | null = null;
function textWidth(text: string, font: string) {
  ctx ??= document.createElement('canvas').getContext('2d');
  if (!ctx) return text.length * 7.6;
  ctx.font = font;
  return ctx.measureText(text).width;
}
/** The width that fits the header and the first rows of a column. */
export function columnWidth(c: ColumnInfo, i: number, rows: Cell[][], px: number) {
  const mono = `${px}px 'Red Hat Mono', monospace`;
  let max = Math.max(textWidth(c.name, `600 ${px}px 'Red Hat Text', sans-serif`), Math.min(180, textWidth(showType(c.typeName), "10.5px 'Red Hat Mono', monospace"))) + 34;
  let longest = '';
  for (const row of rows.slice(0, 200)) {
    const s = display(row[i], c.kind);
    if (s.length > longest.length) longest = s.slice(0, 64);
  }
  max = Math.max(max, textWidth(longest, mono) + 26);
  return Math.round(Math.min(Math.max(max, 64), 420));
}

/** Numbers by their value, texts as people sort them, NULL last. */
export function compare(a: Cell, b: Cell, kind: string) {
  if (a === b) return 0;
  if (a === null) return 1;
  if (b === null) return -1;
  if (kind === 'number') {
    const na = Number(a);
    const nb = Number(b);
    if (!isNaN(na) && !isNaN(nb)) return na - nb;
  }
  return String(a).localeCompare(String(b), locale, { numeric: true });
}
/** Row positions sorted by several columns; equal rows keep their order. */
export function sortRows(at: number[], rows: Cell[][], columns: ColumnInfo[], by: Sort[]): number[] {
  if (!by.length) return at;
  return at.sort((x, y) => {
    for (const { col, dir } of by) {
      const n = compare(rows[x][col], rows[y][col], columns[col]?.kind ?? 'text');
      if (n) return n * dir;
    }
    return x - y;
  });
}

/** The values of a column with how many rows have each, most common first. */
export function countValues(rows: Cell[][], ci: number, kind: string): ValueCount[] {
  const m = new Map<Cell, number>();
  for (const r of rows) m.set(r[ci], (m.get(r[ci]) ?? 0) + 1);
  return [...m].map(([value, count]) => ({ value, count })).sort((a, b) => b.count - a.count || compare(a.value, b.value, kind));
}

const NULL_KEY = '\u0000NULL';
/** What identifies the group of a row; NULL is not the text "NULL". */
export const groupKey = (row: Cell[], by: number[]) => by.map((i) => (row[i] === null ? NULL_KEY : String(row[i]))).join('\u0001');
export function groupRows(rows: Cell[][], by: number[], sum: number | null, skip: (row: number) => boolean): Group[] {
  if (!by.length) return [];
  const m = new Map<string, Group>();
  rows.forEach((row, i) => {
    if (skip(i)) return;
    const key = groupKey(row, by);
    let g = m.get(key);
    if (!g) m.set(key, (g = { key, values: by.map((c) => row[c]), count: 0, sum: 0 }));
    g.count++;
    if (sum === null || row[sum] === null) return;
    const n = Number(row[sum]);
    if (!Number.isNaN(n)) g.sum += n;
  });
  return [...m.values()].sort((a, b) => b.count - a.count || String(a.values[0]).localeCompare(String(b.values[0]), locale, { numeric: true }));
}

const TINTS = ['#338ced', '#e76624', '#00a888', '#d28e05', '#e24d8b', '#0aac23', '#9887ef', '#eb6263'];
/** Colours rows by the value of a column: a shade of one hue for numbers, a hue for each of the most common texts. */
export function tintOf(rows: Cell[][], ci: number, kind: string): (v: Cell) => string | null {
  if (kind === 'number') {
    let lo = Infinity;
    let hi = -Infinity;
    for (const r of rows) {
      const n = r[ci] === null ? NaN : Number(r[ci]);
      if (n < lo) lo = n;
      if (n > hi) hi = n;
    }
    return (v) => (v === null || Number.isNaN(Number(v)) ? null : `color-mix(in srgb, #338ced ${Math.round(4 + (hi > lo ? (Number(v) - lo) / (hi - lo) : 1) * 36)}%, transparent)`);
  }
  const m = new Map(countValues(rows, ci, kind).slice(0, TINTS.length).map((x, i) => [x.value, TINTS[i]]));
  return (v) => (m.has(v) ? `color-mix(in srgb, ${m.get(v)} 20%, transparent)` : null);
}

/** Count, sum, average, smallest and largest of a selection of two or more cells. */
export function selectionStats(g: Range, cell: (r: number, c: number) => Cell | undefined, isNumber: (c: number) => boolean): SelectionStats | null {
  const cells = (g.r2 - g.r1 + 1) * (g.c2 - g.c1 + 1);
  if (cells < 2) return null;
  let numbers = 0;
  let sum = 0;
  let min = Infinity;
  let max = -Infinity;
  if (cells <= 200_000)
    for (let c = g.c1; c <= g.c2; c++) {
      if (!isNumber(c)) continue;
      for (let r = g.r1; r <= g.r2; r++) {
        const v = cell(r, c);
        if (v === undefined || v === null || v === '') continue;
        const n = Number(v);
        if (Number.isNaN(n)) continue;
        numbers++;
        sum += n;
        if (n < min) min = n;
        if (n > max) max = n;
      }
    }
  return { cells, numbers, sum, avg: numbers ? sum / numbers : 0, min, max };
}

/** How "view" is written and drawn for a value: a place on the map, JSON, a file or a text. */
export function viewOf(v: Cell, col: ColumnInfo): { label: string; icon: string } {
  if (v !== null && parseGeometry(v, col.typeName)) return { label: tr('Ver no mapa', 'View on map'), icon: 'map' };
  if (col.kind === 'json') return { label: tr('Ver JSON', 'View JSON'), icon: 'braces' };
  return { label: col.kind === 'binary' ? tr('Ver conteúdo', 'View content') : tr('Ver valor', 'View value'), icon: 'eye' };
}
