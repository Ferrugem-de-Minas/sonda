import { expect, it } from 'vitest';
import type { ResultSet } from '../api/types';
import { readPlan } from './plan';

const rs = (names: string[], rows: unknown[][]) => ({ columns: names.map((name) => ({ name })), rows }) as unknown as ResultSet;

it("reads PostgreSQL's plan, with the time of each step apart from its children", () => {
  const plan = [{ Plan: { 'Node Type': 'Hash Join', 'Join Type': 'Inner', 'Total Cost': 9, 'Actual Total Time': 5, 'Actual Loops': 1, Plans: [{ 'Node Type': 'Seq Scan', 'Relation Name': 'orders', 'Actual Total Time': 1, 'Actual Loops': 3 }] }, 'Execution Time': 6 }];
  const p = readPlan('postgres', rs(['QUERY PLAN'], [[JSON.stringify(plan)]]));
  if (p.kind !== 'tree') throw new Error('expected a tree');
  expect([p.roots[0].title, p.roots[0].selfMs, p.roots[0].children[0].actualMs, p.execution]).toEqual(['Inner Hash Join', 2, 3, 6]);
});
it("reads SQLite's plan by its parents and shows any other as text", () => {
  const p = readPlan('sqlite', rs(['id', 'parent', 'detail'], [[2, 0, 'SCAN a'], [5, 2, 'SEARCH b']]));
  expect(p.kind === 'tree' && p.roots[0].children[0].title).toBe('SEARCH b');
  expect(readPlan('mysql', rs(['x'], [['line 1'], [null]]))).toEqual({ kind: 'text', text: 'line 1\n' });
  expect(readPlan('postgres', rs(['x'], [['not json']])).kind).toBe('text');
});
