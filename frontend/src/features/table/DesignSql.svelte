<script lang="ts">
  /** The SQL that saving a design runs, and what went wrong in it. */
  import { tr } from '../../lib/i18n';
  import type { DesignTab } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import type { DesignResult } from '../../api/generated/DesignResult';
  import Icon from '../../components/Icon.svelte';

  let { tab, shown, ran, busy }: { tab: DesignTab; shown: DesignResult | null; ran: boolean; busy: boolean } = $props();
</script>

<aside class="sql">
  <header>
    <h3>{tr('SQL que será executado', 'SQL to be run')}</h3>
    {#if busy}<span class="spin small"></span>{/if}
  </header>
  <div class="stmts scroll-thin">
    {#if shown?.error}
      <div class="note err"><Icon name="warn" size={14} /><span>{shown.error.message}</span></div>
    {/if}
    {#if shown?.note}
      <div class="note"><Icon name="info" size={14} /><span>{shown.note}</span></div>
    {/if}
    {#if shown?.statements.length}
      {#each shown.statements as s, i (i)}
        <pre class="stmt mono" class:failed={shown.failed === i} class:done={ran && shown.failed != null && i < shown.failed}><span class="n">{i + 1}</span>{s};</pre>
      {/each}
    {:else if !shown?.error}
      <p class="none">{!tab.original ? tr('Dê um nome e adicione colunas para ver o CREATE TABLE.', 'Enter a name and add columns to see the CREATE TABLE.') : tr('Nada mudou ainda. As alterações aparecem aqui como ALTER TABLE.', 'Nothing has changed yet. Changes appear here as ALTER TABLE.')}</p>
    {/if}
  </div>
  {#if shown?.statements.length}
    <footer>
      <span>{shown.transactional ? tr('Tudo numa transação: se um comando falhar, nada muda.', 'All in one transaction: if a command fails, nothing changes.') : tr('Cada comando vale na hora.', 'Each command takes effect immediately.')}</span>
      <button class="btn ghost sm" onclick={() => workspace.newSqlTab(tab.connId, shown.statements.join(';\n\n') + ';\n', tab.schema)}><Icon name="sql" size={13} />{tr('Abrir no editor', 'Open in editor')}</button>
    </footer>
  {/if}
</aside>

<style>
  h3 {
    margin: 0;
    font: 600 12px var(--display);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
  }
  .none {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .sql {
    border-left: 1px solid var(--line);
    background: var(--panel);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .sql header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 14px 16px 10px;
  }
  .stmts {
    flex: 1;
    overflow: auto;
    padding: 0 12px 16px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .stmt {
    position: relative;
    margin: 0;
    padding: 8px 10px 8px 30px;
    border-radius: 6px;
    background: var(--bg);
    border: 1px solid var(--line-soft);
    font-size: 12px;
    line-height: 1.5;
    white-space: pre-wrap;
    word-break: break-word;
    color: var(--ink-2);
  }
  .stmt .n {
    position: absolute;
    left: 9px;
    top: 8px;
    font-size: 10.5px;
    color: var(--faint);
  }
  .stmt.failed {
    border-color: var(--red);
    background: color-mix(in srgb, var(--red) 8%, var(--bg));
  }
  .stmt.done {
    opacity: 0.6;
  }
  .note {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 9px 11px;
    border-radius: 7px;
    font-size: 12.5px;
    line-height: 1.45;
    background: color-mix(in srgb, var(--teal) 10%, transparent);
    color: var(--ink-2);
  }
  .note :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--teal);
  }
  .note.err {
    background: color-mix(in srgb, var(--red) 10%, transparent);
  }
  .note.err :global(svg) {
    color: var(--red);
  }
  .sql footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px 12px 16px;
    border-top: 1px solid var(--line);
    font-size: 11.5px;
    color: var(--muted);
  }
  .sql footer span {
    flex: 1;
  }
  .spin {
    width: 18px;
    height: 18px;
    border: 2px solid var(--line);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  .spin.small {
    width: 12px;
    height: 12px;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation-duration: 2.4s;
    }
  }
</style>
