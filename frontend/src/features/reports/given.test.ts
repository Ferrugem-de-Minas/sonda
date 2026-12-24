import { beforeEach, expect, it, vi } from 'vitest';
import type { ReportQuery } from '../../state/reports.svelte';

vi.mock('../../api', () => ({ rpc: vi.fn(async (m: string, a: { sql: string }) => (m === 'onlyReads' ? /^\s*(--[^\n]*\n\s*)*select/i.test(a.sql) : [])), isDemo: true, isTauri: false }));
vi.mock('../../state/connections.svelte', () => ({ connections: { get: () => ({ driver: 'postgres' }) } }));

const kept: Record<string, string> = {};
vi.stubGlobal('localStorage', { getItem: (k: string) => kept[k] ?? null, setItem: (k: string, v: string) => (kept[k] = v) });
const { nameOf, reports } = await import('../../state/reports.svelte');
const { describe: tell, titleOf, unique } = await import('./given');
const { readDraft, writeDraft } = await import('../../lib/reportPage');

const html = '<style>p{color:red}</style><p id="a"></p><script>document.getElementById("a").textContent = sonda.data.vendas.length</script>';
const mine: ReportQuery[] = [{ name: 'vendas', title: 'Vendas por mês', connId: 'c1', schema: 'public', sql: 'SELECT 1 AS total' }, { name: 'metas', title: 'Metas', connId: 'c2', schema: null, sql: 'SELECT 2 AS meta' }];
beforeEach(() => reports.replace([]));

it('names a query after what the person calls it', () => {
  expect(nameOf('Faturamento por mês', [])).toBe('faturamento_por_mes');
  expect(nameOf('Faturamento por mês', ['faturamento_por_mes'])).toBe('faturamento_por_mes_2');
  expect(nameOf('2026: vendas', [])).toBe('q2026_vendas');
  expect(nameOf('???', [])).toMatch(/^[a-z]+$/);
});
it('takes the title from the comment of the statement', () => {
  expect(titleOf('SELECT 1', '-- Faturamento por mês\n')).toBe('Faturamento por mês');
  expect(titleOf('-- Clientes novos:\nSELECT 1', '')).toBe('Clientes novos');
  expect(titleOf('SELECT 1', 'SELECT 0;\n')).toBe(null);
});
it('shows once a query that is in two places', () => {
  const p = (key: string, connId: string, sql: string) => ({ key, group: '', title: key, connId, schema: null, sql });
  expect(unique([p('a', 'c1', 'SELECT 1'), p('b', 'c1', '-- um\nSELECT 1'), p('c', 'c2', 'SELECT 1')]).map((x) => x.key)).toEqual(['a', 'c']);
});
it('uses the SQL and connection of the person, whatever the answer says', () => {
  const d = { title: 'Vendas', html, queries: [{ name: 'vendas', sql: 'SELECT 999 AS total' }, { name: 'metas', sql: '' }] };
  const id = reports.adopt(d, 'c1', 'other', { queries: mine });
  expect(reports.get(id)).toMatchObject({ locked: true, queries: mine });
  // Later answers can't change it either, with or without the request at hand.
  expect(reports.adopt({ ...d, queries: [{ name: 'vendas', sql: 'DROP TABLE x' }] }, 'c1', null)).toBe(id);
  expect(reports.get(id)!.queries).toEqual([mine[0]]);
});
it('refuses a query the person never gave', () => {
  const d = { title: 'Vendas', html, queries: [{ name: 'lucro', sql: 'SELECT 3' }] };
  expect(() => reports.adopt(d, 'c1', null, { queries: mine })).toThrow(/lucro/);
  expect(() => reports.adopt({ ...d, queries: [{ name: 'lucro', sql: '' }] }, 'c1', null)).toThrow(/lucro/);
  expect(reports.list).toEqual([]);
});
it('a new page never takes the place of another report with the same title', () => {
  reports.put({ id: 'old', name: 'Vendas', html, queries: [{ ...mine[0], sql: 'SELECT 5' }] });
  const d = { title: 'Vendas', html, queries: [{ name: 'vendas', sql: '' }] };
  expect(reports.adopt(d, 'c1', null, { queries: mine })).not.toBe('old');
  expect(reports.get('old')!.queries[0].sql).toBe('SELECT 5');
});
it('changes the report asked for and keeps its name', () => {
  const id = reports.adopt({ title: 'Vendas', html, queries: [{ name: 'vendas', sql: '' }] }, 'c1', null, { queries: mine });
  expect(reports.adopt({ title: 'Outro', html: html + ' ', queries: [{ name: 'vendas', sql: '' }] }, 'c1', null, { queries: mine, report: id })).toBe(id);
  expect(reports.get(id)!.name).toBe('Vendas');
});
it('writes and reads a page that names its queries without SQL', () => {
  const d = { title: 'Vendas', html, queries: [{ name: 'vendas', sql: '' }, { name: 'metas', sql: '' }] };
  expect(writeDraft(d)).toContain('"queries": [');
  expect(readDraft(writeDraft(d))).toEqual(d);
});
it('sends no value from the rows when only the columns may go', () => {
  const rs = { columns: [{ name: 'cliente', typeName: 'text', kind: 'text' }], rows: [['Fulano Secreto'], ['x'.repeat(200)]], truncated: false };
  const reads = [{ query: mine[0], rs }] as never;
  expect(tell(reads, false)).not.toContain('Fulano');
  expect(tell(reads, false)).toContain('cliente (text)');
  expect(tell(reads, true)).toContain('Fulano Secreto');
  expect(tell(reads, true)).not.toContain('x'.repeat(100));
});
