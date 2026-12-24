<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { app } from '../../state/app.svelte';
  import { reports } from '../../state/reports.svelte';
  import Icon from '../../components/Icon.svelte';
  import type { Draft } from './page';

  /** A report in the conversation: what matters is the page, not its code. */
  let { draft, connId, actions, writing }: { draft: Draft | null; connId: string | null; actions: boolean; writing: boolean } = $props();
  const old = $derived(draft && reports.list.find((r) => r.name === draft.title && r.queries.some((q) => q.connId === connId)));

  function open() {
    if (!draft || !connId) return;
    const schema = app.currentSchema(connId) ?? null;
    try {
      const id = old?.id ?? crypto.randomUUID().slice(0, 8);
      // A query that was already there keeps its connection: a report may read several.
      reports.put({ id, name: draft.title, html: draft.html, queries: draft.queries.map((q) => ({ connId, schema, ...old?.queries.find((o) => o.name === q.name), ...q })) });
      app.openReport(id);
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    }
  }
</script>

<div class="card">
  <Icon name="report" size={18} />
  {#if writing || !draft}
    <span>{writing ? tr('Escrevendo o relatório…', 'Writing the report…') : tr('O relatório veio incompleto. Peça de novo.', 'The report came incomplete. Ask again.')}</span>
  {:else}
    <span><b>{draft.title}</b><small>{draft.queries.length} {draft.queries.length === 1 ? tr('consulta', 'query') : tr('consultas', 'queries')}</small></span>
    {#if actions}<button class="btn sm primary" onclick={open}>{old ? tr('Atualizar relatório', 'Update report') : tr('Abrir relatório', 'Open report')}</button>{/if}
  {/if}
</div>

<style>
  .card { display: flex; align-items: center; gap: 10px; margin: 8px 0; padding: 10px 12px; border: 1px solid var(--line); border-radius: 9px; background: var(--panel-2); font-size: 13px; }
  .card :global(svg) { flex: none; color: var(--accent); }
  .btn :global(svg) { color: inherit; }
  span { flex: 1; min-width: 0; }
  small { display: block; color: var(--muted); font-size: 12px; }
</style>
