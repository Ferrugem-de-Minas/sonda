<script lang="ts">
  import { locale, tr } from '../lib/i18n';
  import type { SelectionStats } from '../lib/format';

  let { stats }: { stats: SelectionStats | null } = $props();

  const fmt = (n: number) => n.toLocaleString(locale, { maximumFractionDigits: Math.abs(n) >= 1000 ? 2 : 6 });
</script>

{#if stats}
  <span class="stats" aria-live="polite">
    <span><i>{tr('Células', 'Cells')}</i> {stats.cells.toLocaleString(locale)}</span>
    {#if stats.numbers > 0}
      <span><i>{tr('Soma', 'Sum')}</i> {fmt(stats.sum)}</span>
      <span><i>{tr('Média', 'Average')}</i> {fmt(stats.avg)}</span>
      <span><i>{tr('Mín', 'Min')}</i> {fmt(stats.min)}</span>
      <span><i>{tr('Máx', 'Max')}</i> {fmt(stats.max)}</span>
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
