import { expect, it } from 'vitest';
import { comparedTables, joinHints, joinSpot, tablesOf, type JoinKey } from './joins';

const tables: Record<string, string[]> = {
  'loja.clientes': ['id', 'nome', 'email', 'cpf'],
  'vendas.itens': ['id', 'cliente_id', 'categoria_id', 'valor'],
  'vendas.categorias': ['id', 'nome'],
  'vendas.clientes': ['id', 'nome', 'email'],
  'crm.pessoas': ['id', 'cpf', 'nome'],
};
const find = (names: string[]) => {
  const id = names.join('.').toLowerCase();
  return tables[id] ? { id, name: names.at(-1)!, columns: tables[id] } : null;
};
const hints = (before: string, keys: JoinKey[] = []) => {
  const spot = joinSpot(before);
  return spot ? joinHints(tablesOf(spot.sql), find, keys, (c) => c).map((h) => (h.sure ? '!' : '') + h.text) : null;
};

it('reads the tables and what the query calls them', () => {
  expect(tablesOf('select * from loja.clientes c join "Vendas"."Itens" as i on x left join t where 1')).toEqual([
    { names: ['loja', 'clientes'], called: 'c' },
    { names: ['Vendas', 'Itens'], called: 'i' },
    { names: ['t'], called: 't' },
  ]);
  expect(tablesOf('select a, b from x, y z').map((t) => t.called)).toEqual(['x', 'z']);
  expect(tablesOf("select 'from a' -- from b\nfrom c").map((t) => t.called)).toEqual(['c']);
});

it('only suggests where a condition goes', () => {
  expect(joinSpot('select * from a join b x on ')).toMatchObject({ typed: '', on: true });
  expect(joinSpot('select * from a join b x on x.cl')).toMatchObject({ typed: 'x.cl', on: true });
  expect(joinSpot('select * from a join b x o')).toMatchObject({ typed: 'o', on: false });
  for (const s of ['select * from a join b ', 'select * from a join b x', 'select * from a where ', 'from a join b on x = y and ', "select 'join b on "]) expect(joinSpot(s)).toBeNull();
});

it('guesses by the names, in both directions, and across databases', () => {
  expect(hints('select * from loja.clientes c join vendas.itens i on ')).toEqual(['i.cliente_id = c.id']);
  expect(hints('select * from vendas.itens i join loja.clientes c on ')).toEqual(['c.id = i.cliente_id']);
  expect(hints('select * from vendas.itens i join vendas.categorias on ')).toEqual(['categorias.id = i.categoria_id']);
  expect(hints('select * from loja.clientes c join crm.pessoas p on ')).toEqual(['p.cpf = c.cpf']);
  expect(hints('select * from nada n join vendas.itens i on ')).toEqual([]);
});

it('puts the keys of the database first, and does not repeat them', () => {
  const key = { from: 'vendas.itens', fromColumns: ['cliente_id'], to: 'loja.clientes', toColumns: ['id'] };
  expect(hints('select 1; select * from loja.clientes c join vendas.itens i on ', [key])).toEqual(['!i.cliente_id = c.id']);
});

it('tells apart two tables with the same name', () => {
  expect(hints('select * from loja.clientes inner join vendas.clientes on ')).toEqual(['vendas.clientes.email = loja.clientes.email', 'vendas.clientes.id = loja.clientes.id']);
});

it('notices an ON that compares tables', () => {
  expect(comparedTables('SELECT * from loja.clientes INNER JOIN vendas.clientes ON vendas.clientes = loja.clientes')?.map((t) => t.called)).toEqual(['loja.clientes', 'vendas.clientes']);
  expect(comparedTables('select * from a x join b y on x = y')).toHaveLength(2);
  for (const s of ['select * from a x join b y on x.id = y.id', 'select * from a join b on id = b_id', 'select * from a x join b y on x = y.id']) expect(comparedTables(s)).toBeNull();
});
