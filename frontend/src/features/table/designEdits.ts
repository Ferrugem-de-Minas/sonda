/** Changes to a table being designed: each one keeps its key, indexes and foreign keys in step. */
import { traits } from '../../lib/traits';
import { tr } from '../../lib/i18n';
import type { ColumnDesign } from '../../api/generated/ColumnDesign';
import type { IndexDesign } from '../../api/generated/IndexDesign';
import type { TableDesign } from '../../api/generated/TableDesign';
import type { TableDetails } from '../../api/types';
import { FIRST_TYPE, TEXT_TYPE } from '../../lib/columnTypes';
import type { Dialect } from '../../api/types';

/** Columns that were in the saved table and are not in this one. */
export const removedColumns = (d: TableDesign, original: TableDesign | null) => original?.columns.filter((o) => !d.columns.some((c) => c.original === o.original)) ?? [];

/** Whether a field of a column differs from the saved table; a new column has nothing to differ from. */
export function changed(original: TableDesign | null, c: ColumnDesign, field: keyof ColumnDesign) {
  const o = original?.columns.find((x) => x.name === c.original);
  return !!o && (o[field] ?? '') !== (c[field] ?? '');
}

/** Renames a column everywhere the table uses it. */
export function renameColumn(d: TableDesign, c: ColumnDesign, value: string) {
  const old = c.name;
  c.name = value;
  const swap = (list: string[]) => list.map((x) => (x === old ? value : x));
  d.primaryKey = swap(d.primaryKey);
  for (const i of d.indexes) i.columns = swap(i.columns);
  for (const f of d.foreignKeys) {
    f.columns = swap(f.columns);
    if (f.refTable === d.name) f.refColumns = swap(f.refColumns);
  }
}

/** A first column starts as the key. */
export function addColumn(d: TableDesign, dialect: Dialect) {
  const n = d.columns.length + 1;
  const first = !d.columns.length;
  d.columns.push({
    original: null,
    name: first ? 'id' : tr(`coluna_${n}`, `column_${n}`),
    dataType: first ? FIRST_TYPE[dialect] : TEXT_TYPE[dialect],
    nullable: !first,
    default: null,
    comment: null,
  });
  if (first) d.primaryKey = ['id'];
}

/** Takes a column out of the table, its key, indexes and foreign keys. */
export function removeColumn(d: TableDesign, c: ColumnDesign) {
  d.columns = d.columns.filter((x) => x !== c);
  const drop = (l: string[]) => l.filter((x) => x !== c.name);
  d.primaryKey = drop(d.primaryKey);
  d.indexes = d.indexes.map((i) => ({ ...i, columns: drop(i.columns) })).filter((i) => i.columns.length);
  d.foreignKeys = d.foreignKeys.filter((f) => !f.columns.includes(c.name));
}

export function moveColumn(d: TableDesign, i: number, by: number) {
  const j = i + by;
  if (j < 0 || j >= d.columns.length) return;
  const [c] = d.columns.splice(i, 1);
  d.columns.splice(j, 0, c);
}

export function toggleKey(d: TableDesign, c: ColumnDesign, dialect: Dialect) {
  d.primaryKey = d.primaryKey.includes(c.name) ? d.primaryKey.filter((x) => x !== c.name) : [...d.primaryKey, c.name];
  if (d.primaryKey.includes(c.name) && traits(dialect).relations) c.nullable = false;
}

/** Indexes the editor can't rebuild as they are: kept or dropped only. */
export function fixedIndex(i: IndexDesign, details: TableDetails | null): string | null {
  if (!i.original || !details) return null;
  const meta = details.indexes.find((x) => x.name === i.original);
  if (!meta) return null;
  if (details.constraints.some((c) => c.name === meta.name && c.kind !== 'foreign')) return tr('Pertence a uma restrição UNIQUE; mude-a no editor SQL.', 'Belongs to a UNIQUE constraint; change it in the SQL editor.');
  const def = meta.definition ?? '';
  if (/\bWHERE\b/i.test(def) || meta.columns.some((c) => c.startsWith('<') || c.includes('('))) return def;
  return null;
}
