<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import type { DashboardTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { dashboards } from '../../state/dashboards.svelte';
  import Icon from '../../components/Icon.svelte';
  import WidgetCard from './WidgetCard.svelte';

  let { tab, visible }: { tab: DashboardTab; visible: boolean } = $props();
  const board = $derived(dashboards.get(tab.board));
  let tick = $state(0);
  $effect(() => {
    if (!visible || !board?.every) return;
    const t = setInterval(() => document.hidden || tick++, board.every * 1000);
    return () => clearInterval(t);
  });
  const EVERY: [number, string][] = [
    [0, tr('Só quando eu pedir', 'Only when I ask')],
    [10, '10 s'],
    [30, '30 s'],
    [60, '1 min'],
    [300, '5 min'],
    [1800, '30 min'],
  ];
  function rename() {
    if (!board) return;
    ui.confirm({ title: tr('Renomear painel', 'Rename dashboard'), body: '', input: { label: tr('Nome', 'Name'), value: board.name }, buttons: [{ label: tr('Renomear', 'Rename'), tone: 'primary', action: (n) => ((board.name = n), (tab.title = n), dashboards.save()) }] });
  }
  function remove() {
    if (!board) return;
    ui.confirm({ title: tr(`Excluir o painel ${board.name}?`, `Delete the dashboard ${board.name}?`), body: tr('As consultas dele também saem. Os bancos não mudam.', 'Its queries go too. The databases do not change.'), buttons: [{ label: tr('Excluir', 'Delete'), tone: 'danger', action: () => (dashboards.remove(board.id), workspace.closeTab(tab.id)) }] });
  }
</script>

{#if board}
  <div class="dash scroll-thin">
    <header>
      <h2>{board.name}</h2>
      <label>{tr('Atualizar', 'Refresh')} <select class="input sm" bind:value={board.every} onchange={() => dashboards.save()}>{#each EVERY as [n, label] (n)}<option value={n}>{label}</option>{/each}</select></label>
      <button class="btn sm" onclick={() => tick++}><Icon name="refresh" size={13} />{tr('Atualizar agora', 'Refresh now')}</button>
      {#if board.widgets.length}<button class="btn sm ghost" title={tr('Uma página para apresentar, com as consultas deste painel', 'A page to present, with the queries of this dashboard')} onclick={() => assistant.newReport(board.widgets[0].connId, board.widgets.map((w) => ({ name: w.id, title: w.title, connId: w.connId, schema: w.schema, sql: w.sql })))}><Icon name="report" size={13} />{tr('Criar relatório', 'Create report')}</button>{/if}
      <button class="btn sm ghost" onclick={rename}>{tr('Renomear', 'Rename')}</button>
      <button class="btn sm ghost" onclick={remove}>{tr('Excluir', 'Delete')}</button>
    </header>
    {#if board.widgets.length}
      <div class="cards">{#each board.widgets as w (w.id)}<WidgetCard {board} widget={w} {visible} {tick} />{/each}</div>
    {:else}
      <p>{tr('Rode uma consulta no editor e clique em “Pôr no painel”, embaixo do resultado.', 'Run a query in the editor and click “Add to dashboard”, below the result.')}</p>
      <button class="btn primary" onclick={() => workspace.newSqlTab()}><Icon name="sql" size={14} />{tr('Novo editor SQL', 'New SQL editor')}</button>
    {/if}
  </div>
{/if}

<style>
  .dash {
    height: 100%;
    overflow: auto;
    padding: 16px 20px;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    margin-bottom: 16px;
    font-size: 13px;
    color: var(--muted);
  }
  h2 {
    flex: 1;
    margin: 0;
    font: 600 20px var(--display);
    color: var(--ink);
  }
  label {
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(420px, 1fr));
    gap: 14px;
  }
  p {
    font-size: 13.5px;
    color: var(--muted);
  }
</style>
