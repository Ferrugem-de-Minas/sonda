/** Execution plans read into a tree. PostgreSQL's JSON plan gets costs, row estimates and (with ANALYZE) real times. */
import type { ResultSet } from '../api/types';
import { tr } from './i18n';

export interface PlanNode {
  title: string;
  target: string;
  details: [string, string][];
  cost: number | null;
  rows: number | null;
  actualMs: number | null;
  actualRows: number | null;
  loops: number | null;
  selfMs: number | null;
  children: PlanNode[];
}

export type Plan = { kind: 'tree'; roots: PlanNode[]; planning: number | null; execution: number | null } | { kind: 'text'; text: string };

type PgPlan = Record<string, unknown> & { Plans?: PgPlan[] };

const DETAIL_KEYS = ['Index Cond', 'Recheck Cond', 'Hash Cond', 'Merge Cond', 'Join Filter', 'Filter', 'Rows Removed by Filter', 'Sort Key', 'Sort Method', 'Group Key', 'Output', 'Workers Planned', 'Shared Hit Blocks', 'Shared Read Blocks'];

function pgNode(p: PgPlan): PlanNode {
  const children = (p.Plans ?? []).map(pgNode);
  const loops = typeof p['Actual Loops'] === 'number' ? (p['Actual Loops'] as number) : null;
  const actual = typeof p['Actual Total Time'] === 'number' ? (p['Actual Total Time'] as number) * (loops ?? 1) : null;
  const childMs = children.reduce((a, c) => a + (c.actualMs ?? 0), 0);
  const target = [p['Relation Name'] && `${p['Schema'] ? p['Schema'] + '.' : ''}${p['Relation Name']}`, p['Alias'] && p['Alias'] !== p['Relation Name'] ? tr(`como ${p['Alias']}`, `as ${p['Alias']}`) : '', p['Index Name'] && tr(`índice ${p['Index Name']}`, `index ${p['Index Name']}`), p['CTE Name'] && `CTE ${p['CTE Name']}`, p['Function Name'] && `${p['Function Name']}()`]
    .filter(Boolean)
    .join(' · ');
  const details: [string, string][] = [];
  for (const k of DETAIL_KEYS) {
    const v = p[k];
    if (v === undefined || v === null || v === 0) continue;
    details.push([k, Array.isArray(v) ? v.join(', ') : String(v)]);
  }
  const join = p['Join Type'] ? `${p['Join Type']} ` : '';
  const strat = p['Strategy'] && p['Strategy'] !== 'Plain' ? ` (${p['Strategy']})` : '';
  return {
    title: `${join}${p['Node Type']}${strat}`,
    target,
    details,
    cost: typeof p['Total Cost'] === 'number' ? (p['Total Cost'] as number) : null,
    rows: typeof p['Plan Rows'] === 'number' ? (p['Plan Rows'] as number) : null,
    actualMs: actual,
    actualRows: typeof p['Actual Rows'] === 'number' ? (p['Actual Rows'] as number) : null,
    loops,
    selfMs: actual === null ? null : Math.max(0, actual - childMs),
    children,
  };
}

function sqliteTree(rs: ResultSet): PlanNode[] {
  const byId = new Map<number, PlanNode>();
  const roots: PlanNode[] = [];
  const idCol = rs.columns.findIndex((c) => c.name === 'id');
  const parentCol = rs.columns.findIndex((c) => c.name === 'parent');
  const detailCol = rs.columns.findIndex((c) => c.name === 'detail');
  for (const r of rs.rows) {
    const n: PlanNode = { title: String(r[detailCol]), target: '', details: [], cost: null, rows: null, actualMs: null, actualRows: null, loops: null, selfMs: null, children: [] };
    byId.set(Number(r[idCol]), n);
    const parent = byId.get(Number(r[parentCol]));
    if (parent) parent.children.push(n);
    else roots.push(n);
  }
  return roots;
}

/** The plan as a tree where the database gives one; else, its text. */
export function readPlan(dialect: string, rs: ResultSet): Plan {
  if (dialect === 'postgres' && rs.rows.length === 1) {
    try {
      const raw = rs.rows[0][0];
      const j = typeof raw === 'string' ? JSON.parse(raw) : raw;
      const top = Array.isArray(j) ? j[0] : j;
      return {
        kind: 'tree',
        roots: [pgNode(top.Plan as PgPlan)],
        planning: typeof top['Planning Time'] === 'number' ? (top['Planning Time'] as number) : null,
        execution: typeof top['Execution Time'] === 'number' ? (top['Execution Time'] as number) : null,
      };
    } catch {
      /* fall through to text */
    }
  }
  if (dialect === 'sqlite' && rs.columns.some((c) => c.name === 'detail')) return { kind: 'tree', roots: sqliteTree(rs), planning: null, execution: null };
  return { kind: 'text', text: rs.rows.map((r) => r.map((v) => (v === null ? '' : String(v))).join('  ')).join('\n') };
}
