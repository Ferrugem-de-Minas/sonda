import { tr } from '../../lib/i18n';
import type { Dialect } from '../../api/types';
import type { DriverStatus } from '../../api/generated/DriverStatus';

/** One database of the gallery: reached by Sonda itself or through a JDBC driver. */
export interface Choice {
  key: string;
  name: string;
  hint: string;
  dialect: Dialect;
  /** JDBC driver; none when Sonda speaks to the database by itself. */
  driver?: string;
  port?: number | null;
  sslMode?: string;
  color: string;
  group: Group;
  /** Other words that find it. */
  words?: string;
}

export type Group = 'main' | 'compatible' | 'server' | 'warehouse' | 'file' | 'custom';

export const GROUPS: { id: Group; label: string }[] = [
  { id: 'main', label: tr('Mais usados', 'Most used') },
  { id: 'custom', label: tr('Seus drivers', 'Your drivers') },
  { id: 'compatible', label: tr('Compatíveis com PostgreSQL ou MySQL', 'Compatible with PostgreSQL or MySQL') },
  { id: 'file', label: tr('Arquivos', 'Files') },
  { id: 'warehouse', label: tr('Análise e nuvem', 'Analytics and cloud') },
  { id: 'server', label: tr('Outros servidores', 'Other servers') },
];

const NATIVE: Choice[] = [
  { key: 'postgres', name: 'PostgreSQL', hint: tr('Direto, sem driver', 'Direct, no driver'), dialect: 'postgres', color: '#5b8fd6', group: 'main', words: 'pg postgis' },
  { key: 'mysql', name: 'MySQL', hint: tr('Direto, sem driver', 'Direct, no driver'), dialect: 'mysql', color: '#e39b3b', group: 'main' },
  { key: 'mariadb', name: 'MariaDB', hint: tr('Direto, sem driver', 'Direct, no driver'), dialect: 'mysql', color: '#b98555', group: 'main' },
  { key: 'sqlite', name: 'SQLite', hint: tr('Um arquivo do computador', 'A file on your computer'), dialect: 'sqlite', color: '#4fa9d8', group: 'main' },
  { key: 'clickhouse', name: 'ClickHouse', hint: tr('Direto, sem driver', 'Direct, no driver'), dialect: 'clickhouse', color: '#e8cf2e', group: 'main' },
  ...(
    [
      ['supabase', 'Supabase', 'postgres', 5432, '#46b97f', 'require'],
      ['neon', 'Neon', 'postgres', 5432, '#32c7a0', 'require'],
      ['cockroach', 'CockroachDB', 'postgres', 26257, '#8a63e8'],
      ['timescale', 'TimescaleDB', 'postgres', 5432, '#e0b83a'],
      ['greenplum', 'Greenplum', 'postgres', 5432, '#4aa564'],
      ['aurora-pg', 'Amazon RDS / Aurora PostgreSQL', 'postgres', 5432, '#5b8fd6'],
      ['alloydb', 'Google AlloyDB / Cloud SQL', 'postgres', 5432, '#6a93e8'],
      ['aurora-my', 'Amazon RDS / Aurora MySQL', 'mysql', 3306, '#e39b3b'],
      ['tidb', 'TiDB', 'mysql', 4000, '#dd5a57'],
      ['planetscale', 'PlanetScale', 'mysql', 3306, '#9aa3b8', 'require'],
      ['singlestore', 'SingleStore', 'mysql', 3306, '#a45ee0'],
      ['oceanbase', 'OceanBase', 'mysql', 2881, '#3e8bea'],
      ['doris', 'Apache Doris / StarRocks', 'mysql', 9030, '#4c9bd6'],
    ] as [string, string, Dialect, number, string, string?][]
  ).map(([key, name, dialect, port, color, sslMode]) => ({
    key,
    name,
    hint: '',
    dialect,
    port,
    color,
    sslMode,
    group: 'compatible' as const,
  })),
];

const COLORS: Record<string, string> = {
  postgresql: '#5b8fd6', oracle: '#e0563f', sqlserver: '#d3544f', db2: '#4fae72', snowflake: '#4fb9e6', bigquery: '#5d8ff0', redshift: '#5b7fd9', databricks: '#ef5f45', duckdb: '#e9d13b', h2: '#5f7de0', 'h2-server': '#5f7de0',
  mongodb: '#57a85c', neo4j: '#4d95d8', elasticsearch: '#3fbdb0', opensearch: '#3d8fc4', firebird: '#ec7b32', hana: '#3f9ad8', teradata: '#ee7f3b', trino: '#d56fc0', presto: '#5a9ce0', hive: '#e4c33c', spark: '#ea7a35', trevo: '#5ccf8e', access: '#b8485a', csv: '#61b27a',
  spanner: '#5d8ff0', sybase: '#5a8bd0', vertica: '#8d99ad', yugabyte: '#ef7440', iris: '#4a90b8', exasol: '#62b45f', druid: '#46c1d9', pinot: '#d44f83',
};
const MAIN = ['oracle', 'sqlserver'];
const WAREHOUSE = ['snowflake', 'bigquery', 'redshift', 'databricks', 'trino', 'presto', 'hive', 'spark', 'drill', 'pinot', 'druid', 'vertica', 'exasol', 'teradata', 'spanner', 'timestream', 'mongodb', 'elasticsearch', 'opensearch', 'neo4j', 'iotdb', 'tdengine'];
const WORDS: Record<string, string> = { postgresql: 'pg gssapi sso active directory', sqlserver: 'mssql microsoft azure synapse', oracle: 'ojdbc', hana: 'sap', db2: 'ibm', athena: 'aws', csv: 'planilha texto spreadsheet text', access: 'mdb accdb', duckdb: 'parquet' };

export const colorOf = (driver: string | undefined, dialect: Dialect) => COLORS[driver ?? ''] ?? NATIVE.find((c) => c.key === dialect)?.color ?? '#8691bd';

export function choices(list: DriverStatus[]): Choice[] {
  const jdbc = list
    .filter((d) => d.kind !== 'joined')
    .map((d): Choice => ({
      key: `jdbc:${d.id}`,
      name: d.id === 'csv' ? tr('Arquivos CSV', 'CSV files') : d.name,
      hint: d.id === 'postgresql' ? tr('Para entrar com a conta da empresa', 'To log in with the company account') : d.installed ? tr('Driver pronto', 'Driver ready') : d.files.some((f) => f.path) ? tr('Faltam arquivos do driver', 'Driver files are missing') : tr('Driver baixado ao conectar', 'Driver downloaded when you connect'),
      dialect: d.dialect,
      driver: d.id,
      port: d.port,
      color: colorOf(d.id, d.dialect),
      group: d.custom ? 'custom' : MAIN.includes(d.id) ? 'main' : d.kind === 'file' ? 'file' : WAREHOUSE.includes(d.id) ? 'warehouse' : 'server',
      words: WORDS[d.id],
    }));
  return [...NATIVE, ...jdbc];
}

export const choiceOf = (all: Choice[], dialect: Dialect, driver?: string | null) => all.find((c) => (driver ? c.driver === driver : !c.driver && c.key === dialect));
