import { expect, it } from 'vitest';
import { apply, ATTEMPTS, extract, type Extracted, type Sink } from './extract';
import { promptFor, readAnswer, type Ran } from './program';
import { disguise } from './sample';
import { inMemory, sampleOf, signature } from './source';
import type { Spec, Value } from './spec';

// The same as the worker does, without a worker.
const run = async (code: string, lines: string[][]): Promise<Ran[]> => {
  const f = new Function('cells', code);
  return lines.map((c) => {
    try {
      return { out: f([...c]) ?? null };
    } catch (e) {
      return { error: String((e as Error).message) };
    }
  });
};
const FILE = [
  ['Vendas de janeiro', '', ''],
  ['CPF', 'Cliente', 'Valor'],
  ['1234567890', 'Ana Souza', '1.234,50'],
  ['98765432100', 'Bento Lima', '10,00'],
  ['', 'Total', '1.244,50'],
];
const SPEC = { table: 'vendas', start: 2, numbers: 'comma', dates: 'dmy', fields: [{ name: 'cpf', type: 'text', from: [0] }, { name: 'cliente', type: 'text', from: [1] }, { name: 'valor', type: 'decimal', from: [2] }] };
const GOOD = `if (cells[1] === 'Total') return { skip: 'total' };
return { cpf: cells[0].padStart(11, '0'), cliente: cells[1], valor: cells[2].replace(/\\./g, '').replace(',', '.') };`;
const NAIVE = `return { cpf: cells[0], cliente: cells[1], valor: String(parseFloat(cells[2])) };`;
const answer = (code: string, spec: object = SPEC) => `\`\`\`json\n${JSON.stringify(spec)}\n\`\`\`\n\`\`\`js\n${code}\n\`\`\``;
/** Keeps the rows, to look at them, and says when they were thrown away. */
class Kept implements Sink {
  rows: Value[][] | null = [];
  biggest = 0;
  async write(r: Value[][]) {
    this.rows!.push(...r);
    this.biggest = Math.max(this.biggest, r.length);
  }
  async drop() {
    this.rows = null;
  }
}
const sink = () => new Kept();
const rowsOf = (e: Extracted) => (e.sink as Kept).rows;
// In blocks of two, so that every test crosses from one to the next.
const req = { file: 'vendas.csv', source: inMemory(FILE, 'table', 3), wish: '', hide: false };

it('reads a file with titles, a lost zero and a total', async () => {
  const e = await extract(req, { ask: async () => answer(GOOD), run, sink });
  expect(rowsOf(e)).toEqual([['01234567890', 'Ana Souza', '1234.5'], ['98765432100', 'Bento Lima', '10']]);
  expect(e.count).toBe(2);
  expect(e.skipped).toMatchObject({ count: 1, reasons: [{ reason: 'total', count: 1, examples: [{ at: 4, line: 5 }] }] });
});
it('tells Claude what is wrong and takes the corrected program', async () => {
  const prompts: string[] = [];
  const e = await extract(req, { ask: async (p) => (prompts.push(p), answer(prompts.length === 1 ? NAIVE : GOOD)), run, sink });
  expect(prompts).toHaveLength(2);
  expect(prompts[1]).toContain('valor is 1.234, but the file has "1.234,50"');
  expect(e.problems.count).toBe(0);
});
it('points at a skipped line that has as much in it as the others', async () => {
  const rows = [...FILE, FILE[1], ['11122233344', 'Clara', 'to agree']];
  const code = `if (cells[1] === 'Total' || cells[0] === 'CPF') return { skip: 'not data' };\nif (!/\\d/.test(cells[2])) return { skip: 'no amount' };\n${GOOD}`;
  const e = await extract({ ...req, source: inMemory(rows, 'table', 4) }, { ask: async () => answer(code), run, sink });
  expect(e.odd.list.map((s) => s.at)).toEqual([6]);
});
it('gives up after some attempts and says which lines are not right', async () => {
  let n = 0;
  const e = await extract(req, { ask: async () => (n++, answer(NAIVE)), run, sink });
  expect(n).toBe(ATTEMPTS);
  expect(e.problems.list.map((p) => p.at)).toEqual([2, 4]);
  expect(rowsOf(e)).toEqual([['98765432100', 'Bento Lima', '10']]);
});
it('never loads anything from an answer that is no use', async () => {
  await expect(extract(req, { ask: async () => 'I cannot do that.', run, sink })).rejects.toThrow('no program');
  await expect(extract(req, { ask: async () => answer("return { skip: 'x' };"), run, sink })).rejects.toThrow('every line was skipped');
});
it('keeps an accepted specification, whatever Claude answers', async () => {
  const fixed = { ...SPEC, fields: SPEC.fields.map((f) => ({ ...f, key: f.name })) } as unknown as Spec;
  const prompts: string[] = [];
  const e = await extract({ ...req, fixed }, { ask: async (p) => (prompts.push(p), answer(GOOD, { ...SPEC, fields: [] })), run, sink });
  expect(e.spec).toBe(fixed);
  expect(prompts[0]).toContain("can't change");
});
it('uses the same program for the next file of the format', async () => {
  const { spec } = readAnswer(answer(GOOD));
  const e = (await apply(inMemory([...FILE.slice(0, 2), ['11122233344', 'Clara', '7,00']]), spec, GOOD, { run, sink })).result;
  expect(rowsOf(e)).toEqual([['11122233344', 'Clara', '7']]);
});
it('hides names and documents from Claude, and keeps the shape', async () => {
  const rows = [...FILE.slice(0, 4), ['11122233344', 'Clara', 'abc'], ['', 'Total', '1.244,50']];
  const hidden = disguise(rows)(rows[2]);
  expect(hidden[0]).toMatch(/^\d{10}$/);
  expect(hidden[0]).not.toBe(rows[2][0]);
  expect(hidden[1]).toMatch(/^[A-Z][a-z]{2} [A-Z][a-z]{4}$/);
  expect(hidden[2]).toBe('1.234,50');
  expect(disguise(rows)(rows[1])).toEqual(rows[1]);
  const many = [FILE[1], ...Array.from({ length: 9 }, () => ['1234567890', 'Ana Souza', 'Pago'])];
  expect(disguise(many)(many[1])[1]).not.toBe('Ana Souza');
  expect(disguise(many)(many[1])[2]).toBe('Pago');
  expect(disguise(rows)(['28183', 'Ana', '5,00'])[0]).not.toBe('28183');
  const prompts: string[] = [];
  await extract({ ...req, source: inMemory(rows, 'table', 4), hide: true, file: 'folha da Ana.xlsx' }, { ask: async (p) => (prompts.push(p), answer(NAIVE)), run, sink });
  for (const p of prompts) for (const secret of ['1234567890', 'Ana', 'Bento', '98765432100', 'Clara', '11122233344']) expect(p).not.toContain(secret);
});
it('shows Claude every shape of line, and not the whole file', async () => {
  const many = Array.from({ length: 5000 }, (_, i) => [String(i), i === 3000 ? 'n/d' : '1,00']);
  const { sample } = await sampleOf(inMemory(many, 'table', 700));
  expect(sample.map((l) => l.at)).toContain(3000);
  expect(sample.at(-1)?.at).toBe(4999);
  expect(sample.length).toBeLessThan(40);
  expect(promptFor({ file: 'a', total: 1, kind: 'table', sample: [{ at: 0, cells: ['x'.repeat(500), ''] }], wish: '' })).not.toContain('x'.repeat(200));
});
it('repeats a merged cell from one block of lines to the next', async () => {
  const spec = { table: 't', start: 1, numbers: 'comma', dates: 'dmy', fields: [{ name: 'store', type: 'text', from: [0], fillDown: true }, { name: 'n', type: 'integer', from: [1] }] };
  const rows = [['Store', 'N'], ['Centre', '1'], ['', '2'], ['', '3'], ['North', '4'], ['', '5']];
  const e = await extract({ ...req, source: inMemory(rows, 'table', 2) }, { ask: async () => answer('return { store: cells[0], n: cells[1] };', spec), run, sink });
  expect(rowsOf(e)?.map((r) => r[0])).toEqual(['Centre', 'Centre', 'Centre', 'North', 'North']);
});
it('keeps only a little of a long file, and gives up early on a bad program', async () => {
  const rows = [['Code', 'Amount'], ...Array.from({ length: 20_000 }, (_, i) => [`c${i}`, i % 2 ? '1.000,00' : `bad ${i}`])];
  const spec = { table: 't', start: 1, numbers: 'comma', dates: 'dmy', fields: [{ name: 'code', type: 'text', from: [0] }, { name: 'amount', type: 'decimal', from: [1] }] };
  const kept: Kept[] = [];
  let read = 0;
  const source = inMemory(rows, 'table', 1000);
  const counted = { ...source, async *blocks() { for await (const b of source.blocks()) { read++; yield b; } } };
  const e = await extract({ ...req, source: counted }, { ask: async () => answer("return { code: cells[0], amount: /bad/.test(cells[1]) ? '1' : '1000' };", spec), run, sink: () => (kept.push(new Kept()), kept.at(-1)!) });
  expect([e.count, e.problems.count, e.problems.list.length]).toEqual([10_000, 10_000, 200]);
  expect(kept.map((k) => k.rows?.length ?? null)).toEqual([null, null, 10_000]);
  expect(kept[2].biggest).toBeLessThanOrEqual(1000);
  // Once to choose the sample, one block for each program with no hope, and the whole file for the last.
  expect(read).toBe(21 + 1 + 1 + 21);
});
it('takes the fields out of lines of text', async () => {
  const log = ['2026-01-02 10:00:01 INFO user=ana@shop.com took 12.5ms NF-123', '2026-01-02 10:00:02 WARN disk is full', '-- rotated --'].map((l) => [l]);
  const spec = { table: 'log', start: 0, numbers: 'dot', dates: 'ymd', fields: [{ name: 'moment', type: 'datetime', from: [0] }, { name: 'level', type: 'text', from: [0] }, { name: 'who', type: 'text', from: [0] }, { name: 'ms', type: 'decimal', from: [0] }, { name: 'invoice', type: 'integer', from: [0] }] };
  const code = `const m = /^(\\S+ \\S+) (\\w+) (.*)$/.exec(cells[0]);
if (!m || m[2] === m[2].toLowerCase()) return { skip: 'not an event' };
return { moment: m[1], level: m[2], who: /user=(\\S+)/.exec(m[3])?.[1] ?? null, ms: /([\\d.]+)ms/.exec(m[3])?.[1] ?? null, invoice: /NF-(\\d+)/.exec(m[3])?.[1] ?? null };`;
  const prompts: string[] = [];
  const e = await extract({ ...req, source: inMemory(log, 'text', 2), hide: true }, { ask: async (p) => (prompts.push(p), answer(code, spec)), run, sink });
  expect(rowsOf(e)).toEqual([['2026-01-02 10:00:01', 'INFO', 'ana@shop.com', '12.5', '123'], ['2026-01-02 10:00:02', 'WARN', null, null, null]]);
  expect(e.blanks).toEqual({ who: 1, ms: 1, invoice: 1 });
  expect(prompts[0]).toContain('no columns');
  expect(prompts[0]).toContain('user=');
  expect(prompts[0]).not.toContain('ana@shop');
});
it('gives the same signature to the same format, with other titles and data', () => {
  const a = [['Vendas de janeiro', '', ''], ['CPF', 'Valor (R$)', 'Dia'], ['1', '2', '3']];
  const b = [['Vendas de março', '', ''], ['cpf', 'VALOR (R$)', 'dia'], ['7', '8', '9'], ['7', '8', '9']];
  expect(signature('table', a)).toBe(signature('table', b));
  expect(signature('table', a)).not.toBe(signature('table', [['CPF', 'Dia', 'Valor'], ['1', '2', '3']]));
  // Nothing says what these are: another file with two columns is not the same.
  expect(signature('table', [['1', '2'], ['3', '4']])).toBeNull();
  expect(signature('text', [['user=ana ms=1']])).toBe(signature('text', [['user=bia ms=7'], ['ms=9 user=x']]));
  expect(signature('text', [['something happened']])).toBeNull();
});
