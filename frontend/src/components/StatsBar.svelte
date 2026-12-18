<script lang="ts">
  import type { SelectionStats } from '../lib/format';

  let { stats }: { stats: SelectionStats | null } = $props();

  const fmt = (n: number) => n.toLocaleString('pt-BR', { maximumFractionDigits: Math.abs(n) >= 1000 ? 2 : 6 });
</script>

{#if stats}
  <span class="stats" aria-live="polite">
    <span><i>Células</i> {stats.cells.toLocaleString('pt-BR')}</span>
    {#if stats.numbers > 0}
      <span><i>Soma</i> {fmt(stats.sum)}</span>
      <span><i>Média</i> {fmt(stats.avg)}</span>
      <span><i>Mín</i> {fmt(stats.min)}</span>
      <span><i>Máx</i> {fmt(stats.max)}</span>
    {/if}
  </span>
{/if}

<style>
  .stats {
    display: inline-flex;
    gap: 12px;
    font: 12px var(--mono);
    color: var(--ink-2);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
    overflow: hidden;
  }
  i {
    font: 11px var(--font);
    font-style: normal;
    color: var(--faint);
    margin-right: 3px;
  }
</style>
