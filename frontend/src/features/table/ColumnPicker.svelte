<script lang="ts">
  /** Columns in order, with a way to add and remove them. */
  import { tr } from '../../lib/i18n';
  import Icon from '../../components/Icon.svelte';

  let { list, options, label, fixed = false }: { list: string[]; options: string[]; label: string; fixed?: boolean } = $props();
</script>

<div class="chips">
  {#each list as col, k (col + k)}
    <span class="chip">{col}{#if !fixed}<button aria-label={tr(`Tirar ${col}`, `Remove ${col}`)} onclick={() => list.splice(k, 1)}><Icon name="close" size={10} /></button>{/if}</span>
  {/each}
  {#if !fixed}
    <select class="add" aria-label={label} onchange={(e) => { const c = e.currentTarget.value; if (c && !list.includes(c)) list.push(c); e.currentTarget.value = ''; }}>
      <option value="">{tr('+ coluna', '+ column')}</option>
      {#each options.filter((c) => !list.includes(c)) as c (c)}<option value={c}>{c}</option>{/each}
    </select>
  {/if}
</div>

<style>
  .chip button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 24px;
    padding: 0 4px 0 8px;
    border-radius: 12px;
    background: var(--panel-3);
    color: var(--ink);
    font: 12px var(--mono);
    border: 1px solid var(--line);
  }
  .chip button {
    border: 0;
    background: none;
    color: var(--muted);
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 8px;
    cursor: pointer;
    padding: 0;
  }
  .chip button:hover {
    background: var(--line);
    color: var(--ink);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
    min-width: 0;
  }
  select.add {
    height: 24px;
    border: 1px dashed var(--line);
    border-radius: 12px;
    background: transparent;
    color: var(--muted);
    font: 12px var(--mono);
    padding: 0 8px;
    cursor: pointer;
  }
  select.add:hover,
  select.add:focus-visible {
    border-color: var(--accent);
    color: var(--ink);
    outline: none;
  }
</style>
