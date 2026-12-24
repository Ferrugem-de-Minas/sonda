import { expect, it } from 'vitest';
import type { TableDesign } from '../../api/generated/TableDesign';
import type { TableDetails } from '../../api/types';
import { addColumn, changed, fixedIndex, moveColumn, removeColumn, removedColumns, renameColumn, toggleKey } from './designEdits';

const col = (name: string) => ({ original: name, name, dataType: 'int', nullable: true, default: null, comment: null });
const design = () =>
  ({
    name: 'orders',
    comment: null,
    columns: [col('id'), col('customer_id'), col('parent_id')],
    primaryKey: ['id'],
    indexes: [{ original: 'a', name: 'a', columns: ['customer_id'], unique: false }, { original: 'b', name: 'b', columns: ['customer_id', 'id'], unique: false }],
    foreignKeys: [{ original: 'p', name: 'p', columns: ['parent_id'], refSchema: 'main', refTable: 'orders', refColumns: ['id'], onDelete: null, onUpdate: null }],
  }) as unknown as TableDesign;

it('renames a column in the key, the indexes and the keys that point to it', () => {
  const d = design();
  renameColumn(d, d.columns[0], 'code');
  expect([d.primaryKey, d.indexes[1].columns, d.foreignKeys[0].refColumns]).toEqual([['code'], ['customer_id', 'code'], ['code']]);
  expect(changed(design(), d.columns[0], 'name')).toBe(true);
  expect(changed(design(), d.columns[1], 'name')).toBe(false);
});
it('takes a column out with the indexes left empty and its foreign keys', () => {
  const d = design();
  removeColumn(d, d.columns[1]);
  expect(d.indexes.map((i) => i.columns)).toEqual([['id']]);
  removeColumn(d, d.columns[1]);
  expect(d.foreignKeys).toEqual([]);
  expect(removedColumns(d, design()).map((c) => c.name)).toEqual(['customer_id', 'parent_id']);
});
it('starts a table with a key, and a key never accepts null', () => {
  const d = { ...design(), columns: [], primaryKey: [] } as TableDesign;
  addColumn(d, 'postgres');
  addColumn(d, 'postgres');
  expect([d.primaryKey, d.columns[0].nullable, d.columns[1].nullable]).toEqual([['id'], false, true]);
  toggleKey(d, d.columns[1], 'postgres');
  expect([d.primaryKey.length, d.columns[1].nullable]).toEqual([2, false]);
  moveColumn(d, 1, -1);
  moveColumn(d, 0, -1);
  expect(d.columns[1].name).toBe('id');
});
it('leaves alone the indexes it could not write again', () => {
  const details = { constraints: [{ name: 'b', kind: 'unique' }], indexes: [{ name: 'a', columns: ['x'], definition: 'CREATE INDEX a ON t (x) WHERE x > 0' }, { name: 'b', columns: ['x'], definition: '' }, { name: 'c', columns: ['x'], definition: '' }] } as unknown as TableDetails;
  const of = (original: string | null) => fixedIndex({ original, name: 'n', columns: [], unique: false }, details);
  expect(of('a')).toContain('WHERE');
  expect(of('b')).toContain('UNIQUE');
  expect([of('c'), of(null)]).toEqual([null, null]);
});
