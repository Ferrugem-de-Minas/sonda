import { expect, it } from 'vitest';
import { compile, withComputed } from './formula';

const names = ['price', 'qty', 'name', 'born', 'Unit Cost', 'big'];
const row = ['19.90', 3, 'Ana', '2020-02-28 10:00:00', 2, '9007199254740993'];
const ev = (f: string) => compile(f, names)(row);

it('calculates like a spreadsheet', () => {
  expect(ev('price * qty')).toBe(59.7);
  expect(ev('0.1 + 0.2')).toBe(0.3);
  expect(ev('2 + 3 * 4 - -1')).toBe(15);
  expect(ev('10 - 3 - 2')).toBe(5);
  expect(ev('"Unit Cost" * [Unit Cost]')).toBe(4);
  expect(ev('round(2.345, 2)')).toBe(2.35);
  expect(ev('round(-1.005, 2)')).toBe(-1.01);
  expect(ev('qty / 0')).toBeNull();
  expect(ev('big + 1')).toBe('9007199254740994');
});

it('works with text, dates and conditions', () => {
  expect(ev("name || ' x' || qty")).toBe('Ana x3');
  expect(ev("if(price > 10 and not qty = 2, 'high', 'low')")).toBe('high');
  expect(ev("days(born, '2020-03-01')")).toBe(1);
  expect(ev('year(born) = 2020')).toBe(true);
  expect(ev('null is null')).toBe(true);
  expect(ev('coalesce(null, NAME)')).toBe('Ana');
  expect(ev('null + 1')).toBeNull();
  expect(ev("substr('ação', 2, 2)")).toBe('çã');
});

it('explains what is wrong, and runs nothing but formulas', () => {
  for (const f of ['', 'price *', 'nope + 1', 'price price', 'if(1)', '(1', 'constructor(1)', 'price.constructor', 'a => 1', 'is null', '('.repeat(5000)]) expect(() => compile(f, names), f.slice(0, 20)).toThrow(/\S/);
});

it('adds the columns at the end', () => {
  const cols = [{ name: 'a', typeName: 'int', kind: 'number' as const }];
  const out = withComputed(cols, [[1], [null], []], [{ name: 'b', formula: 'a * 2' }, { name: 'c', formula: 'b > 1' }, { name: 'd', formula: 'gone' }]);
  expect(out.rows).toEqual([[1, 2, true, null], [null, null, null, null], [undefined, null, null, null]]);
  expect(out.columns.map((c) => c.kind)).toEqual(['number', 'number', 'bool', 'text']);
  expect(withComputed(cols, [[1]], []).columns).toBe(cols);
});
