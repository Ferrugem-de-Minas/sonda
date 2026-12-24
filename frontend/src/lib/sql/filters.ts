/** Conditions a filter of the grid writes in a WHERE. */
import type { Cell, ColumnInfo } from '../../api/types';
import { quoteIdent } from '../dialects.svelte';
import { sqlLiteral } from '../format';

export type FilterOp = '=' | '<>' | 'null' | 'notnull';

/** One more condition on top of what is filtered now. */
export const also = (where: string, condition: string) => (where.trim() ? `(${where.trim()}) AND ${condition}` : condition);

export function compares(c: ColumnInfo, op: FilterOp, value: Cell, driver: string) {
  const name = quoteIdent(c.name, driver);
  if (op === 'null') return `${name} IS NULL`;
  if (op === 'notnull') return `${name} IS NOT NULL`;
  return `${name} ${op} ${sqlLiteral(value, c, driver)}`;
}

export function isOneOf(c: ColumnInfo, values: Cell[], driver: string) {
  const name = quoteIdent(c.name, driver);
  const real = values.filter((v) => v !== null).map((v) => sqlLiteral(v, c, driver));
  // Oracle takes at most 1000 values in one list.
  const lists = Array.from({ length: Math.ceil(real.length / 1000) }, (_, i) => real.slice(i * 1000, i * 1000 + 1000));
  const parts = [...lists.map((l) => (l.length === 1 ? `${name} = ${l[0]}` : `${name} IN (${l.join(', ')})`)), ...(values.includes(null) ? [`${name} IS NULL`] : [])];
  return parts.length > 1 ? `(${parts.join(' OR ')})` : parts[0];
}

/** The values of a column with how many rows have each, most common first. */
export function valuesSql(table: string, column: string, where: string, driver: string) {
  const name = quoteIdent(column, driver);
  return `SELECT ${name}, COUNT(*) AS n\nFROM ${table}${where.trim() ? `\nWHERE ${where.trim()}` : ''}\nGROUP BY ${name}\nORDER BY 2 DESC`;
}

/** The rows of another table that point to a row; null when the row has no value to point to. */
export function pointsTo(from: string[], to: string[], columns: ColumnInfo[], row: Cell[], driver: string): string | null {
  const parts = to.map((c, k) => {
    const i = columns.findIndex((x) => x.name === c);
    return i < 0 || row[i] === null ? null : `${quoteIdent(from[k], driver)} = ${sqlLiteral(row[i], columns[i], driver)}`;
  });
  return parts.length && parts.every(Boolean) ? parts.join(' AND ') : null;
}
