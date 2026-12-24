import { expect, it } from 'vitest';
import type { Cell, ColumnInfo } from '../../api/types';
import { countValues, display, groupKey, groupRows, selectionStats, sortRows, tintOf } from './cells';

const columns = [{ name: 'city', typeName: 'text', kind: 'text' }, { name: 'total', typeName: 'int', kind: 'number' }] as ColumnInfo[];
const rows: Cell[][] = [['Mariana', '10'], ['Ouro Preto', '9'], [null, null], ['Mariana', '2'], ['NULL', '1']];

it('sorts numbers by value, with NULL last and equal rows in place', () => {
  const at = () => rows.map((_, i) => i);
  expect(sortRows(at(), rows, columns, [{ col: 1, dir: 1 }])).toEqual([4, 3, 1, 0, 2]);
  expect(sortRows(at(), rows, columns, [{ col: 0, dir: 1 }, { col: 1, dir: 1 }])).toEqual([3, 0, 4, 1, 2]);
  expect(sortRows(at(), rows, columns, [])).toEqual([0, 1, 2, 3, 4]);
});
it('groups without mixing NULL and the text "NULL"', () => {
  const g = groupRows(rows, [0], 1, (i) => i === 1);
  expect(g.map((x) => [x.values[0], x.count, x.sum])).toEqual([['Mariana', 2, 12], [null, 1, 0], ['NULL', 1, 1]]);
  expect(groupKey([null], [0])).not.toBe(groupKey(['NULL'], [0]));
});
it('counts values and measures a selection', () => {
  expect(countValues(rows, 0, 'text')[0]).toEqual({ value: 'Mariana', count: 2 });
  const stats = (r2: number) => selectionStats({ r1: 0, r2, c1: 0, c2: 1 }, (r, c) => rows[r]?.[c], (c) => c === 1);
  expect(stats(3)).toEqual({ cells: 8, numbers: 3, sum: 21, avg: 7, min: 2, max: 10 });
  expect(selectionStats({ r1: 0, r2: 0, c1: 0, c2: 0 }, () => 1, () => true)).toBeNull();
});
it('shows a value on one line and colours by it', () => {
  expect(display('a\nb\tc', 'text')).toBe('a ⏎ b c');
  expect(display('{\n  "a": 1\n}', 'json')).toBe('{ "a": 1 }');
  expect(display('x'.repeat(500), 'text')).toHaveLength(401);
  expect(tintOf(rows, 1, 'number')('10')).toContain('40%');
  expect(tintOf(rows, 1, 'number')(null)).toBeNull();
});
