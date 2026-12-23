import { qualified, quoteIdent } from '../../lib/dialects.svelte';

export interface BuilderTable {
  /** Name in the query, unique. */
  alias: string;
  schema: string;
  name: string;
  columns: { name: string; type: string; key: boolean }[];
}
export type JoinKind = 'INNER' | 'LEFT' | 'RIGHT' | 'FULL';
/** `left` was in the query before; `right` is the table that the join brings. */
export interface BuilderJoin {
  kind: JoinKind;
  left: string;
  leftColumns: string[];
  right: string;
  rightColumns: string[];
}
export type Aggregate = '' | 'COUNT' | 'COUNT DISTINCT' | 'SUM' | 'AVG' | 'MIN' | 'MAX';
export interface BuilderField {
  table: string;
  column: string;
  show: boolean;
  aggregate: Aggregate;
  as: string;
  op: string;
  value: string;
  sort: '' | 'ASC' | 'DESC';
}
export interface Query {
  tables: BuilderTable[];
  joins: BuilderJoin[];
  fields: BuilderField[];
  distinct: boolean;
  limit: number | null;
}

export const OPS = ['=', '<>', '>', '>=', '<', '<=', 'LIKE', 'NOT LIKE', 'IN', 'BETWEEN', 'IS NULL', 'IS NOT NULL'];
export const takesValue = (op: string) => !!op && !op.startsWith('IS ');

const NUMERIC = /int|serial|numeric|decimal|number|float|double|real|money/i;

/** What was typed as SQL: numbers as they are, the rest between quotes; `=` in front keeps an expression. */
export function literal(text: string, type: string, driver: string): string {
  const t = text.trim();
  if (t.startsWith('=')) return t.slice(1).trim();
  if (/^null$/i.test(t)) return 'NULL';
  if (NUMERIC.test(type) && /^-?\d+(\.\d+)?$/.test(t)) return t;
  if (/bool/i.test(type) && /^(true|false)$/i.test(t)) return t.toUpperCase();
  const inside = ['mysql', 'clickhouse', 'hive'].includes(driver) ? t.replace(/\\/g, '\\\\') : t;
  return `'${inside.replace(/'/g, "''")}'`;
}

export function toSql(q: Query, driver: string): string {
  if (!q.tables.length) return '';
  const id = (n: string) => quoteIdent(n, driver);
  const byAlias = new Map(q.tables.map((t) => [t.alias, t]));
  const typeOf = (f: BuilderField) => byAlias.get(f.table)?.columns.find((c) => c.name === f.column)?.type ?? '';
  const col = (f: { table: string; column: string }) => `${id(f.table)}.${id(f.column)}`;
  const value = (f: BuilderField) => (f.aggregate === 'COUNT DISTINCT' ? `COUNT(DISTINCT ${col(f)})` : f.aggregate ? `${f.aggregate}(${col(f)})` : col(f));
  const named = (t: BuilderTable) => `${qualified(t.schema, t.name, driver)}${t.alias === t.name ? '' : ` ${id(t.alias)}`}`;
  const fields = q.fields.filter((f) => byAlias.has(f.table));

  const shown = fields.filter((f) => f.show);
  const list = shown.map((f) => `${value(f)}${f.as.trim() ? ` AS ${id(f.as.trim())}` : ''}`);
  const what = list.length > 1 ? `\n  ${list.join(',\n  ')}` : ` ${list[0] ?? '*'}`;
  const lines = [`SELECT${q.distinct ? ' DISTINCT' : ''}${q.limit && driver === 'sqlserver' ? ` TOP ${q.limit}` : ''}${what}`];

  const joined = new Set<string>();
  const [first, ...rest] = q.tables;
  joined.add(first.alias);
  lines.push(`FROM ${named(first)}`);
  // Each table comes in when a join ties it to one already there.
  const waiting = [...rest];
  while (waiting.length) {
    let at = waiting.findIndex((t) => q.joins.some((j) => (j.right === t.alias && joined.has(j.left)) || (j.left === t.alias && joined.has(j.right))));
    const tied = at >= 0;
    if (!tied) at = 0;
    const [t] = waiting.splice(at, 1);
    if (!tied) lines.push(`CROSS JOIN ${named(t)}`);
    else {
      const links = q.joins.filter((j) => (j.right === t.alias && joined.has(j.left)) || (j.left === t.alias && joined.has(j.right)));
      const turned = links[0].left === t.alias;
      const kind = turned && links[0].kind === 'LEFT' ? 'RIGHT' : turned && links[0].kind === 'RIGHT' ? 'LEFT' : links[0].kind;
      const on = links.flatMap((j) => j.leftColumns.map((c, i) => `${id(j.right)}.${id(j.rightColumns[i])} = ${id(j.left)}.${id(c)}`));
      lines.push(`${kind === 'INNER' ? '' : `${kind} `}JOIN ${named(t)} ON ${on.join(' AND ')}`);
    }
    joined.add(t.alias);
  }

  const condition = (f: BuilderField) => {
    const type = f.aggregate ? 'number' : typeOf(f);
    const lit = (s: string) => literal(s, type, driver);
    if (!takesValue(f.op)) return `${value(f)} ${f.op}`;
    if (f.op === 'IN') return `${value(f)} IN (${f.value.split(',').filter((s) => s.trim()).map(lit).join(', ')})`;
    if (f.op === 'BETWEEN') {
      const [a, b] = f.value.split(/\s+(?:and|e)\s+|,/i);
      return `${value(f)} BETWEEN ${lit(a ?? '')} AND ${lit(b ?? a ?? '')}`;
    }
    return `${value(f)} ${f.op} ${lit(f.value)}`;
  };
  const filters = fields.filter((f) => f.op && (!takesValue(f.op) || f.value.trim()));
  const where = filters.filter((f) => !f.aggregate).map(condition);
  const having = filters.filter((f) => f.aggregate).map(condition);
  if (where.length) lines.push(`WHERE ${where.join('\n  AND ')}`);
  if (fields.some((f) => f.aggregate && (f.show || f.op || f.sort))) {
    const by = [...new Set(fields.filter((f) => !f.aggregate && (f.show || f.sort)).map(col))];
    if (by.length) lines.push(`GROUP BY ${by.join(', ')}`);
  }
  if (having.length) lines.push(`HAVING ${having.join('\n  AND ')}`);
  const order = fields.filter((f) => f.sort).map((f) => `${value(f)}${f.sort === 'DESC' ? ' DESC' : ''}`);
  if (order.length) lines.push(`ORDER BY ${order.join(', ')}`);
  if (q.limit && driver !== 'sqlserver') lines.push(driver === 'oracle' || driver === 'ansi' ? `FETCH FIRST ${q.limit} ROWS ONLY` : `LIMIT ${q.limit}`);
  return lines.join('\n') + ';';
}
