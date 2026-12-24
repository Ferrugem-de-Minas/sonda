<script lang="ts">
  /** What ran in a connection, to use again. */
  import { locale, tr } from '../../lib/i18n';
  import { formatMs } from '../../lib/units';
  import { journal } from '../../state/journal.svelte';

  let { connId, onPick }: { connId: string; onPick: (sql: string) => void } = $props();

  const history = $derived(journal.all.filter((h) => h.connId === connId).slice(0, 60));
  function ago(t: number) {
    const s = Math.round((Date.now() - t) / 1000);
    if (s < 60) return tr('agora', 'now');
    if (s < 3600) return `${Math.floor(s / 60)} min`;
    if (s < 86400) return `${Math.floor(s / 3600)} h`;
    return new Date(t).toLocaleDateString(locale);
  }
</script>

<aside class="history scroll-thin">
  <header>{tr('Histórico', 'History')} <span>{history.length}</span></header>
  {#if history.length === 0}<p class="none">{tr('As consultas executadas aparecem aqui.', 'The queries you run appear here.')}</p>{/if}
  {#each history as h, i (i)}
    <button class="hitem" class:bad={!h.ok} onclick={() => onPick(h.sql + (h.sql.trim().endsWith(';') ? '\n' : ';\n'))} title={tr('Inserir no editor', 'Insert in editor')}>
      <code>{h.sql}</code>
      <span>{ago(h.at)} · {formatMs(h.ms)}</span>
    </button>
  {/each}
</aside>

<style>
  .history {
    width: 300px;
    border-left: 1px solid var(--line);
    background: var(--panel-2);
    overflow: auto;
  }
  .history header {
    position: sticky;
    top: 0;
    padding: 9px 12px;
    font-weight: 600;
    font-size: 12.5px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--line);
  }
  .history header span {
    color: var(--faint);
    font-weight: 400;
    margin-left: 4px;
  }
  .none {
    padding: 12px;
    margin: 0;
    color: var(--muted);
    font-size: 13px;
  }
  .hitem {
    all: unset;
    box-sizing: border-box;
    display: block;
    width: 100%;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-soft);
    cursor: pointer;
  }
  .hitem:hover {
    background: var(--panel-3);
  }
  .hitem code {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font: 12px/1.45 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
    word-break: break-word;
  }
  .hitem.bad code {
    color: var(--red);
  }
  .hitem span {
    font-size: 11px;
    color: var(--faint);
  }
</style>
