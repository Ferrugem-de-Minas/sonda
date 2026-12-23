import { expect, test } from 'vitest';
import { build, guess, ticks } from './chartData';
import type { ColumnInfo } from '../../api/types';

const col = (name: string, typeName: string, kind: string) => ({ name, typeName, kind }) as ColumnInfo;
const cols = [col('id', 'int4', 'number'), col('city', 'text', 'text'), col('total', 'numeric', 'number')];
const rows = [[1, 'BH', '10.5'], [2, 'SP', '4'], [3, 'BH', null], [4, null, '1']];

test('picks the text for the axis, leaves the id out and adds repeated values up', () => {
  const s = guess(cols, rows)!;
  expect(s).toEqual({ kind: 'column', x: 1, ys: [2], summary: 'sum' });
  expect(build(cols, rows, s)).toMatchObject({ labels: ['BH', 'SP', 'NULL'], series: [{ name: 'total', values: [10.5, 4, 1] }] });
});
test('an average ignores empty cells and a count does not', () => {
  expect(build(cols, rows, { kind: 'bar', x: 1, ys: [2], summary: 'avg' }).series[0].values[0]).toBe(10.5);
  expect(build(cols, rows, { kind: 'bar', x: 1, ys: [2, 0], summary: 'count' }).series.map((s) => s.values)).toEqual([[2, 1, 1]]);
});
test('dates make a line in order', () => {
  const c = [col('day', 'date', 'date'), col('n', 'int4', 'number')];
  const r = [['2026-02-01', 2], ['2026-01-01', 1]];
  const s = guess(c, r)!;
  expect(s.kind).toBe('line');
  expect(build(c, r, s).labels).toEqual(['2026-01-01', '2026-02-01']);
});
test('no numbers, no chart; too many bars are counted', () => {
  expect(guess([cols[1]], [['a']])).toBeNull();
  const many = Array.from({ length: 100 }, (_, i) => [i, `c${i}`, 1]);
  expect(build(cols, many, { kind: 'bar', x: 1, ys: [2], summary: 'none' }).dropped).toBe(40);
});
test('ticks are clean and hold every value', () => {
  expect(ticks(0, 97)).toEqual([0, 20, 40, 60, 80, 100]);
  expect(ticks(-3, 4)[0]).toBeLessThanOrEqual(-3);
  expect(ticks(5, 5)[0]).toBe(0);
  expect(ticks(0, 0)).toContain(0);
});
