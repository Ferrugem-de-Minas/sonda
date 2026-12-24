<script lang="ts">
  /** The WHERE and the ORDER BY of the rows shown, and each condition to take off. */
  import { tr } from '../../lib/i18n';
  import { loader } from '../../state/loader.svelte';
  import { type TableTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { conditions, unwrap } from './conditions';
  import Icon from '../../components/Icon.svelte';
  import { clearFilter } from './clearFilter';
  import type { RowEditor } from './rowEditor.svelte';

  let { tab, rows, draft = $bindable() }: { tab: TableTab; rows: RowEditor; draft: { where: string; order: string } } = $props();

  const d = $derived(tab.details);
  async function applyFilter() {
    if (rows.blocks()) return;
    tab.sort = [];
    tab.where = draft.where;
    tab.orderBy = draft.order;
    tab.loading = true;
    try {
      await loader.loadTableData(tab);
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.loading = false;
    }
  }

  const key = (e: KeyboardEvent) => e.key === 'Enter' && void applyFilter();

  const filters = $derived(conditions(tab.where));
  function removeFilter(i: number) {
    if (rows.blocks()) return;
    tab.where = filters.filter((_, k) => k !== i).join(' AND ');
    void loader.reloadTableData(tab);
  }
</script>

<div class="filter">
  <label class="f where">
    <span>WHERE</span>
    <input class="mono" placeholder={d?.columns[0] ? `${d.columns[0].name} > 100` : ''} bind:value={draft.where} onkeydown={key} spellcheck="false" />
  </label>
  <label class="f order">
    <span>ORDER BY</span>
    <input class="mono" placeholder={d?.columns.find((c) => c.primaryKey)?.name ?? d?.columns[0]?.name ?? ''} bind:value={draft.order} onkeydown={key} spellcheck="false" />
  </label>
  <button class="btn sm" onclick={applyFilter} disabled={tab.loading}><Icon name="filter" size={13} />{tr('Aplicar', 'Apply')}</button>
</div>
{#if filters.length}
  <div class="chips" role="group" aria-label={tr('Filtros', 'Filters')}>
    {#each filters as f, i (i + f)}
      <span class="chip" title={f}><span>{unwrap(f)}</span><button aria-label={tr(`Tirar o filtro ${unwrap(f)}`, `Remove the filter ${unwrap(f)}`)} title={tr('Tirar', 'Remove')} onclick={() => removeFilter(i)}><Icon name="close" size={11} /></button></span>
    {/each}
    {#if filters.length > 1}<button class="btn sm ghost" onclick={() => clearFilter(tab, rows)}>{tr('Limpar', 'Clear')}</button>{/if}
  </div>
{/if}

<style>
  .chips {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--line);
  }
  .chip {
    display: inline-flex;
    align-items: center;
    max-width: 340px;
    border: 1px solid var(--line);
    border-radius: 6px;
    font: 12px var(--mono);
    color: var(--ink-2);
  }
  .chip span {
    padding: 3px 0 3px 8px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chip button {
    all: unset;
    display: grid;
    padding: 5px 7px;
    color: var(--muted);
    cursor: pointer;
  }
  .chip button:hover {
    color: var(--ink);
  }
  .chip button:focus-visible {
    outline: 2px solid var(--accent);
    border-radius: 5px;
  }
  .filter {
    display: flex;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    background: var(--panel-2);
  }
  .f {
    display: flex;
    align-items: center;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--panel);
    min-width: 0;
  }
  .f:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .where {
    flex: 3;
  }
  .order {
    flex: 1.3;
  }
  .f span {
    padding: 0 8px 0 10px;
    font: 600 10.5px var(--mono);
    letter-spacing: 0.04em;
    color: var(--teal);
    white-space: nowrap;
  }
  .f input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: transparent;
    height: 28px;
    color: var(--ink);
    font-size: 12.5px;
  }
  .mono {
    font-family: var(--mono);
  }
</style>
