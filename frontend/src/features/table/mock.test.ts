import { expect, test } from 'vitest';
import { chance, make, suggest } from './mock';
import type { ColumnMeta } from '../../api/types';

const col = (name: string, dataType: string, more: Partial<ColumnMeta> = {}) => ({ name, dataType, nullable: false, primaryKey: false, ...more }) as ColumnMeta;

test('suits the maker to the column', () => {
  const id = (n: string, t: string, m = {}, ref = false) => suggest(col(n, t, m), ref).id;
  expect(id('id', 'integer', { default: "nextval('x')" })).toBe('skip');
  expect(id('id', 'integer', { primaryKey: true })).toBe('sequence');
  expect(id('email', 'varchar(80)')).toBe('email');
  expect(id('tags', 'text[]', { nullable: true })).toBe('null');
  expect(id('nome', 'text')).toBe('person');
  expect(id('created_at', 'timestamp with time zone')).toBe('datetime');
  expect(id('price', 'NUMBER(10,2)')).toBe('decimal');
  expect(id('qty', 'NUMBER(10,0)')).toBe('int');
  expect(id('customer_id', 'int', {}, true)).toBe('reference');
  expect(suggest(col('size', "enum('P','it''s')"), false).options).toBe("P\nit's");
});
test('the same seed writes the same rows, within the size of the column', () => {
  const m = suggest(col('email', 'varchar(12)'), false);
  const [a, b] = [chance(7), chance(7)];
  for (let i = 0; i < 50; i++) {
    const v = make(m, i, a, 'varchar(12)');
    expect(v).toBe(make(m, i, b, 'varchar(12)'));
    expect(String(v).length).toBeLessThanOrEqual(12);
  }
});
test('a small decimal fits its precision', () => {
  const m = suggest(col('rate', 'numeric(4,2)'), false);
  const r = chance(1);
  for (let i = 0; i < 200; i++) expect(String(make(m, i, r, 'numeric(4,2)'))).toMatch(/^\d{1,2}\.\d{2}$/);
});
