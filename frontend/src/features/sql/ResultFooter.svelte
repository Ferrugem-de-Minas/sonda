<script lang="ts">
  /** What can be done with a result: load more, see it another way, keep it and export it. */
  import { locale, tr } from '../../lib/i18n';
  import { formatMs } from '../../lib/units';
  import { assistant } from '../../state/assistant.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import { projects } from '../../state/projects.svelte';
  import { runner } from '../../state/runner.svelte';
  import { tasks } from '../../state/tasks.svelte';
  import type { ShownResult, SqlTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { FORMATS } from '../../api';
  import type { SelectionStats } from '../../lib/format';
  import { guess } from '../../lib/chartData';
  import { dashboards, type Dashboard } from '../../state/dashboards.svelte';
  import type { ResultSet } from '../../api/types';
  import { withComputed } from '../../lib/formula';
  import { extensions } from '../../state/extensions.svelte';
  import Grid from '../../components/Grid.svelte';
  import Icon from '../../components/Icon.svelte';
  import { titleOf } from '../reports/given';
  import StatsBar from '../../components/StatsBar.svelte';
  import type { Menu } from '../../components/ContextMenu.svelte';

  let { tab, rs, stats, recordView = $bindable(), onMenu }: { tab: SqlTab; rs: ShownResult; stats: SelectionStats | null; recordView: boolean; onMenu: (menu: Menu) => void } = $props();

  const schemaName = $derived(runner.sqlSchema(tab));

  function pin(r: ShownResult) {
    if (r.pinned) {
      const i = tab.results.indexOf(r);
      r.pinned = undefined;
      // Only what the last run brought stays without a pin.
      if (r.start < 0) tab.results.splice(i, 1);
      tab.activeResult = Math.max(0, Math.min(tab.activeResult, tab.results.length - 1));
      return;
    }
    r.pinned = new Date().toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' });
  }
  /** Puts the result, as it is shown now, on a dashboard. */
  function toBoard(e: MouseEvent, r: ShownResult) {
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const add = (d: Dashboard) => {
      const chart = r.chart ?? guess(r.columns, r.rows);
      dashboards.add(d, { title: tab.scriptPath ? tab.title : (r.columns[chart?.ys[0] ?? 0]?.name ?? tab.title), connId: tab.connId, schema: schemaName ?? null, sql: r.statement, view: r.rows.length === 1 && r.columns.length <= 2 ? 'number' : r.view === 'chart' && chart ? 'chart' : 'table', chart: r.view === 'chart' && chart ? $state.snapshot(chart) : chart, wide: false });
      workspace.openDashboard(d.id);
    };
    onMenu({
      x: b.left,
      y: b.top - 16 - (dashboards.list.filter((x) => projects.showsDashboard(x)).length + 1) * 32,
      items: [
        ...dashboards.list.filter((x) => projects.showsDashboard(x)).map((d) => ({ label: d.name, icon: 'chart', action: () => add(d) })),
        { label: tr('Novo painel…', 'New dashboard…'), icon: 'plus', action: () => ui.confirm({ title: tr('Novo painel', 'New dashboard'), body: '', input: { label: tr('Nome', 'Name'), value: '' }, buttons: [{ label: tr('Criar', 'Create'), tone: 'primary', action: (name) => add(dashboards.create(name)) }] }) },
      ],
    });
  }
  function toReport(r: ShownResult) {
    const at = tab.sql.indexOf(r.statement.trim());
    const title = titleOf(r.statement, at > 0 ? tab.sql.slice(0, at) : '') ?? tab.title;
    assistant.newReport(tab.connId, [{ name: 'q', title, connId: tab.connId, schema: schemaName ?? null, sql: r.statement.trim() }]);
  }
  const VIEWS = [['grid', 'table', tr('Grade', 'Grid')], ['chart', 'chart', tr('Gráfico', 'Chart')], ['text', 'script', tr('Texto', 'Text')]] as const;

  function exportMenu(e: MouseEvent, r: ResultSet) {
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const seen = withComputed(r.columns, r.rows, (r as ShownResult).computed);
    const extra = extensions.menu('result', tab.connId, () => ({ schema: schemaName, sql: r.statement, result: { ...seen, truncated: r.truncated } }));
    onMenu({
      x: b.left,
      y: b.top - 16 - (FORMATS.length + 1 + extra.length) * 32,
      items: [
        ...FORMATS.map((f) => ({ label: f.label, hint: f.note, action: () => runner.exportResult(tab.connId, r, f.id, tr('resultado', 'result'), schemaName) })),
        ...(extra.length ? ['-' as const, ...extra] : []),
        '-',
        { label: tr('Salvar como tarefa…', 'Save as task…'), icon: 'event', hint: tr('Para exportar de novo depois', 'To export again later'), action: () => workspace.openTasks(tasks.exportTask(tab.connId, r.statement, schemaName ?? null, tab.title)) },
      ],
    });
  }
</script>

<footer class="rfoot">
  <span><b>{rs.rows.length.toLocaleString(locale)}</b> {rs.rows.length === 1 ? tr('linha', 'row') : tr('linhas', 'rows')}{rs.truncated ? tr(', há mais', ', there are more') : ''}</span>
  <span class="muted">{formatMs(rs.durationMs)}</span>
  {#if rs.truncated}<button class="btn sm ghost" disabled={tab.running} onclick={() => runner.loadMore(tab)}>{tr('Carregar mais', 'Load more')} {prefs.rowLimit.toLocaleString(locale)}</button>{/if}
  <span class="grow"></span>
  {#if stats}<StatsBar {stats} />{/if}
  <span class="rviews" role="group" aria-label={tr('Como ver', 'View as')}>
    {#each VIEWS as [v, icon, label] (v)}<button class:on={(rs.view ?? 'grid') === v} title={label} aria-label={label} aria-pressed={(rs.view ?? 'grid') === v} onclick={() => (rs.view = v)}><Icon name={icon} size={14} /></button>{/each}
  </span>
  <button class="btn sm ghost" onclick={(e) => toBoard(e, rs)} title={tr('Mostra este resultado num painel que se atualiza sozinho', 'Shows this result on a dashboard that refreshes by itself')}><Icon name="chart" size={13} />{tr('Pôr no painel', 'Add to dashboard')}</button>
  <button class="btn sm ghost" onclick={() => toReport(rs)} title={tr('Uma página para apresentar, com esta e outras consultas suas', 'A page to present, with this and other queries of yours')}><Icon name="report" size={13} />{tr('Criar relatório', 'Create report')}</button>
  <button class="btn sm ghost" class:on={!!rs.pinned} onclick={() => pin(rs)} title={tr('Guarda este resultado quando você rodar outra consulta', 'Keeps this result when you run another query')}><Icon name="pin" size={13} /><span class="lb">{rs.pinned ? tr('Soltar', 'Unpin') : tr('Fixar', 'Pin')}</span></button>
  <button class="btn sm ghost" class:on={recordView} onclick={() => (recordView = !recordView)} title={tr('Ver uma linha por vez', 'View one row at a time')}><Icon name="record" size={13} /><span class="lb">{tr('Registro', 'Record')}</span></button>
  <button class="btn sm" onclick={(e) => exportMenu(e, rs)} title={tr('Exporta o resultado completo, não só as linhas carregadas', 'Exports the complete result, not just the loaded rows')}><Icon name="download" size={14} />{tr('Exportar', 'Export')}</button>
</footer>


<style>
  .btn.on {
    color: var(--accent);
    border-color: var(--accent);
  }
  .btn.on {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .rviews {
    display: flex;
    border: 1px solid var(--line);
    border-radius: 6px;
    overflow: hidden;
  }
  .rviews button {
    all: unset;
    display: grid;
    place-items: center;
    width: 29px;
    height: 24px;
    cursor: pointer;
    color: var(--muted);
  }
  .rviews .on {
    background: var(--accent-soft);
    color: var(--ink);
  }
  .rviews button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .muted {
    color: var(--muted);
  }
  .rfoot {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 36px;
    padding: 0 10px;
    border-top: 1px solid var(--line);
    font-size: 12.5px;
    background: var(--panel-2);
  }
  .rfoot > * {
    flex: none;
    white-space: nowrap;
  }
  .rfoot > .grow {
    flex: 1;
  }
  @container (max-width: 900px) {
    .rfoot .lb {
      display: none;
    }
  }
  .rfoot b {
    font-variant-numeric: tabular-nums;
  }
  .grow {
    flex: 1;
  }
</style>
