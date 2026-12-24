/** What the person changed in the rows of a table, as the grid shows it and as the database saves it. */
import type { CellValue } from '../../api/generated/CellValue';
import type { RowChange } from '../../api/generated/RowChange';
import type { Cell, ColumnInfo, Dialect, TableDetails } from '../../api/types';
import { traits } from '../../lib/traits';
import type { PendingEdits as Edits } from '../../state/types';

type Columns = ColumnInfo[];

export interface RowKey {
  cols: string[];
  /** Without a real key, two equal rows can't be told apart. */
  weak: boolean;
}

/**
 * Columns that find a row again: the primary key, else a unique index on
 * columns that can't be NULL, else every column that can be compared.
 */
export function rowKey(cols: Columns, d: TableDetails | null | undefined, dialect: Dialect): RowKey {
  const names = new Set(cols.map((c) => c.name));
  const pk = d?.columns.filter((c) => c.primaryKey).map((c) => c.name) ?? [];
  if (pk.length && pk.every((n) => names.has(n))) return { cols: pk, weak: false };
  const notNull = new Set(d?.columns.filter((c) => !c.nullable).map((c) => c.name) ?? []);
  const uq = d?.indexes.find((i) => i.unique && i.columns.length && i.columns.every((n) => notNull.has(n) && names.has(n)));
  if (uq) return { cols: uq.columns, weak: false };
  const comparable = cols.filter((c) => c.kind !== 'binary' && !traits(dialect).incomparable.includes(c.typeName.toLowerCase()) && !/^(float|double|real)/i.test(c.typeName)).map((c) => c.name);
  return { cols: comparable, weak: true };
}

/** Columns the database fills in by itself. */
export function isAuto(d: TableDetails | null | undefined, name: string) {
  const m = d?.columns.find((c) => c.name === name);
  return !!m && (/identity|auto_increment|generated|autoincrement/i.test(m.extra ?? '') || /nextval\(/i.test(m.default ?? ''));
}

const same = (a: Cell, b: Cell) => a === b || (a !== null && b !== null && String(a) === String(b));

/** Changes one value. Back to what is saved, it isn't a change anymore. */
export function edit(e: Edits, base: Cell[][], row: number, col: number, value: Cell) {
  if (row >= base.length) {
    const a = e.added[row - base.length];
    if (!a) return;
    a.values[col] = value;
    if (!a.set.includes(col)) a.set.push(col);
    return;
  }
  const cur = { ...(e.changed[row] ?? {}) };
  if (same(base[row][col], value)) delete cur[col];
  else cur[col] = value;
  if (Object.keys(cur).length) e.changed[row] = cur;
  else delete e.changed[row];
}

/** Marks rows to be deleted; asked again for the same ones, takes the mark off. New rows just leave. */
export function toggleDeleted(e: Edits, base: Cell[][], rows: number[]) {
  const existing = rows.filter((r) => r < base.length);
  const fresh = rows.filter((r) => r >= base.length).map((r) => r - base.length);
  if (existing.length && existing.every((r) => e.deleted.includes(r))) e.deleted = e.deleted.filter((r) => !existing.includes(r));
  else for (const r of existing) if (!e.deleted.includes(r)) e.deleted.push(r);
  for (const j of fresh.sort((a, b) => b - a)) e.added.splice(j, 1);
}

/** The rows with the changes on them, the new ones at the end. */
export const withEdits = (e: Edits, base: Cell[][]): Cell[][] => [...base.map((r, i) => (e.changed[i] ? r.map((v, c) => (c in e.changed[i] ? e.changed[i][c] : v)) : r)), ...e.added.map((a) => a.values)];

/** How the grid marks them: rows, changed cells and cells that will take the default. */
export function marksOf(e: Edits, base: Cell[][], columns: number) {
  const rows: Record<number, 'new' | 'del'> = {};
  const changed = new Set<string>();
  const defaults = new Set<string>();
  for (const i of e.deleted) rows[i] = 'del';
  for (const [r, cs] of Object.entries(e.changed)) for (const c of Object.keys(cs)) changed.add(`${r}:${c}`);
  e.added.forEach((a, j) => {
    const at = base.length + j;
    rows[at] = 'new';
    for (let c = 0; c < columns; c++) (a.set.includes(c) ? changed : defaults).add(`${at}:${c}`);
  });
  return { rows, changed, defaults };
}

/** What to save: everything, or only one row. Values that weren't typed in a new row are left to the database. */
export function changesOf(e: Edits, base: Cell[][], cols: Columns, key: RowKey, only?: number): RowChange[] {
  const mine = (r: number) => only === undefined || r === only;
  const keyOf = (r: number): CellValue[] => key.cols.map((n) => ({ column: n, value: base[r][cols.findIndex((c) => c.name === n)] }));
  const out: RowChange[] = [];
  for (const [r, cs] of Object.entries(e.changed)) {
    const row = Number(r);
    if (e.deleted.includes(row) || !mine(row)) continue;
    out.push({ kind: 'update', key: keyOf(row), values: Object.entries(cs).map(([c, v]) => ({ column: cols[Number(c)].name, value: v })) });
  }
  for (const r of e.deleted.filter(mine).sort((a, b) => a - b)) out.push({ kind: 'delete', key: keyOf(r) });
  for (const a of e.added.filter((_, j) => mine(base.length + j))) out.push({ kind: 'insert', values: [...a.set].sort((x, y) => x - y).map((c) => ({ column: cols[c].name, value: a.values[c] })) });
  return out;
}
