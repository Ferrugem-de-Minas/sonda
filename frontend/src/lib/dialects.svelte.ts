/** What changes from one kind of database to another, for every screen and the MCP. */
import type { Dialect } from '../api/types';

/** The databases Sonda speaks to by itself; the others are reached through a JDBC driver. */
export const NATIVE: readonly string[] = ['postgres', 'mysql', 'sqlite', 'clickhouse'];
export const overJdbc = (dialect: string | undefined) => !!dialect && !NATIVE.includes(dialect);

const LABEL: Record<Dialect, string> = { postgres: 'PostgreSQL', mysql: 'MySQL', sqlite: 'SQLite', clickhouse: 'ClickHouse', oracle: 'Oracle', sqlserver: 'SQL Server', ansi: 'SQL', hive: 'SQL' };
export const DEFAULT_PORT: Record<Dialect, number | null> = { postgres: 5432, mysql: 3306, sqlite: null, clickhouse: 8123, oracle: 1521, sqlserver: 1433, ansi: null, hive: null };

interface Reached {
  driver: Dialect;
  jdbc?: { driver: string } | null;
}

/** Names of the JDBC drivers, filled in once the list is read. */
export const driverNames: Record<string, string> = $state({});

export const databaseLabel = (c: Reached) => (c.jdbc && driverNames[c.jdbc.driver]) || LABEL[c.driver] || c.driver;

const BADGE: Record<string, string> = {
  postgres: 'PG', mysql: 'MY', sqlite: 'SQ', clickhouse: 'CH', oracle: 'OR', sqlserver: 'MS', sybase: 'SY', snowflake: 'SF', bigquery: 'BQ', redshift: 'RS', databricks: 'DX', duckdb: 'DU', mongodb: 'MG',
  elasticsearch: 'ES', opensearch: 'OS', firebird: 'FB', cassandra: 'CA', trevo: 'TR', db2: 'D2', h2: 'H2', 'h2-server': 'H2', hsqldb: 'HS', csv: 'CSV', access: 'AC', spark: 'SP', spanner: 'GS', iris: 'IR', hive: 'HV',
};
/** Two or three letters that identify the database in lists. */
export function badge(c: Reached): string {
  const id = c.jdbc?.driver ?? c.driver;
  return BADGE[id] ?? (driverNames[id] ?? LABEL[c.driver] ?? id).replace(/^(apache|ibm|sap|google|amazon|microsoft) /i, '').slice(0, 2).toUpperCase();
}

// Words that can't be used as a bare name in at least one of the databases.
const RESERVED = new Set(
  ('all alter analyse analyze and any array as asc asymmetric authorization between binary both by case cast check collate column constraint create cross current current_date current_role current_schema current_time current_timestamp current_user database default deferrable delete desc distinct do drop else end except exec exists false fetch file for foreign freeze from full function grant group having ilike in index initially inner insert intersect into is isnull join key kill lateral leading left level like limit localtime localtimestamp lock mode natural not notnull null number of off offset on only open option or order outer overlaps percent placing plan primary procedure public range references returning revoke right row rows schema select session session_user set similar size some start symmetric sysdate table then to top trailing trigger true uid union unique update use user using values variadic verbose view when where window with')
    .split(' '),
);

export function quoteIdent(name: string, dialect: string | undefined): string {
  // `public` is only reserved in Oracle and SQL Server, and every PostgreSQL has one.
  const reserved = RESERVED.has(name.toLowerCase()) && !(name === 'public' && (dialect === 'postgres' || dialect === 'sqlite'));
  switch (dialect) {
    case 'mysql':
      return '`' + name.replace(/`/g, '``') + '`';
    case 'hive':
      return /^[a-z_][a-z0-9_]*$/.test(name) && !reserved ? name : '`' + name.replace(/`/g, '``') + '`';
    case 'clickhouse':
      // ClickHouse names are case-sensitive, so mixed case can stay bare.
      return /^[A-Za-z_][A-Za-z0-9_]*$/.test(name) ? name : '`' + name.replace(/\\/g, '\\\\').replace(/`/g, '\\`') + '`';
    case 'oracle':
      return /^[A-Z][A-Z0-9_$#]*$/.test(name) && !reserved ? name : '"' + name.replace(/"/g, '""') + '"';
    case 'sqlserver':
      return /^[A-Za-z_][A-Za-z0-9_]*$/.test(name) && !reserved ? name : '[' + name.replace(/]/g, ']]') + ']';
    case 'ansi':
      // Which case a bare name takes is not known here.
      return '"' + name.replace(/"/g, '""') + '"';
    default:
      return /^[a-z_][a-z0-9_]*$/.test(name) && !reserved ? name : '"' + name.replace(/"/g, '""') + '"';
  }
}

/** The parts of a schema name that came from a JDBC driver: `sales.dbo`, `"my.db".dbo`. */
export function placeParts(place: string): string[] {
  const out = [''];
  let quoted = false;
  for (let i = 0; i < place.length; i++) {
    const c = place[i];
    if (c === '"' && quoted && place[i + 1] === '"') {
      out[out.length - 1] += '"';
      i++;
    } else if (c === '"') quoted = !quoted;
    else if (c === '.' && !quoted) out.push('');
    else out[out.length - 1] += c;
  }
  return out;
}

/** `schema.name`, quoted for the database. */
export function qualified(schema: string, name: string, dialect: string | undefined): string {
  const parts = overJdbc(dialect) ? placeParts(schema).filter(Boolean) : [schema];
  return [...parts, name].map((p) => quoteIdent(p, dialect)).join('.');
}

/** `SELECT columns FROM from` cut at `n` rows, `rest` being WHERE and ORDER BY. */
export function selectFirst(columns: string, from: string, n: number, dialect: string | undefined, rest = ''): string {
  const tail = rest ? `\n${rest}` : '';
  if (dialect === 'sqlserver') return `SELECT TOP ${n} ${columns}\nFROM ${from}${tail}`;
  if (dialect === 'oracle') return `SELECT ${columns}\nFROM ${from}${tail}\nFETCH FIRST ${n} ROWS ONLY`;
  return `SELECT ${columns}\nFROM ${from}${tail}\nLIMIT ${n}`;
}

/** The statement that shows the plan of another, and whether it runs it. */
export function explainSql(dialect: string, body: string, analyze: boolean): string {
  switch (dialect) {
    case 'postgres':
      // With $1 in the place of values, PostgreSQL 16 and newer can still show the plan.
      return `EXPLAIN (${analyze ? 'ANALYZE, BUFFERS, ' : /\$\d/.test(body.replace(/'(?:[^']|'')*'/g, '')) ? 'GENERIC_PLAN, ' : ''}FORMAT JSON) ${body}`;
    case 'mysql':
      return `EXPLAIN ${analyze ? 'ANALYZE' : 'FORMAT=TREE'} ${body}`;
    case 'sqlite':
      return `EXPLAIN QUERY PLAN ${body}`;
    case 'clickhouse':
      return `EXPLAIN ${analyze ? 'PIPELINE' : 'indexes = 1'} ${body}`;
    case 'oracle':
      return `EXPLAIN PLAN FOR ${body};\nSELECT plan_table_output AS plan FROM TABLE(DBMS_XPLAN.DISPLAY())`;
    case 'sqlserver':
      return `SET SHOWPLAN_ALL ON\nGO\n${body}\nGO\nSET SHOWPLAN_ALL OFF`;
    default:
      return `EXPLAIN ${body}`;
  }
}
/** Databases where the plan can also run the statement and measure it. */
export const canAnalyze = (dialect: string) => ['postgres', 'mysql', 'clickhouse'].includes(dialect);

/** The language sql-formatter uses. */
export const FORMATTER = { postgres: 'postgresql', mysql: 'mysql', sqlite: 'sqlite', clickhouse: 'clickhouse', oracle: 'plsql', sqlserver: 'transactsql', ansi: 'sql', hive: 'hive' } as const;

/** Objects whose tab shows their code, not rows. */
export const CODE_KINDS = ['function', 'procedure', 'trigger', 'sequence', 'event', 'extension', 'package', 'synonym', 'type'];

/** Column types offered when creating a table or importing a file. */
export const COLUMN_TYPES: Partial<Record<Dialect, string[]>> = {
  oracle: ['NUMBER(10)', 'NUMBER(19)', 'NUMBER(18,2)', 'BINARY_DOUBLE', 'VARCHAR2(255 CHAR)', 'NVARCHAR2(255)', 'CLOB', 'DATE', 'TIMESTAMP(6)', 'TIMESTAMP(6) WITH TIME ZONE', 'CHAR(1)', 'RAW(16)', 'BLOB'],
  sqlserver: ['int', 'bigint', 'int identity', 'bigint identity', 'decimal(18,2)', 'float', 'bit', 'nvarchar(255)', 'nvarchar(max)', 'varchar(255)', 'date', 'datetime2', 'datetimeoffset', 'uniqueidentifier', 'varbinary(max)'],
  ansi: ['INTEGER', 'BIGINT', 'SMALLINT', 'DECIMAL(18,2)', 'DOUBLE PRECISION', 'BOOLEAN', 'VARCHAR(255)', 'CHAR(1)', 'DATE', 'TIME', 'TIMESTAMP'],
  hive: ['INT', 'BIGINT', 'DECIMAL(18,2)', 'DOUBLE', 'BOOLEAN', 'STRING', 'DATE', 'TIMESTAMP', 'BINARY'],
};
