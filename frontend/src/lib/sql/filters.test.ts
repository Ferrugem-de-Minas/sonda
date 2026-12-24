import { expect, it } from 'vitest';
import type { ColumnInfo } from '../../api/types';
import { also, compares, isOneOf, pointsTo, valuesSql } from './filters';

const name = { name: 'name', typeName: 'text', kind: 'text' } as ColumnInfo;
const id = { name: 'id', typeName: 'int', kind: 'number' } as ColumnInfo;

it('adds a condition without changing the meaning of what is there', () => {
  expect(also("a = 1 OR b = 2", 'c = 3')).toBe('(a = 1 OR b = 2) AND c = 3');
  expect(also('  ', 'c = 3')).toBe('c = 3');
});
it('quotes the values and treats NULL apart', () => {
  expect(compares(name, '=', "D'Ávila", 'postgres')).toBe("name = 'D''Ávila'");
  expect(compares(name, 'notnull', null, 'postgres')).toBe('name IS NOT NULL');
  expect(isOneOf(name, ['a', null], 'postgres')).toBe("(name = 'a' OR name IS NULL)");
  expect(isOneOf(name, [null], 'postgres')).toBe('name IS NULL');
});
it('splits a long list, which Oracle refuses', () => {
  const sql = isOneOf(id, Array.from({ length: 1500 }, (_, i) => String(i)), 'postgres');
  expect(sql.match(/ IN \(/g)).toHaveLength(2);
  expect(sql.startsWith('(') && sql.includes(' OR ')).toBe(true);
});
it('counts the values of what is filtered', () => {
  expect(valuesSql('shop.items', 'name', 'id > 1', 'postgres')).toBe('SELECT name, COUNT(*) AS n\nFROM shop.items\nWHERE id > 1\nGROUP BY name\nORDER BY 2 DESC');
});
it('finds who points to a row, unless the row has nothing to point to', () => {
  expect(pointsTo(['item_id'], ['id'], [id, name], ['7', 'x'], 'postgres')).toBe('item_id = 7');
  expect(pointsTo(['item_id', 'n'], ['id', 'name'], [id, name], ['7', null], 'postgres')).toBeNull();
  expect(pointsTo(['x'], ['gone'], [id], ['7'], 'postgres')).toBeNull();
});
