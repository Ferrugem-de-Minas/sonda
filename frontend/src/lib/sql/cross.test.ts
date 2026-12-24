import { expect, it } from 'vitest';
import { countSql, crossSql, type Cross } from './cross';

const c: Cross = {
  sheet: { table: 'planilhas.vendas', columns: ['cpf', 'valor', 'nome'], key: 'cpf', types: { cpf: 'text', valor: 'decimal', nome: 'text' } },
  other: { table: 'loja.public.clientes', columns: ['id', 'nome'], key: 'documento' },
  show: 'all',
  loose: false,
  words: ['found', 'missing'],
  title: 'situation',
};
it('says of each line whether it was found, with the types back and no name repeated', () => {
  expect(crossSql(c)).toBe(`SELECT CASE WHEN b.documento IS NULL THEN 'missing' ELSE 'found' END AS situation,
       s.cpf,
       CAST(s.valor AS DECIMAL(18, 4)) AS valor,
       s.nome,
       b.id,
       b.nome AS nome_db
FROM planilhas.vendas s
LEFT JOIN loja.public.clientes b ON trim(CAST(b.documento AS TEXT)) = trim(CAST(s.cpf AS TEXT))`);
});
it('brings only the missing ones, or only the found', () => {
  expect(crossSql({ ...c, show: 'missing' })).toMatch(/LEFT JOIN[\s\S]*WHERE b.documento IS NULL$/);
  expect(crossSql({ ...c, show: 'missing' })).not.toContain('b.id');
  expect(crossSql({ ...c, show: 'found' })).toMatch(/\nJOIN loja/);
});
it('compares documents without punctuation or zeros at the left', () => {
  expect(crossSql({ ...c, loose: true })).toContain(`ltrim(replace(replace(replace(replace(trim(CAST(s.cpf AS TEXT)), '.', ''), '-', ''), '/', ''), ' ', ''), '0')`);
  expect(countSql({ ...c, loose: true })).toContain('SELECT DISTINCT');
});
