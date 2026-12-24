import { expect, test } from 'vitest';
import { literal, toSql, type BuilderField, type Query } from './queryBuilder';

const table = (alias: string, name = alias) => ({ alias, schema: 'loja', name, columns: [{ name: 'id', type: 'bigint', key: true }, { name: 'nome', type: 'text', key: false }, { name: 'total', type: 'numeric', key: false }] });
const field = (t: string, column: string, more: Partial<BuilderField> = {}): BuilderField => ({ table: t, column, show: true, aggregate: '', as: '', op: '', value: '', sort: '', ...more });
const join = { kind: 'LEFT' as const, left: 'pedidos', leftColumns: ['cliente_id'], right: 'clientes', rightColumns: ['id'] };
const base: Query = { tables: [table('pedidos'), table('clientes')], joins: [join], fields: [], distinct: false, limit: null };

test('joins, groups, filters before and after the group, and orders', () => {
  const q: Query = { ...base, limit: 10, fields: [field('clientes', 'nome', { op: 'LIKE', value: "D'%" }), field('pedidos', 'total', { aggregate: 'SUM', as: 'soma', op: '>', value: '100', sort: 'DESC' })] };
  expect(toSql(q, 'postgres')).toBe(
    "SELECT\n  clientes.nome,\n  SUM(pedidos.total) AS soma\nFROM loja.pedidos\nLEFT JOIN loja.clientes ON clientes.id = pedidos.cliente_id\nWHERE clientes.nome LIKE 'D''%'\nGROUP BY clientes.nome\nHAVING SUM(pedidos.total) > 100\nORDER BY SUM(pedidos.total) DESC\nLIMIT 10;",
  );
});
test('a join written the other way turns around, and a table without one is crossed', () => {
  const sql = toSql({ ...base, tables: [table('clientes'), table('pedidos'), table('x')] }, 'postgres');
  expect(sql).toContain('RIGHT JOIN loja.pedidos ON clientes.id = pedidos.cliente_id');
  expect(sql).toContain('CROSS JOIN loja.x');
  expect(sql).toMatch(/^SELECT \*/);
});
test('the same table twice, and the row limit of each database', () => {
  const q = { ...base, joins: [], tables: [table('a', 'clientes')], limit: 5 };
  expect(toSql(q, 'postgres')).toBe('SELECT *\nFROM loja.clientes a\nLIMIT 5;');
  expect(toSql(q, 'sqlserver')).toMatch(/^SELECT TOP 5 \*/);
  expect(toSql(q, 'ansi')).toContain('FETCH FIRST 5 ROWS ONLY');
});
test('values', () => {
  expect(literal('10', 'int', 'postgres')).toBe('10');
  expect(literal('10', 'text', 'postgres')).toBe("'10'");
  expect(literal('= now()', 'date', 'postgres')).toBe('now()');
  expect(literal('a\\', 'text', 'mysql')).toBe("'a\\\\'");
  expect(toSql({ ...base, fields: [field('pedidos', 'id', { op: 'IN', value: '1, 2,' })] }, 'postgres')).toContain('IN (1, 2)');
});
