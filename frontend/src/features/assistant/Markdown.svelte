<script lang="ts">
  /** An answer or a question, written: texts, lists, tables, code and reports. */
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { parse, type Inline } from './markdown';
  import ReportCard from '../reports/ReportCard.svelte';
  import { readDraft, type Draft } from '../../lib/reportPage';
  import type { Given } from '../../state/reports.svelte';
  import Icon from '../../components/Icon.svelte';
  import { copy } from './copy';

  let { text, connId, actions = true, writing = false, given }: { text: string; connId: string | null; actions?: boolean; writing?: boolean; given?: (d: Draft | null) => Given | undefined } = $props();

  const sqlTab = $derived(workspace.activeTab?.kind === 'sql' && workspace.activeTab.connId === connId);
</script>

{#snippet line(parts: Inline[])}{#each parts as p, i (i)}{#if p.t === 'code'}<code>{p.v}</code>{:else if p.t === 'b'}<b>{p.v}</b>{:else if p.t === 'i'}<i>{p.v}</i>{:else}{p.v}{/if}{/each}{/snippet}

{#each parse(text) as b, i (i)}
  {#if b.type === 'p'}<p>{@render line(b.parts)}</p>
  {:else if b.type === 'h'}<p class="h">{@render line(b.parts)}</p>
  {:else if b.type === 'quote'}<blockquote>{@render line(b.parts)}</blockquote>
  {:else if b.type === 'list'}
    {#if b.ordered}<ol>{#each b.items as it, j (j)}<li>{@render line(it)}</li>{/each}</ol>
    {:else}<ul>{#each b.items as it, j (j)}<li>{@render line(it)}</li>{/each}</ul>{/if}
  {:else if b.type === 'table'}
    <div class="mdtable scroll-thin">
      <table>
        <thead><tr>{#each b.head as c, j (j)}<th>{@render line(c)}</th>{/each}</tr></thead>
        <tbody>{#each b.rows as r, j (j)}<tr>{#each r as c, k (k)}<td>{@render line(c)}</td>{/each}</tr>{/each}</tbody>
      </table>
    </div>
  {:else if b.type === 'code' && b.lang === 'html' && b.text.includes('application/sonda')}
    {@const d = readDraft(b.text)}
    <ReportCard draft={d} given={given?.(d)} {connId} {actions} writing={writing && !b.closed} />
  {:else if b.type === 'code'}
    <div class="code">
      <pre class="scroll-thin">{b.text}</pre>
      {#if actions}<div class="codebar">
        {#if b.lang === 'sql' || b.lang === ''}
          {#if sqlTab}<button class="btn sm ghost" onclick={() => connId && assistant.useSql(connId, b.text, 'insert')} title={tr('Colar no cursor do editor aberto', 'Paste at the cursor of the open editor')}><Icon name="sql" size={13} />{tr('Inserir no editor', 'Insert in editor')}</button>{/if}
          <button class="btn sm ghost" onclick={() => connId && assistant.useSql(connId, b.text, 'new')} title={tr('Abrir num editor SQL novo', 'Open in a new SQL editor')}><Icon name="plus" size={13} />{tr('Abrir em novo editor', 'Open in new editor')}</button>
        {/if}
        <button class="btn sm ghost" onclick={() => copy(b.text)}><Icon name="copy" size={13} />{tr('Copiar', 'Copy')}</button>
      </div>{/if}
    </div>
  {/if}
{/each}

<style>
  .code {
    margin: 4px 0 8px;
    border: 1px solid var(--line);
    border-radius: 9px;
    overflow: hidden;
    background: var(--bg);
  }
  .code pre {
    margin: 0;
    padding: 9px 11px;
    font: 12px/1.5 var(--mono);
    color: var(--ink);
    overflow: auto;
    max-height: 340px;
  }
  :global(.user) .code {
    background: color-mix(in srgb, var(--bg) 70%, transparent);
  }
  :global(.user) .code pre {
    max-height: 160px;
  }
  .codebar {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px 4px;
    border-top: 1px solid var(--line-soft);
    background: var(--panel-2);
  }
  .codebar .btn {
    font-size: 11.5px;
  }
  .mdtable {
    overflow: auto;
    margin: 4px 0 8px;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  .mdtable table {
    border-collapse: collapse;
    font-size: 12px;
    width: 100%;
  }
  .mdtable th,
  .mdtable td {
    padding: 4px 8px;
    border-bottom: 1px solid var(--line-soft);
    text-align: left;
    white-space: nowrap;
  }
  .mdtable th {
    background: var(--panel-2);
    color: var(--muted);
    font-weight: 500;
  }
</style>
