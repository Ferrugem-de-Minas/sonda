/** The person's own queries as the start of a report: where they come from and what Claude is told of them. */
import { rpc } from '../../api';
import type { ResultSet } from '../../api/types';
import { tr } from '../../lib/i18n';
import { connections } from '../../state/connections.svelte';
import { projects } from '../../state/projects.svelte';
import { runner } from '../../state/runner.svelte';
import { workspace } from '../../state/workspace.svelte';
import { dashboards } from '../../state/dashboards.svelte';
import { runQuery, type ReportQuery } from '../../state/reports.svelte';
import { personal, rowsOf } from '../../lib/reportPage';

export interface Pick {
  key: string;
  group: string;
  title: string;
  connId: string;
  schema: string | null;
  sql: string;
}
export const SAMPLE = 10;
const CELL = 80;

/** A comment right above a statement usually says what it is. */
export function titleOf(sql: string, before: string): string | null {
  const inside = /^\s*(?:--+|\/\*+)\s*([^\n]*?)\s*(?:\*\/|\n|$)/.exec(sql)?.[1];
  const above = /(?:^|\n)\s*(?:--+|\/\*+)\s*([^\n]*?)\s*(?:\*\/)?\s*$/.exec(before)?.[1];
  return (inside || above || '').replace(/[:.\s]+$/, '').slice(0, 80) || null;
}
/** The statements of a text that only read, each with a name. */
export async function readable(text: string, name: string, connId: string, schema: string | null, group: string, key: string): Promise<Pick[]> {
  const dialect = connections.get(connId)?.driver;
  if (!dialect || !text.trim()) return [];
  const out: Pick[] = [];
  let end = 0;
  for (const s of await rpc('split', { sql: text, dialect })) {
    const title = titleOf(s.text, text.slice(end, s.start));
    end = s.end;
    if (await rpc('onlyReads', { sql: s.text, dialect })) out.push({ key: `${key}:${out.length}`, group, title: title ?? '', connId, schema, sql: s.text.trim() });
  }
  return out.map((p, i) => ({ ...p, title: p.title || (out.length > 1 ? `${name} ${i + 1}` : name) }));
}
/** The same query in two places is one: the first stays. */
export function unique(list: Pick[]): Pick[] {
  const key = (p: Pick) => JSON.stringify([p.connId, p.sql.replace(/^(\s|--[^\n]*\n|\/\*[\s\S]*?\*\/)*/, '').trim()]);
  const seen = new Set<string>();
  return list.filter((p) => !seen.has(key(p)) && seen.add(key(p)));
}
/** Every query at hand: open editors, dashboards and saved scripts. */
export async function candidates(connId: string): Promise<Pick[]> {
  const open = workspace.tabs.filter((t) => t.kind === 'sql');
  const boards = dashboards.list.filter((d) => projects.showsDashboard(d));
  const scripts = (await rpc('listScripts').catch(() => [])).filter((s) => !open.some((t) => t.scriptPath === s.path)).slice(0, 200);
  const none = () => [] as Pick[];
  const lists = await Promise.all([
    ...open.map((t) => readable(t.sql, t.title, t.connId, runner.sqlSchema(t) ?? null, tr('Editores abertos', 'Open editors'), t.id).catch(none)),
    ...boards.map(async (d) => d.widgets.filter((w) => connections.get(w.connId)).map((w) => ({ key: w.id, group: tr(`Painel ${d.name}`, `Dashboard ${d.name}`), title: w.title, connId: w.connId, schema: w.schema, sql: w.sql }))),
    ...scripts.map(async (s) => readable(await rpc('readScript', { path: s.path }), s.name, s.connId && connections.get(s.connId) ? s.connId : connId, null, tr('Scripts salvos', 'Saved scripts'), s.path).catch(none)),
  ]);
  return lists.flat();
}

export interface Read {
  query: ReportQuery;
  rs: ResultSet;
}
export async function readAll(queries: ReportQuery[], onstep: (q: ReportQuery) => void): Promise<Read[]> {
  const out: Read[] = [];
  for (const query of queries) {
    onstep(query);
    const rs = await runQuery(query, 'report-new');
    if (!rs.columns.length) throw new Error(tr(`${query.title}: a consulta não devolve colunas.`, `${query.title}: the query returns no columns.`));
    out.push({ query, rs });
  }
  return out;
}
export const personalIn = (reads: Read[]) => personal({ data: {}, columns: Object.fromEntries(reads.map((r) => [r.query.title ?? r.query.name, r.rs.columns.map((c) => c.name)])), updatedAt: '' });

/** What Claude is told of each query. Rows only go when the person lets them. */
export function describe(reads: Read[], sample: boolean): string {
  return reads
    .map(({ query: q, rs }) => {
      const rows = sample ? rowsOf({ ...rs, rows: rs.rows.slice(0, SAMPLE) }) : [];
      const short = (_: string, v: unknown) => (typeof v === 'string' && v.length > CELL ? `${v.slice(0, CELL)}…` : v);
      return [
        `## ${q.name}`,
        `Title: ${q.title ?? q.name}`,
        `Rows now: ${rs.rows.length}${rs.truncated ? ' or more' : ''}`,
        `Columns: ${rs.columns.map((c) => `${c.name} (${c.kind})`).join(', ')}`,
        `\`\`\`sql\n${q.sql}\n\`\`\``,
        ...(rows.length ? [`${rows.length < rs.rows.length ? 'First rows' : 'Rows'}:`, ...rows.map((r) => JSON.stringify(r, short))] : []),
      ].join('\n');
    })
    .join('\n\n');
}
