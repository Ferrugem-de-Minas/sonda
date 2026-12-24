/** The heaviest queries and the metrics over time, for the screens and the MCP. */
import type { Cell, ResultSet } from '../../api/types';
import { tr } from '../i18n';
import { HEAVY } from './serverSql';

export type Run = (sql: string) => Promise<ResultSet>;
export type HeavySort = 'total_ms' | 'media_ms' | 'vezes' | 'lidas';

export interface HeavyQuery {
  id: string;
  /** The query without its values. */
  text: string;
  /** One real run of it, when the server keeps one. */
  sample: string | null;
  calls: number;
  totalMs: number;
  meanMs: number;
  maxMs: number | null;
  rows: number | null;
  read: number | null;
  memory: number | null;
  errors: number;
  noIndex: boolean;
  /** Asked by Sonda itself, by the panel, the sessions or the locks. */
  ours: boolean;
  user: string;
  database: string;
  last: string;
  /** The text can be sent to the server as it is, to see its plan. */
  plannable: boolean;
}

export type Heavy =
  | { kind: 'list'; queries: HeavyQuery[]; /** The server keeps the date of each run, so the period can be chosen. */ byPeriod: boolean; store: boolean; hidden: boolean }
  /** The server doesn't count yet. `create`: one command turns it on. `config`: it also needs a restart. `log`: ClickHouse has no log. */
  | { kind: 'off'; why: 'create' | 'config' | 'missing' | 'performance_schema' | 'log'; sql: string; /** What to run after the restart. */ after: string };

const objects = (rs: ResultSet): Record<string, Cell>[] => rs.rows.map((r) => Object.fromEntries(rs.columns.map((c, i) => [c.name.toLowerCase(), r[i]])));
const num = (v: Cell | undefined) => (v == null || v === '' ? null : Number(v));
const str = (v: Cell | undefined) => (v == null ? '' : String(v));
const yes = (v: Cell | undefined) => v === true || v === 1 || v === '1' || v === 't' || v === 'true';

/** The statement that lists them, in this order and period. */
export function heavySql(engine: string, sort: HeavySort, hours: number, schema?: string): string {
  let sql = HEAVY[engine].replace('ORDER BY total_ms DESC', `ORDER BY ${sort} DESC`).replaceAll('INTERVAL 24 HOUR', `INTERVAL ${Math.round(hours)} HOUR`).replace('HOUR, -24', `HOUR, -${Math.round(hours)}`);
  if (schema) sql = sql.replace('FROM pg_stat_statements s', `FROM "${schema.replace(/"/g, '""')}".pg_stat_statements s`);
  return sql;
}

const POSTGRES = `SELECT current_setting('server_version_num')::int AS versao,
  (SELECT n.nspname FROM pg_extension e JOIN pg_namespace n ON n.oid = e.extnamespace WHERE e.extname = 'pg_stat_statements') AS esquema,
  (SELECT setting FROM pg_settings WHERE name = 'shared_preload_libraries') AS carregadas,
  EXISTS (SELECT 1 FROM pg_available_extensions WHERE name = 'pg_stat_statements') AS disponivel`;
const CREATE = 'CREATE EXTENSION IF NOT EXISTS pg_stat_statements;';

/** What to run to turn the counting on, keeping the libraries that are already loaded. */
export function loadSql(loaded: string | null): string {
  // Unknown to this account: a command would unload what the server already loads.
  if (loaded === null) return '';
  const names = loaded.split(',').map((n) => n.trim().replace(/^"|"$/g, '')).filter((n) => n && n !== 'pg_stat_statements');
  // Each name in its own quotes: together they would be one library with a comma in its name.
  return `ALTER SYSTEM SET shared_preload_libraries = ${[...names, 'pg_stat_statements'].map((n) => `'${n.replace(/'/g, "''")}'`).join(', ')};`;
}

/** What these screens run to read the statistics would only get in the way. */
const OURS = /pg_stat_statements|pg_available_extensions|events_statements_summary_by_digest|system\.(query_log|dashboards)|metric_log|dm_exec_query_stats|query_store_|v\$sql\b/i;

/** The signature these screens put in what they repeat, and how the panel asked for the sizes before having one. */
const SIGNED = /\/\*\s*Sonda\s*\*\/|^SELECT database, toFloat64\(sum\(bytes_on_disk\)\) FROM system\.parts|^SELECT datname::text, pg_database_size\(oid\)::float8 FROM pg_database|^SELECT TABLE_SCHEMA, SUM\(DATA_LENGTH \+ INDEX_LENGTH\) FROM information_schema/;

function plannable(engine: string, text: string, version: number, here: boolean): boolean {
  if (!here || !/^\s*(\/\*[\s\S]*?\*\/\s*)*(select|with|insert|update|delete|merge)\b/i.test(text)) return false;
  switch (engine) {
    case 'postgres':
      return version >= 160000 || !/\$\d+/.test(text);
    // The server keeps only the beginning of long queries.
    case 'mysql':
      return !text.endsWith('...');
    case 'clickhouse':
      return /^\s*(select|with)\b/i.test(text);
    case 'sqlserver':
      return !/@\w/.test(text);
    default:
      return true;
  }
}

export async function readHeavy(run: Run, engine: string, sort: HeavySort, hours: number): Promise<Heavy> {
  let version = 0;
  let schema: string | undefined;
  let store = false;
  let rs: ResultSet;
  if (engine === 'postgres') {
    const [p] = objects(await run(POSTGRES));
    version = num(p.versao) ?? 0;
    const loaded = p.carregadas == null ? null : String(p.carregadas);
    const ready = loaded?.includes('pg_stat_statements') ?? false;
    if (!p.esquema && !yes(p.disponivel)) return { kind: 'off', why: 'missing', sql: '', after: '' };
    if (!p.esquema && ready) return { kind: 'off', why: 'create', sql: CREATE, after: '' };
    if (!p.esquema || (loaded !== null && !ready)) return { kind: 'off', why: 'config', sql: loadSql(loaded), after: p.esquema ? '' : CREATE };
    schema = String(p.esquema);
  }
  if (engine === 'sqlserver') {
    // Without permission, or in "master", only what is in memory.
    store = await run('SELECT actual_state AS ligado FROM sys.database_query_store_options').then((r) => (num(r.rows[0]?.[0]) ?? 0) > 0 && Number(r.rows[0][0]) < 3, () => false);
  }
  const sql = heavySql(store ? 'sqlserver_store' : engine, sort, hours, schema);
  try {
    rs = await run(sql);
  } catch (e) {
    const msg = String((e as Error).message ?? e);
    if (engine === 'postgres' && /shared_preload_libraries/.test(msg)) return { kind: 'off', why: 'config', sql: '', after: '' };
    if (engine === 'clickhouse' && /UNKNOWN_TABLE|query_log.*(does not exist|doesn't exist)|Unknown table/i.test(msg)) return { kind: 'off', why: 'log', sql: '', after: '' };
    // MariaDB and MySQL 5.7 don't keep a sample.
    if (engine === 'mysql' && /QUERY_SAMPLE_TEXT/.test(msg)) rs = await run(sql.replace('QUERY_SAMPLE_TEXT AS exemplo', 'NULL AS exemplo'));
    else throw e;
  }
  if (engine === 'mysql' && !rs.rows.length) {
    const on = await run('SELECT @@performance_schema AS ligado').then((r) => yes(r.rows[0]?.[0]), () => true);
    if (!on) return { kind: 'off', why: 'performance_schema', sql: '[mysqld]\nperformance_schema = ON', after: '' };
  }
  const list = objects(rs).filter((r) => !OURS.test(str(r.consulta)));
  // PostgreSQL hides the text of what other accounts ran.
  const hidden = list.some((r) => r.consulta === '<insufficient privilege>');
  const queries = list.map((r): HeavyQuery => {
    const text = str(r.consulta).trim();
    const sample = r.exemplo ? String(r.exemplo).trim() : null;
    const calls = num(r.vezes) ?? 0;
    const read = num(r.lidas);
    return {
      id: str(r.id), text, sample, calls, read,
      totalMs: num(r.total_ms) ?? 0, meanMs: num(r.media_ms) ?? 0, maxMs: num(r.max_ms), rows: num(r.linhas), memory: num(r.memoria), errors: num(r.erros) ?? 0,
      // MySQL also counts whole reads of tiny tables, which need no index.
      noIndex: (num(r.sem_indice) ?? 0) > 0 && (read ?? 0) / Math.max(1, calls) > 1000,
      // ClickHouse puts together what is only different in the comments, and shows one of them.
      ours: (num(r.nossa) ?? 0) > 0 || SIGNED.test(sample ?? text) || SIGNED.test(text),
      user: str(r.usuario), database: str(r.banco), last: str(r.ultima),
      plannable: engine === 'mysql' && !sample ? false : plannable(engine, sample ?? text, version, r.aqui === undefined || yes(r.aqui)),
    };
  });
  return { kind: 'list', queries, byPeriod: engine === 'clickhouse' || store, store, hidden };
}

/** The server's refusals, with what to ask for. */
export function heavyProblem(engine: string, msg: string): string {
  if (engine === 'mysql' && /denied/i.test(msg)) return tr('Esta conta não pode ver as estatísticas. Peça leitura nelas: GRANT SELECT ON performance_schema.* TO sua_conta.', "This account can't see the statistics. Ask for read access to them: GRANT SELECT ON performance_schema.* TO your_account.");
  if (engine === 'oracle' && /ORA-00942|ORA-01031/.test(msg)) return tr('Esta conta não pode ver as estatísticas. Peça: GRANT SELECT ON v_$sql TO sua_conta.', "This account can't see the statistics. Ask for: GRANT SELECT ON v_$sql TO your_account.");
  if (engine === 'sqlserver' && /permission|VIEW (ANY|SERVER|DATABASE)/i.test(msg)) return tr('Esta conta não pode ver as estatísticas. Peça a permissão VIEW SERVER STATE.', "This account can't see the statistics. Ask for the VIEW SERVER STATE permission.");
  if (engine === 'clickhouse' && /ACCESS_DENIED|Not enough privileges/i.test(msg)) return tr('Esta conta não pode ver as estatísticas. Peça: GRANT SELECT ON system.* TO sua_conta.', "This account can't see the statistics. Ask for: GRANT SELECT ON system.* TO your_account.");
  return msg;
}

/** Oracle lists only the first thousand characters. */
export async function fullText(run: Run, engine: string, q: HeavyQuery): Promise<string> {
  if (engine !== 'oracle' || q.text.length < 990) return q.sample ?? q.text;
  const rs = await run(`SELECT sql_fulltext FROM v$sql WHERE sql_id = '${q.id.replace(/\W/g, '')}' AND ROWNUM = 1`);
  return str(rs.rows[0]?.[0]) || q.text;
}

// ------------------------------------------------------------ metrics over time (ClickHouse)

export interface MetricChart {
  title: string;
  sql: string;
}
export interface ChartPoints {
  /** Seconds since 1970. */
  t: number[];
  series: { name: string; values: number[] }[];
}

/** The charts the server itself describes, the same as in its /dashboard page. */
export async function readCharts(run: Run): Promise<MetricChart[]> {
  const rs = await run("SELECT title, query FROM system.dashboards WHERE dashboard = 'Overview'");
  return rs.rows.map((r) => ({ title: String(r[0]), sql: String(r[1]) }));
}

export const chartSql = (c: MetricChart, seconds: number) =>
  c.sql.replace(/\{rounding:\w+\}/g, String(Math.max(1, Math.floor(seconds / 120)))).replace(/\{seconds:\w+\}/g, String(Math.floor(seconds)));

export function chartPoints(rs: ResultSet): ChartPoints {
  return {
    t: rs.rows.map((r) => Number(r[0])),
    series: rs.columns.slice(1).map((c, i) => ({ name: c.name.replace(/_/g, ' '), values: rs.rows.map((r) => Number(r[i + 1] ?? 0)) })),
  };
}

export type Unit = 'bytes' | 'share' | 'number';
export const chartUnit = (title: string): Unit => (/bytes|memory|read from/i.test(title) ? 'bytes' : /OS CPU Usage/i.test(title) ? 'share' : 'number');

/** They count rows read, not blocks, and the query belongs to a database of the server. */
export const COUNTS_ROWS = ['mysql', 'clickhouse'];
/** They count since someone reset the statistics. */
export const SINCE_RESET = ['postgres', 'mysql'];

/** What the button of the plan says about a query. */
export function planHint(engine: string, database: string | undefined, q: HeavyQuery): string {
  if (q.plannable) return tr('Mostra como o banco executa, sem rodar a consulta', 'Shows how the database runs it, without running the query');
  if (engine === 'postgres' && q.database && q.database !== database) return tr(`Rodou no banco "${q.database}": conecte nele para ver o plano`, `It ran in the database "${q.database}": connect to it to see the plan`);
  if (engine === 'postgres' && /\$\d/.test(q.text)) return tr('Os valores não ficam guardados: abra no editor e troque $1, $2… por valores reais', "The values aren't kept: open it in the editor and replace $1, $2… with real values");
  return tr('O servidor não guarda o bastante deste comando para montar o plano', "The server doesn't keep enough of this command to build the plan");
}
