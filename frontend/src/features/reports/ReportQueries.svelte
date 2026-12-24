<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import { reports } from '../../state/reports.svelte';
  import Icon from '../../components/Icon.svelte';
  import { readAll } from './given';

  /** The queries of a report, to read and to correct without the AI. */
  let { id }: { id: string } = $props();
  // svelte-ignore state_referenced_locally
  const report = reports.get(id)!;
  let list = $state($state.snapshot(report.queries));
  let step = $state<string | null>(null);
  let error = $state<string | null>(null);
  /** Columns the page had and won't have. */
  let gone = $state<string[]>([]);
  const changed = $derived(JSON.stringify(list) !== JSON.stringify(report.queries));

  async function save() {
    if (step || !changed) return;
    error = null;
    try {
      const next = $state.snapshot(list);
      const reads = await readAll(next, (q) => (step = q.title ?? q.name));
      const had = reports.live[id]?.data?.columns ?? {};
      const lost = reads.flatMap(({ query, rs }) => (had[query.name] ?? []).filter((c) => !rs.columns.some((x) => x.name === c)).map((c) => `${query.title ?? query.name}.${c}`));
      if (lost.length && !gone.length) return void (gone = lost);
      reports.put({ ...$state.snapshot(reports.get(id)!), queries: next, locked: true });
      ui.dialog = null;
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      step = null;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !step && !changed && (ui.dialog = null)} />
<div class="modal-backdrop" role="presentation" onclick={() => !step && !changed && (ui.dialog = null)}></div>
<div class="modal" role="dialog" aria-modal="true" aria-labelledby="rqtitle" style:--w="720px">
  <h2 id="rqtitle">{tr(`Consultas de ${report.name}`, `Queries of ${report.name}`)}</h2>
  <p class="lead">{tr('Os números do relatório saem daqui. Mantenha os nomes das colunas: a página conta com eles.', 'The numbers of the report come from here. Keep the names of the columns: the page relies on them.')}</p>
  <div class="list scroll-thin">
    {#each list as q (q.name)}
      <label><span>{q.title ?? q.name}<small>{connections.get(q.connId)?.name ?? tr('conexão excluída', 'deleted connection')}{q.schema ? ` · ${q.schema}` : ''}</small></span>
        <textarea class="input mono" rows={Math.min(12, q.sql.split('\n').reduce((n, l) => n + 1 + Math.floor(l.length / 78), 1))} spellcheck="false" bind:value={q.sql} oninput={() => (gone = [])}></textarea></label>
    {/each}
  </div>
  {#if gone.length}<p class="note" role="alert"><Icon name="warn" size={14} />{tr(`Estas colunas não existem mais: ${gone.join(', ')}. A página pode ficar sem elas até você pedir uma mudança.`, `These columns no longer exist: ${gone.join(', ')}. The page may miss them until you ask for a change.`)}</p>{/if}
  {#if error}<p class="note bad" role="alert"><Icon name="warn" size={14} />{error}</p>{/if}
  <div class="actions">
    <button class="btn ghost" disabled={!!step} onclick={() => (ui.dialog = null)}>{changed ? tr('Descartar', 'Discard') : tr('Fechar', 'Close')}</button>
    <button class="btn primary" disabled={!changed || !!step} onclick={save}>{#if step}<span class="spin sm"></span>{tr(`Lendo ${step}…`, `Reading ${step}…`)}{:else if gone.length}{tr('Salvar assim mesmo', 'Save anyway')}{:else}{tr('Salvar e atualizar', 'Save and update')}{/if}</button>
  </div>
</div>

<style>
  .list { display: flex; flex-direction: column; gap: 14px; max-height: 55vh; overflow: auto; }
  label span { display: flex; justify-content: space-between; gap: 10px; margin-bottom: 5px; font-size: 13.5px; font-weight: 600; }
  small { color: var(--muted); font-size: 12px; font-weight: 400; }
  textarea { width: 100%; resize: vertical; line-height: 1.5; font-size: 12.5px; }
  .note { display: flex; gap: 8px; margin: 12px 0 0; font-size: 13px; color: var(--ink-2); }
  .note :global(svg) { flex: none; margin-top: 2px; }
  .note.bad { color: var(--red); overflow-wrap: anywhere; }
</style>
