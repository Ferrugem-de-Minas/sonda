import { expect, it } from 'vitest';
import type { ColumnMeta } from '../../api/types';
import { changeSql, firstRowsSql } from './statements';

const columns = [
  { name: 'id', primaryKey: true, default: "nextval('s')" },
  { name: 'name' },
  { name: 'unit price' },
] as unknown as ColumnMeta[];

it('leaves the generated key out of an INSERT and asks for the rest', () => {
  expect(changeSql('postgres', 'shop', 'items', columns, 'insert')).toBe('INSERT INTO shop.items\n  (name, "unit price")\nVALUES\n  (:name, ?);');
});
it('changes one row by its key, the way each database does it', () => {
  expect(changeSql('postgres', 'shop', 'items', columns, 'update')).toBe('UPDATE shop.items\nSET name = :name,\n    "unit price" = ?\nWHERE id = :id;');
  expect(changeSql('postgres', 'shop', 'items', columns, 'delete')).toBe('DELETE FROM shop.items\nWHERE id = :id;');
  expect(changeSql('clickhouse', 'shop', 'items', columns, 'delete')).toContain('ALTER TABLE shop.items\nDELETE WHERE id = :id;');
});
it('never writes a change without a condition', () => {
  const sql = changeSql('postgres', 'shop', 'items', columns.slice(1), 'delete');
  expect(sql).toMatch(/WHERE \/\* (condição|condition) \*\/;$/);
});
it('selects by name when the columns are known', () => {
  expect(firstRowsSql('postgres', 'shop', 'items', columns)).toMatch(/^SELECT id, name, "unit price"\s+FROM shop\.items\s+LIMIT 100;$/);
  expect(firstRowsSql('postgres', 'shop', 'items', undefined)).toContain('*');
});
