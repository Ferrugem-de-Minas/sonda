import { expect, it } from 'vitest';
import type { Cell, ResultSet } from '../../api/types';
import { explainSql } from '../dialects.svelte';
import { chartPoints, chartSql, heavySql, loadSql, readHeavy } from './heavy';
import { HELD, SESSIONS, WAITS } from './serverSql';

const rs = (row: Record<string, Cell> | null): ResultSet => ({ columns: Object.keys(row ?? {}).map((name) => ({ name })), rows: row ? [Object.values(row)] : [] }) as unknown as ResultSet;
/** A server that answers by a piece of the statement. */
const server = (answers: [string, Record<string, Cell> | null | Error][], sent: string[] = []) => async (sql: string) => {
  sent.push(sql);
  const a = answers.find(([piece]) => sql.includes(piece));
  if (!a) throw new Error(`unexpected: ${sql}`);
  if (a[1] instanceof Error) throw a[1];
  return rs(a[1]);
};
const pg = { versao: 160004, esquema: 'public', carregadas: 'pg_stat_statements', disponivel: true };
const row = { id: '1', consulta: 'SELECT * FROM t WHERE id = $1', vezes: '4', total_ms: 80, media_ms: 20, max_ms: 30, linhas: 4, lidas: 9, usuario: 'ana', banco: 'shop', aqui: true };

it('orders, and counts the period the person chose', () => {
  expect(heavySql('mysql', 'media_ms', 24)).toMatch(/ORDER BY media_ms DESC\nLIMIT 100$/);
  expect(heavySql('clickhouse', 'vezes', 168).match(/INTERVAL 168 HOUR/g)).toHaveLength(2);
  expect(heavySql('sqlserver_store', 'total_ms', 1)).toContain('HOUR, -1,');
  // The extension may live in a schema outside the search path.
  expect(heavySql('postgres', 'total_ms', 24, 'my "ext')).toContain('FROM "my ""ext".pg_stat_statements s');
});

it('never tells to unload what PostgreSQL already loads', () => {
  expect(loadSql('')).toBe("ALTER SYSTEM SET shared_preload_libraries = 'pg_stat_statements';");
  expect(loadSql('timescaledb, "pg cron"')).toBe("ALTER SYSTEM SET shared_preload_libraries = 'timescaledb', 'pg cron', 'pg_stat_statements';");
  expect(loadSql(null)).toBe('');
});

it('says what is missing for PostgreSQL to count', async () => {
  const off = (p: Partial<Record<keyof typeof pg, Cell>>) => readHeavy(server([['pg_extension', { ...pg, ...p }]]), 'postgres', 'total_ms', 24);
  expect(await off({ esquema: null })).toMatchObject({ why: 'create' });
  expect(await off({ esquema: null, carregadas: '' })).toMatchObject({ why: 'config', after: expect.stringContaining('CREATE EXTENSION') });
  expect(await off({ carregadas: '' })).toMatchObject({ why: 'config', after: '' });
  expect(await off({ esquema: null, carregadas: null })).toMatchObject({ why: 'config', sql: '' });
  expect(await off({ esquema: null, disponivel: false })).toMatchObject({ why: 'missing' });
});

it('only offers the plan the server can build', async () => {
  const first = async (p: object, r: object) => {
    const h = await readHeavy(server([['pg_extension', { ...pg, ...p }], ['pg_stat_statements', { ...row, ...r }]]), 'postgres', 'total_ms', 24);
    return h.kind === 'list' && h.queries[0].plannable;
  };
  expect(await first({}, {})).toBe(true);
  expect(await first({ versao: 150000 }, {})).toBe(false);
  expect(await first({ versao: 150000 }, { consulta: 'SELECT 1' })).toBe(true);
  expect(await first({}, { aqui: false })).toBe(false);
  expect(await first({}, { consulta: 'VACUUM t' })).toBe(false);
  expect(explainSql('postgres', row.consulta, false)).toBe(`EXPLAIN (GENERIC_PLAN, FORMAT JSON) ${row.consulta}`);
  expect(explainSql('postgres', 'SELECT 1', false)).toBe('EXPLAIN (FORMAT JSON) SELECT 1');
  // Older servers don't know GENERIC_PLAN, so a price isn't taken for a parameter.
  expect(explainSql('postgres', "SELECT 'US$10'", false)).not.toContain('GENERIC');
  const h = await readHeavy(server([['pg_extension', pg], ['pg_stat_statements', { ...row, consulta: 'SELECT s.queryid FROM pg_stat_statements s' }]]), 'postgres', 'total_ms', 24);
  expect(h).toMatchObject({ queries: [] });
});

it('tells which queries are its own', async () => {
  const of = async (consulta: string, exemplo: string | null = null) => {
    const h = await readHeavy(server([['system.query_log', { ...row, consulta, exemplo }]]), 'clickhouse', 'total_ms', 24);
    return h.kind === 'list' && h.queries[0].ours;
  };
  expect(await of('SELECT database FROM system.parts', 'SELECT /* Sonda */ database FROM system.parts')).toBe(true);
  // What the versions before the signature left in the server's list.
  expect(await of('SELECT database, toFloat64(sum(bytes_on_disk)) FROM system.parts WHERE active GROUP BY database')).toBe(true);
  expect(await of('SELECT database, sum(bytes_on_disk) FROM system.parts GROUP BY 1')).toBe(false);
  for (const book of [SESSIONS, WAITS, HELD]) if (book.postgres) expect(book.postgres).toMatch(/^\w+ \/\* Sonda \*\/ /);
});

it('reads servers that keep no sample, and prefers the Query Store', async () => {
  const sent: string[] = [];
  const maria = await readHeavy(server([['QUERY_SAMPLE_TEXT', new Error("Unknown column 'QUERY_SAMPLE_TEXT'")], ['events_statements', { ...row, exemplo: null }]], sent), 'mysql', 'total_ms', 24);
  expect(maria).toMatchObject({ kind: 'list', byPeriod: false, queries: [{ calls: 4, totalMs: 80, sample: null, plannable: false }] });
  expect(sent).toHaveLength(2);
  const store = (state: number | Error) => readHeavy(server([['database_query_store_options', state instanceof Error ? state : { ligado: state }], ['', row]]), 'sqlserver', 'total_ms', 24);
  expect(await store(2)).toMatchObject({ store: true, byPeriod: true });
  expect(await store(0)).toMatchObject({ store: false, byPeriod: false });
  expect(await store(new Error('no permission'))).toMatchObject({ store: false });
});

it('fills in the charts ClickHouse describes', () => {
  const sql = chartSql({ title: 'x', sql: 'INTERVAL {rounding:UInt32} SECOND … {seconds:UInt32} … {seconds:UInt32}' }, 3600);
  expect(sql).toBe('INTERVAL 30 SECOND … 3600 … 3600');
  expect(chartPoints(rs({ t: 10, TCP_Connections: '3' }))).toEqual({ t: [10], series: [{ name: 'TCP Connections', values: [3] }] });
});
