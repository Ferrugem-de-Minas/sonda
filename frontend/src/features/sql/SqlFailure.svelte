<script lang="ts">
  /** Why a statement failed and what to do about it. */
  import { tr } from '../../lib/i18n';
  import { formatMs } from '../../lib/units';
  import { assistant } from '../../state/assistant.svelte';
  import type { ShownResult } from '../../state/types';
  import type { ResultSet } from '../../api/types';
  import Icon from '../../components/Icon.svelte';

  let { connId, rs, advice }: { connId: string; rs: ShownResult; advice: (sql: string) => Promise<string> } = $props();

  const error = $derived(rs.error!);
  function errorText(r: ResultSet) {
    const e = r.error!;
    return [e.message, e.detail && `${tr('Detalhe', 'Detail')}: ${e.detail}`, e.hint && `${tr('Dica', 'Hint')}: ${e.hint}`].filter(Boolean).join('\n');
  }
</script>

<div class="error">
  <div class="etitle"><Icon name="warn" size={16} />{error.message}</div>
  {#if error.detail}<p><b>{tr('Detalhe', 'Detail')}</b> {error.detail}</p>{/if}
  {#await advice(rs.statement) then advice}{#if advice}<p><b>{tr('Dica', 'Hint')}</b> {advice}</p>{/if}{/await}
  {#if error.hint}<p><b>{tr('Dica', 'Hint')}</b> {error.hint}</p>{/if}
  <p class="emeta">{#if error.code}{tr('Código', 'Code')} {error.code} · {/if}{formatMs(rs.durationMs)}</p>
  <button class="btn sm explain" onclick={() => assistant.explainError(connId, rs.statement, errorText(rs))}><Icon name="sparkle" size={13} />{tr('Explicar com a IA', 'Explain with AI')}</button>
  <pre>{rs.statement}</pre>
</div>

<style>
  .error {
    padding: 16px 18px;
    overflow: auto;
    height: 100%;
  }
  .explain {
    margin-top: 10px;
    color: var(--accent);
  }
  .etitle {
    display: flex;
    gap: 9px;
    align-items: flex-start;
    color: var(--red);
    font-weight: 600;
    font-size: 14.5px;
  }
  .etitle :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .error p {
    margin: 8px 0 0 25px;
    color: var(--ink-2);
  }
  .error p b {
    color: var(--muted);
    font-weight: 600;
    margin-right: 6px;
  }
  .error .emeta {
    color: var(--faint);
    font-size: 12px;
  }
  .error pre {
    margin: 12px 0 0 25px;
    padding: 10px 12px;
    border-radius: 6px;
    background: var(--panel-2);
    font: 12px/1.5 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
    max-height: 160px;
    overflow: auto;
  }
</style>
