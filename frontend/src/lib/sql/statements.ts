/** Statements written for a table, ready to fill in. */
import type { ColumnMeta } from '../../api/types';
import { qualified, quoteIdent, selectFirst } from '../dialects.svelte';
import { tr } from '../i18n';
import { traits } from '../traits';

/** The first rows, with every column by name when they are known. */
export function firstRowsSql(driver: string, schema: string, name: string, columns: ColumnMeta[] | undefined) {
  const cols = columns?.length ? columns.map((x) => quoteIdent(x.name, driver)).join(', ') : '*';
  return selectFirst(cols, qualified(schema, name, driver), 100, driver) + ';';
}

// A column becomes a :name variable when it can be one, so running the
// generated statement asks for the values.
const param = (col: string) => (/^[A-Za-z_][A-Za-z0-9_]*$/.test(col) ? `:${col}` : '?');

/** An INSERT without the columns the database fills in, or an UPDATE or DELETE of one row by its key. */
export function changeSql(driver: string, schema: string, name: string, columns: ColumnMeta[], kind: 'insert' | 'update' | 'delete') {
  const qi = (n: string) => quoteIdent(n, driver);
  const q = qualified(schema, name, driver);
  const keys = columns.filter((x) => x.primaryKey).map((x) => x.name);
  const where = keys.length ? keys.map((k) => `${qi(k)} = ${param(k)}`).join('\n  AND ') : tr('/* condição */', '/* condition */');
  const { editsRows } = traits(driver);
  if (kind === 'insert') {
    const cols = columns.filter((x) => !(x.default && /nextval|identity|auto_increment/i.test(x.default)) && !(x.extra && /identity|auto_increment|generated/i.test(x.extra)));
    return `INSERT INTO ${q}\n  (${cols.map((x) => qi(x.name)).join(', ')})\nVALUES\n  (${cols.map((x) => param(x.name)).join(', ')});`;
  }
  if (kind === 'delete') return editsRows ? `DELETE FROM ${q}\nWHERE ${where};` : `ALTER TABLE ${q}\nDELETE WHERE ${where};`;
  const set = columns.filter((x) => !keys.includes(x.name)).map((x) => `${qi(x.name)} = ${param(x.name)}`);
  return editsRows ? `UPDATE ${q}\nSET ${set.join(',\n    ')}\nWHERE ${where};` : `ALTER TABLE ${q}\nUPDATE ${set.join(',\n  ')}\nWHERE ${where};`;
}
