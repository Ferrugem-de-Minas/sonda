<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  // Execution plan, drawn as a tree. PostgreSQL's JSON plan gets costs, row
  // estimates and (with ANALYZE) real times; the others show their own text.
  import type { ResultSet } from '../../api/types';
  import { formatMs } from '../../state/app.svelte';
  import Icon from '../../components/Icon.svelte';

  let { plan, onClose }: { plan: { statement: string; dialect: string; result: ResultSet }; onClose: () => void } = $props();

  interface Node {
    title: string;
    target: string;
    details: [string, string][];
    cost: number | null;
    rows: number | null;
    actualMs: number | null;
    actualRows: number | null;
    loops: number | null;
    selfMs: number | null;
    children: Node[];
  }

  type PgPlan = Record<string, unknown> & { Plans?: PgPlan[] };

  const DETAIL_KEYS = ['Index Cond', 'Recheck Cond', 'Hash Cond', 'Merge Cond', 'Join Filter', 'Filter', 'Rows Removed by Filter', 'Sort Key', 'Sort Method', 'Group Key', 'Output', 'Workers Planned', 'Shared Hit Blocks', 'Shared Read Blocks'];

  function pgNode(p: PgPlan): Node {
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

  function sqliteTree(rs: ResultSet): Node[] {
    const byId = new Map<number, Node>();
    const roots: Node[] = [];
    const idCol = rs.columns.findIndex((c) => c.name === 'id');
    const parentCol = rs.columns.findIndex((c) => c.name === 'parent');
    const detailCol = rs.columns.findIndex((c) => c.name === 'detail');
    for (const r of rs.rows) {
      const n: Node = { title: String(r[detailCol]), target: '', details: [], cost: null, rows: null, actualMs: null, actualRows: null, loops: null, selfMs: null, children: [] };
      byId.set(Number(r[idCol]), n);
      const parent = byId.get(Number(r[parentCol]));
      if (parent) parent.children.push(n);
      else roots.push(n);
    }
    return roots;
  }

  const parsed = $derived.by(() => {
    const rs = plan.result;
    if (plan.dialect === 'postgres' && rs.rows.length === 1) {
      try {
        const raw = rs.rows[0][0];
        const j = typeof raw === 'string' ? JSON.parse(raw) : raw;
        const top = Array.isArray(j) ? j[0] : j;
        return {
          kind: 'tree' as const,
          roots: [pgNode(top.Plan as PgPlan)],
          planning: typeof top['Planning Time'] === 'number' ? (top['Planning Time'] as number) : null,
          execution: typeof top['Execution Time'] === 'number' ? (top['Execution Time'] as number) : null,
        };
      } catch {
        /* fall through to text */
      }
    }
    if (plan.dialect === 'sqlite' && rs.columns.some((c) => c.name === 'detail')) return { kind: 'tree' as const, roots: sqliteTree(rs), planning: null, execution: null };
    return { kind: 'text' as const, text: rs.rows.map((r) => r.map((v) => (v === null ? '' : String(v))).join('  ')).join('\n') };
  });

  const flat = $derived.by(() => {
    const out: { n: Node; depth: number; last: boolean[] }[] = [];
    if (parsed.kind !== 'tree') return out;
    const walk = (n: Node, depth: number, last: boolean[]) => {
      out.push({ n, depth, last });
      n.children.forEach((c, i) => walk(c, depth + 1, [...last, i === n.children.length - 1]));
    };
    parsed.roots.forEach((r, i) => walk(r, 0, [i === parsed.roots.length - 1]));
    return out;
  });

  const rootCost = $derived(parsed.kind === 'tree' ? Math.max(1, ...parsed.roots.map((r) => r.cost ?? 0)) : 1);
  const slowest = $derived(Math.max(0, ...flat.map((f) => f.n.selfMs ?? 0)));

  const num = (n: number) => n.toLocaleString(locale, { maximumFractionDigits: n < 10 ? 2 : 0 });

  let open = $state<Record<number, boolean>>({});
</script>

<div class="plan">
  <header>
    <span class="t"><Icon name="plan" size={15} />{tr('Plano de execução', 'Execution plan')}</span>
    {#if parsed.kind === 'tree' && parsed.planning !== null}<span class="m">{tr('planejar', 'planning')} {formatMs(parsed.planning)}</span>{/if}
    {#if parsed.kind === 'tree' && parsed.execution !== null}<span class="m">{tr('executar', 'execution')} <b>{formatMs(parsed.execution)}</b></span>{/if}
    <span class="grow"></span>
    {#if parsed.kind === 'tree'}<span class="m legend">{parsed.execution !== null ? tr('tempo próprio · linhas reais · ', 'own time · actual rows · ') : ''}{tr('~linhas estimadas · custo', '~estimated rows · cost')}</span>{/if}
    <button class="btn sm ghost" onclick={onClose}><Icon name="close" size={12} />{tr('Fechar plano', 'Close plan')}</button>
  </header>
  {#if parsed.kind === 'text'}
    <pre class="text scroll-thin">{parsed.text}</pre>
  {:else}
    <ol class="tree scroll-thin">
      {#each flat as { n, depth }, i (i)}
        {@const hot = slowest > 0 && n.selfMs === slowest && flat.length > 1}
        <li style:--d={depth}>
          <button class="node" class:hot onclick={() => (open[i] = !open[i])} aria-expanded={!!open[i]} disabled={n.details.length === 0}>
            <span class="guide" aria-hidden="true"></span>
            <span class="what">
              <b>{n.title}</b>
              {#if n.target}<span class="target">{n.target}</span>{/if}
            </span>
            <span class="nums">
              {#if n.actualMs !== null}<span class:hotv={hot} title={tr('Tempo próprio, sem os filhos', 'Own time, without the children')}>{formatMs(n.selfMs ?? 0)}</span>{/if}
              {#if n.actualRows !== null}<span title={tr(`Linhas reais${n.loops && n.loops > 1 ? ` por volta, ${n.loops} voltas` : ''}`, `Actual rows${n.loops && n.loops > 1 ? ` per loop, ${n.loops} loops` : ''}`)}>{num(n.actualRows)} lin.{#if n.loops && n.loops > 1}<i> ×{n.loops}</i>{/if}</span>{/if}
              {#if n.rows !== null}<span class="est" title={tr('Linhas estimadas', 'Estimated rows')}>~{num(n.rows)}</span>{/if}
              {#if n.cost !== null}<span class="cost" title={tr('Custo estimado', 'Estimated cost')}><span class="bar" style:width="{Math.max(2, (n.cost / rootCost) * 100)}%"></span>{num(n.cost)}</span>{/if}
            </span>
          </button>
          {#if open[i] && n.details.length}
            <dl>
              {#each n.details as [k, v] (k)}<dt>{k}</dt><dd>{v}</dd>{/each}
            </dl>
          {/if}
        </li>
      {/each}
    </ol>
  {/if}
</div>

<style>
  .plan {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--panel);
  }
  header {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 6px 10px 6px 14px;
    border-bottom: 1px solid var(--line);
    background: var(--panel-2);
    font-size: 12.5px;
  }
  .t {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    font-weight: 600;
  }
  .m {
    color: var(--muted);
  }
  .m b {
    color: var(--ink);
  }
  .grow {
    flex: 1;
  }
  .text {
    margin: 0;
    padding: 12px 14px;
    flex: 1;
    overflow: auto;
    font: var(--grid-font)/1.6 var(--mono);
    color: var(--ink-2);
  }
  .tree {
    list-style: none;
    margin: 0;
    padding: 6px 0 16px;
    flex: 1;
    overflow: auto;
  }
  li {
    padding-left: calc(var(--d) * 22px + 10px);
  }
  .node {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 5px 12px 5px 0;
    border-radius: 6px;
    cursor: pointer;
  }
  .node:disabled {
    cursor: default;
  }
  .node:hover:not(:disabled) {
    background: var(--row-hover);
  }
  .node:focus-visible {
    outline: 2px solid var(--accent);
  }
  .guide {
    width: 10px;
    height: 10px;
    flex: none;
    border-left: 1.5px solid var(--line);
    border-bottom: 1.5px solid var(--line);
    border-bottom-left-radius: 4px;
    margin-top: -8px;
  }
  .what {
    flex: 1;
    display: flex;
    gap: 8px;
    align-items: baseline;
    overflow: hidden;
    white-space: nowrap;
  }
  .what b {
    font: 600 13px var(--font);
    color: var(--ink);
  }
  .target {
    font: 12px var(--mono);
    color: var(--teal);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .nums {
    display: flex;
    gap: 14px;
    align-items: center;
    font: 12px var(--mono);
    color: var(--ink-2);
    font-variant-numeric: tabular-nums;
  }
  .est {
    color: var(--muted);
  }
  .nums i {
    color: var(--faint);
    font-style: normal;
  }
  .cost {
    position: relative;
    width: 110px;
    text-align: right;
    color: var(--muted);
  }
  .bar {
    position: absolute;
    left: 0;
    top: 50%;
    height: 4px;
    margin-top: -2px;
    border-radius: 2px;
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 1px var(--accent);
    max-width: 52%;
  }
  .hot .what b {
    color: var(--yellow);
  }
  .hotv {
    color: var(--yellow);
    font-weight: 600;
  }
  dl {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 3px 12px;
    margin: 2px 12px 8px 20px;
    padding: 8px 12px;
    border-left: 2px solid var(--line);
    font-size: 12px;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    font-family: var(--mono);
    color: var(--ink-2);
    word-break: break-word;
  }
</style>
