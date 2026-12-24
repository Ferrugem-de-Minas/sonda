import { expect, it } from 'vitest';
import type { Cell, ColumnInfo } from '../../api/types';
import { copyText, pasted } from './blocks';

const cols = [{ name: 'id', kind: 'number' }, { name: 'name', kind: 'text' }, { name: 'file', kind: 'binary' }] as ColumnInfo[];
const rows: Cell[][] = [[1, 'a\tb', null], [2, 'c', null]];
const cell = (r: number, c: number) => rows[r][c];
const at = (r1: number, c1: number, r2 = r1, c2 = c1) => ({ r1, r2, c1, c2 });
const takes = (c: number) => cols[c].kind !== 'binary';

it('copies one value as it is and whole rows with their header', () => {
  expect(copyText(at(0, 1), cols, cell)).toBe('a\tb');
  expect(copyText(at(0, 0, 1, 2), cols, cell)).toBe('id\tname\tfile\n1\ta b\t\n2\tc\t');
  expect(copyText(at(0, 0, 1, 1), cols, cell)).toBe('1\ta b\n2\tc');
});
it('fills the selection with one value', () => {
  expect(pasted('x', at(0, 1, 2, 1), cols, takes).values).toEqual([['x'], ['x'], ['x']]);
});
it('takes a block without its header, stops at the last column and counts what did not fit', () => {
  const p = pasted('id\tname\tfile\n7\tz\tq\n8\t\tq', at(0, 0), cols, takes);
  expect(p.values.map((r) => r.slice(0, 2).map(String))).toEqual([['7', 'z'], ['8', '']]);
  expect([p.width, p.refused]).toEqual([3, [1, 1]]);
  expect(pasted('a\tb\tc', at(0, 1), cols, takes).width).toBe(2);
});
it('an empty value is NULL in a number and empty in a text', () => {
  expect(pasted('\t\n1\tx', at(0, 0), cols, takes).values[0]).toEqual([null, '']);
});
