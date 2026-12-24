import { expect, it } from 'vitest';
import { datesIn, isNothing, judge, numbersIn, timesIn } from './check';
import { checkSpec, filled, type Field, type Spec } from './spec';

const field = (name: string, type: Field['type'], from: number[], extra = {}): Field => ({ name, key: name, type, from, ...extra });
const spec = (...fields: Field[]): Spec => ({ table: 't', start: 0, fields, numbers: 'comma', dates: 'dmy' });
const ok = (s: Spec, out: object | null, cells: string[]) => {
  const v = judge(s, out as never, cells);
  return 'row' in v ? v.row : 'skip' in v ? `skip: ${v.skip}` : `problem: ${v.problem}`;
};

it('reads the numbers of a cell in the style of the file', () => {
  expect(numbersIn('R$ 1.234,50', 'comma')).toEqual(['1234.5']);
  expect(numbersIn('1,234.50', 'dot')).toEqual(['1234.5']);
  expect(numbersIn('(1.000,00)', 'comma')).toEqual(['-1000']);
  expect(numbersIn('-R$ 5,10', 'comma')).toEqual(['-5.1']);
  expect(numbersIn('250,00 D', 'comma')).toEqual(['-250']);
  expect(numbersIn('12,5%', 'comma')).toEqual(['12.5', '0.125']);
  expect(numbersIn('1234.5', 'comma')).toContain('1234.5');
  expect(numbersIn('1.234', 'comma')).toEqual(['1234']);
  expect(numbersIn('1.234', 'dot')).toEqual(['1.234']);
  expect(numbersIn('NF-123', 'dot')).toEqual(['-123', '123']);
  expect(numbersIn('200 - OK', 'dot')).toEqual(['200']);
  expect(numbersIn('1.5e-7', 'dot')).toEqual(['0.00000015']);
  expect(numbersIn('99 kg de 2026-01', 'comma')).toContain('99');
});
it('reads dates in the order of the file, and only the ones that exist', () => {
  expect(datesIn('03/02/2026', 'dmy')).toEqual(['2026-02-03']);
  expect(datesIn('03/02/2026', 'mdy')).toEqual(['2026-03-02']);
  expect(datesIn('31/02/2026', 'dmy')).toEqual([]);
  expect(datesIn('2026-02-03 10:00:00', 'dmy')).toContain('2026-02-03');
  expect(datesIn('3 de março de 2026', 'dmy')).toEqual(['2026-03-03']);
  expect(datesIn('Mar 3, 2026', 'mdy')).toEqual(['2026-03-03']);
  expect(datesIn('mar/26', 'dmy')).toEqual(['2026-03-01']);
  expect(datesIn('20260203', 'ymd')).toEqual(['2026-02-03']);
  expect(datesIn('46056', 'dmy')).toEqual(['2026-02-03']);
  expect(datesIn('1767348001', 'dmy')).toEqual(['2026-01-02']);
  expect(timesIn('1767348001000')).toEqual(['10:00:01']);
  expect(datesIn('10/Oct/2000:13:55:36', 'dmy')).toEqual(['2000-10-10']);
  expect(timesIn('10/Oct/2000:13:55:36')).toEqual(['13:55:36']);
  expect(timesIn('às 14h05')).toEqual(['14:05:00']);
  expect(timesIn('2:05 PM')).toEqual(['14:05:00']);
});
it('accepts only what the line says', () => {
  const s = spec(field('cpf', 'text', [0]), field('valor', 'decimal', [1]), field('dia', 'date', [2]));
  const cells = ['123.456.789-09', '1.234,50', '03/02/2026'];
  expect(ok(s, { cpf: '12345678909', valor: '1234.50', dia: '2026-02-03' }, cells)).toEqual(['12345678909', '1234.5', '2026-02-03']);
  expect(ok(s, { cpf: '12345678909', valor: '1.23', dia: '2026-02-03' }, cells)).toMatch(/valor is 1.23/);
  expect(ok(s, { cpf: '12345678909', valor: '1234.50', dia: '2026-03-02' }, cells)).toMatch(/dia is/);
  expect(ok(s, { cpf: '99999999999', valor: '1234.50', dia: '2026-02-03' }, cells)).toMatch(/not in the file/);
  // The columns swapped.
  expect(ok(s, { cpf: '1.234,50', valor: '1234.50', dia: '2026-02-03' }, cells)).toMatch(/cpf/);
});
it('refuses what was lost and what was made up', () => {
  const s = spec(field('nome', 'text', [0]), field('valor', 'decimal', [1]));
  expect(ok(s, { nome: 'Ana', valor: null }, ['Ana', '10,00'])).toMatch(/is null, but/);
  expect(ok(s, { nome: 'Ana', valor: null }, ['Ana', ' - '])).toEqual(['Ana', null]);
  expect(ok(s, { nome: 'Ana', valor: '0' }, ['Ana', ''])).toMatch(/valor is 0/);
  expect(ok(s, { nome: 'Ana', valor: 10 }, ['Ana', '10'])).toMatch(/must be a string/);
  expect(ok(s, null, ['Ana', '10'])).toMatch(/no object/);
  expect(ok(s, { skip: 'total' }, ['Total', '10'])).toBe('skip: total');
});
it('puts back the zeros that Excel took and joins cells, but never changes the content', () => {
  expect(ok(spec(field('cpf', 'text', [0])), { cpf: '01234567890' }, ['1234567890'])).toEqual(['01234567890']);
  expect(ok(spec(field('nome', 'text', [0, 1])), { nome: 'Ana Souza' }, ['ANA', 'Souza'])).toEqual(['Ana Souza']);
  expect(ok(spec(field('uf', 'text', [0])), { uf: 'Minas Gerais' }, ['MG'])).toMatch(/not in the file/);
  expect(ok(spec(field('n', 'integer', [0])), { n: '35260112345678000199550010000001231' }, ['35260112345678000199550010000001231'])).toMatch(/should be text/);
});
it('knows yes from no, and lets other words be judged by the person', () => {
  const s = spec(field('ativo', 'boolean', [0]));
  expect(ok(s, { ativo: true }, ['Sim'])).toEqual(['1']);
  expect(ok(s, { ativo: true }, ['Não'])).toMatch(/is true/);
  expect(ok(s, { ativo: false }, ['cancelado'])).toEqual(['0']);
});
it('tells an empty cell written in words', () => {
  expect(['', '-', 'N/A', '#N/D', 'não informado', '0', 'Ana'].map(isNothing)).toEqual([true, true, true, true, true, false, false]);
});
it('repeats merged cells', () => {
  const s = { ...spec(field('loja', 'text', [0], { fillDown: true }), field('v', 'integer', [1])), start: 1 };
  expect(filled([['Centro', '1'], ['', '2']], s, {})).toEqual([['Centro', '1'], ['Centro', '2']]);
});
it('refuses a specification that makes no sense', () => {
  expect(checkSpec(spec(field('a', 'text', [0])), 2, 5)).toBeNull();
  expect(checkSpec(spec(field('a', 'text', [2])), 2, 5)).toMatch(/from/);
  expect(checkSpec(spec(field('A b', 'text', [0])), 2, 5)).toMatch(/snake_case/);
  expect(checkSpec(spec(field('a', 'text', [0]), field('a', 'text', [1])), 2, 5)).toMatch(/twice/);
});
