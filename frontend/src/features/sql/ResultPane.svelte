<script lang="ts">
  /** What came back from the statements that ran. */
  import { locale, tr } from '../../lib/i18n';
  import { formatMs } from '../../lib/units';
  import { connections } from '../../state/connections.svelte';
  import { runner } from '../../state/runner.svelte';
  import type { ShownResult, SqlTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import type { SelectionStats } from '../../lib/format';
  import ChartView from './ChartView.svelte';
  import TextView from './TextView.svelte';
  import { withComputed } from '../../lib/formula';
  import Grid from '../../components/Grid.svelte';
  import Keys from '../../components/Keys.svelte';
  import Icon from '../../components/Icon.svelte';
  import PlanView from './PlanView.svelte';
  import Clock from './Clock.svelte';
  import ContextMenu, { type Menu } from '../../components/ContextMenu.svelte';
  import ResultFooter from './ResultFooter.svelte';
  import SqlFailure from './SqlFailure.svelte';

  let { tab, advice }: { tab: SqlTab; advice: (sql: string) => Promise<string> } = $props();

  let grid: Grid | undefined = $state();
  $effect(() => ui.pickFrom(tab.id, () => grid?.picked() ?? null));
  let stats = $state<SelectionStats | null>(null);
  let recordView = $state(false);
  let menu = $state<Menu | null>(null);
  const conn = $derived(connections.get(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const rs = $derived<ShownResult | undefined>(tab.results[tab.activeResult]);

  /** What the grid, the chart and the text show. */
  const seen = $derived(rs?.isQuery ? withComputed(rs.columns, rs.rows, rs.computed) : null);
  const fresh = $derived(tab.results.filter((r) => !r.pinned));
  const said = $derived(fresh.reduce((n, r) => n + r.messages.length, 0));

  function resultLabel(r: ShownResult, i: number) {
    if (r.pinned) return `${r.pinned} · ${r.rows.length}${r.truncated ? '+' : ''}`;
    i = fresh.indexOf(r);
    const kw = r.statement.replace(/^(\s|--[^\n]*\n|\/\*[\s\S]*?\*\/)*/, '').split(/\s+/)[0]?.toUpperCase() ?? '';
    if (r.error) return tr(`${i + 1} · erro`, `${i + 1} · error`);
    if (r.isQuery) return `${i + 1} · ${kw} ${r.rows.length}${r.truncated ? '+' : ''}`;
    return `${i + 1} · ${kw}`;
  }
</script>

<div class="results">
  {#if tab.results.length > 1 || said || tab.activeResult < 0}
    <div class="rtabs scroll-thin">
      {#each tab.results as r, i (i)}
        <button class="rtab" class:active={i === tab.activeResult} class:err={!!r.error} title={r.statement.slice(0, 400)} onclick={() => (tab.activeResult = i)}>{#if r.pinned}<Icon name="pin" size={11} />{/if}{resultLabel(r, i)}</button>
      {/each}
      {#if fresh.length}<button class="rtab" class:active={tab.activeResult < 0} onclick={() => (tab.activeResult = -1)}>{tr('Saída', 'Output')}{#if said}<em>{said}</em>{/if}</button>{/if}
    </div>
  {/if}

  <div class="rbody">
    {#if tab.plan}
      <PlanView plan={tab.plan} onClose={() => (tab.plan = null)} />
    {:else if tab.activeResult < 0 && fresh.length}
      <div class="output scroll-thin">
        {#each fresh as r, i (i)}
          <div class="oline" class:bad={!!r.error}>
            <button onclick={() => (tab.activeResult = tab.results.indexOf(r))}><code>{r.statement.replace(/\s+/g, ' ').slice(0, 160)}</code></button>
            <span>{r.error ? r.error.message : r.isQuery ? `${r.rows.length.toLocaleString(locale)}${r.truncated ? '+' : ''} ${tr('linhas', 'rows')}` : r.rowsAffected === null ? 'ok' : `${r.rowsAffected.toLocaleString(locale)} ${tr('afetadas', 'affected')}`} · {formatMs(r.durationMs)}</span>
            {#each r.messages as m, k (k)}<pre>{m}</pre>{/each}
          </div>
        {/each}
      </div>
    {:else if tab.running && !rs}
      <div class="state"><span class="pulse"></span>{tr('Executando…', 'Running…')} <Clock since={tab.startedAt} /></div>
    {:else if !rs}
      <div class="state idle">
        <div class="keys">
          <span><Keys id="run" /> {tr('executa o comando sob o cursor', 'runs the command under the cursor')}</span>
          <span><Keys id="run_script" /> {tr('executa o script', 'runs the script')}</span>
          <span><kbd>Ctrl</kbd> <kbd>{tr('Espaço', 'Space')}</kbd> {tr('sugere tabelas e colunas', 'suggests tables and columns')}</span>
        </div>
      </div>
    {:else if rs.error}
      <SqlFailure connId={tab.connId} {rs} {advice} />
    {:else if rs.isQuery && rs.view === 'chart'}
      {#key rs.statement}<ChartView columns={seen!.columns} rows={seen!.rows} truncated={rs.truncated} bind:spec={() => rs.chart ?? null, (v) => (rs.chart = v)} />{/key}
    {:else if rs.isQuery && rs.view === 'text'}
      <TextView columns={seen!.columns} rows={seen!.rows} />
    {:else if rs.isQuery}
      <Grid bind:this={grid} onInspect={() => ui.showPanel('details')} columns={rs.columns} rows={rs.rows} computed={rs.computed} onComputed={(list) => (rs.computed = list)} truncated={rs.truncated} loading={tab.running} onLoadMore={() => runner.loadMore(tab)} emptyText={tr('A consulta não retornou linhas', 'The query returned no rows')} {dialect} bind:stats bind:recordView />
    {:else}
      <div class="state done">
        <Icon name="info" size={16} />
        {rs.rowsAffected === null ? tr('Comando executado', 'Command executed') : `${rs.rowsAffected.toLocaleString(locale)} ${rs.rowsAffected === 1 ? tr('linha afetada', 'row affected') : tr('linhas afetadas', 'rows affected')}`}
        <span class="muted">· {formatMs(rs.durationMs)}</span>
        {#if rs.messages.length}<pre class="msgs scroll-thin">{rs.messages.join('\n')}</pre>{/if}
      </div>
    {/if}
    {#if tab.running && rs}<div class="busy"></div>{/if}
  </div>

  {#if rs && rs.isQuery && !rs.error && !tab.plan}<ResultFooter {tab} {rs} {stats} bind:recordView onMenu={(m) => (menu = m)} />{/if}
</div>
{#if menu}<ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />{/if}

<style>
  .rtab em {
    margin-left: 6px;
    font-style: normal;
    color: var(--teal);
  }
  .output {
    height: 100%;
    overflow: auto;
    padding: 8px 14px;
    font-size: 12.5px;
  }
  .oline {
    padding: 5px 0;
    border-bottom: 1px solid var(--line-soft);
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 2px 16px;
  }
  .oline button {
    all: unset;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .oline button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .oline > span {
    color: var(--muted);
  }
  .oline.bad > span {
    color: var(--red);
  }
  .oline pre,
  .msgs {
    grid-column: 1 / -1;
    margin: 2px 0;
    font: 12.5px/1.5 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
  }
  .msgs {
    flex-basis: 100%;
    max-height: 60%;
    overflow: auto;
    text-align: left;
  }
  .results {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
  }
  .rtabs {
    display: flex;
    gap: 2px;
    padding: 6px 8px 0;
    border-bottom: 1px solid var(--line);
    overflow-x: auto;
    background: var(--panel-2);
  }
  .rtab {
    all: unset;
    padding: 5px 11px 6px;
    font: 12px var(--mono);
    color: var(--muted);
    border-radius: 6px 6px 0 0;
    cursor: pointer;
    white-space: nowrap;
  }
  .rtab:hover {
    color: var(--ink);
  }
  .rtab.active {
    background: var(--panel);
    color: var(--ink);
    box-shadow: inset 0 2px 0 var(--teal);
  }
  .rtab.err {
    color: var(--red);
  }
  .rtab.active.err {
    box-shadow: inset 0 2px 0 var(--red);
  }
  .rbody {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .state {
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--muted);
  }
  .state.done {
    flex-wrap: wrap;
    align-content: center;
    color: var(--ink);
  }
  .keys {
    display: grid;
    gap: 9px;
    font-size: 13px;
  }
  .muted {
    color: var(--muted);
  }
  .pulse {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--teal);
    animation: pulse 1s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
      transform: scale(0.7);
    }
  }
  .busy {
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--teal), transparent);
    background-size: 40% 100%;
    background-repeat: no-repeat;
    animation: slide 1s linear infinite;
  }
  @keyframes slide {
    from {
      background-position: -40% 0;
    }
    to {
      background-position: 140% 0;
    }
  }
  .results {
    container-type: inline-size;
  }
</style>
