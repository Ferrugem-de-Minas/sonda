import { expect, it } from 'vitest';
import type { Cell, ColumnInfo, TableDetails } from '../../api/types';
import { noEdits } from '../../state/types';
import { changesOf, edit, isAuto, marksOf, rowKey, toggleDeleted, withEdits } from './rowEdits';

const cols = ['id', 'name', 'price'].map((name) => ({ name, typeName: name === 'price' ? 'double' : 'text', kind: 'text' })) as ColumnInfo[];
const base: Cell[][] = [['1', 'a', '10'], ['2', 'b', null], ['3', 'c', '30']];
const col = (name: string, extra = {}) => ({ name, nullable: false, primaryKey: false, ...extra });
const details = (columns: object[], indexes: object[] = []) => ({ columns, indexes }) as unknown as TableDetails;
const byId = { cols: ['id'], weak: false };

it('finds a row again by its key, else by a unique index, else by what can be compared', () => {
  expect(rowKey(cols, details([col('id', { primaryKey: true })]), 'postgres')).toEqual(byId);
  expect(rowKey(cols, details([col('id'), col('name')], [{ unique: true, columns: ['name'] }]), 'postgres')).toEqual({ cols: ['name'], weak: false });
  expect(rowKey(cols, details([col('name', { nullable: true })], [{ unique: true, columns: ['name'] }]), 'postgres')).toEqual({ cols: ['id', 'name'], weak: true });
  // The key was left out of what is shown.
  expect(rowKey(cols.slice(1), details([col('id', { primaryKey: true })]), 'postgres').weak).toBe(true);
});
it('forgets a change that goes back to what is saved', () => {
  const e = noEdits();
  edit(e, base, 0, 1, 'x');
  expect(changesOf(e, base, cols, byId)).toEqual([{ kind: 'update', key: [{ column: 'id', value: '1' }], values: [{ column: 'name', value: 'x' }] }]);
  edit(e, base, 0, 1, 'a');
  expect(changesOf(e, base, cols, byId)).toEqual([]);
  edit(e, base, 1, 2, '');
  expect(changesOf(e, base, cols, byId)).toHaveLength(1);
});
it('finds a row whose key changed by the old key', () => {
  const e = noEdits();
  edit(e, base, 0, 0, '9');
  expect(changesOf(e, base, cols, byId)[0]).toMatchObject({ key: [{ value: '1' }], values: [{ column: 'id', value: '9' }] });
});
it('deletes instead of changing, and takes the mark off when asked again', () => {
  const e = noEdits();
  edit(e, base, 2, 1, 'x');
  toggleDeleted(e, base, [2, 1]);
  expect(changesOf(e, base, cols, byId)).toEqual([{ kind: 'delete', key: [{ column: 'id', value: '2' }] }, { kind: 'delete', key: [{ column: 'id', value: '3' }] }]);
  toggleDeleted(e, base, [1, 2]);
  expect(changesOf(e, base, cols, byId).map((c) => c.kind)).toEqual(['update']);
});
it('leaves to the database what was not typed in a new row', () => {
  const e = noEdits();
  e.added.push({ values: [null, null, null], set: [] }, { values: [null, null, null], set: [] });
  edit(e, base, 4, 2, null);
  edit(e, base, 4, 1, 'new');
  expect(changesOf(e, base, cols, byId, 4)).toEqual([{ kind: 'insert', values: [{ column: 'name', value: 'new' }, { column: 'price', value: null }] }]);
  const marks = marksOf(e, base, 3);
  expect([marks.rows[4], marks.changed.has('4:1'), marks.defaults.has('4:0'), marks.defaults.has('4:2')]).toEqual(['new', true, true, false]);
  toggleDeleted(e, base, [3]);
  expect(withEdits(e, base).at(-1)).toEqual([null, 'new', null]);
  expect(withEdits(e, base)).toHaveLength(4);
});
it('knows the columns the database fills in', () => {
  const d = details([col('id', { default: "nextval('s')" }), col('n', { extra: 'auto_increment' }), col('name')]);
  expect(['id', 'n', 'name', 'other'].map((c) => isAuto(d, c))).toEqual([true, true, false, false]);
});
