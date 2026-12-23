<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { app, type TableTab } from '../../state/app.svelte';
  import type { TableDetails } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import { incoming } from './relations';

  let { tab, details }: { tab: TableTab; details: TableDetails } = $props();
  const out = $derived(details.constraints.filter((c) => c.kind === 'foreign' && c.refTable));
</script>

<div class="rel scroll-thin">
  <section>
    <h3>{tr(`${tab.name} aponta para`, `${tab.name} points to`)}</h3>
    {#each out as c (c.name)}
      <button onclick={() => app.openTable(tab.connId, c.refSchema ?? tab.schema, c.refTable!, 'table')}><Icon name="table" size={15} /><b>{c.refTable}</b><code>{c.columns.join(', ')} → {c.refColumns.join(', ')}</code></button>
    {:else}<p>{tr('Nenhuma chave estrangeira.', 'No foreign keys.')}</p>{/each}
  </section>
  <section>
    <h3>{tr(`Apontam para ${tab.name}`, `Point to ${tab.name}`)}</h3>
    {#await incoming(tab.connId, tab.schema, tab.name)}
      <p><span class="spin"></span> {tr('Lendo as chaves do esquema…', 'Reading the keys of the schema…')}</p>
    {:then links}
      {#each links as l (l.from + l.name)}
        <button onclick={() => app.openTable(tab.connId, tab.schema, l.from, 'table')}><Icon name="table" size={15} /><b>{l.from}</b><code>{l.fromColumns.join(', ')} → {l.toColumns.join(', ')}</code></button>
      {:else}<p>{tr(`Nenhuma tabela de ${tab.schema}.`, `No table in ${tab.schema}.`)}</p>{/each}
    {:catch e}<p class="bad">{String(e?.message ?? e)}</p>{/await}
  </section>
  <button class="btn" onclick={() => app.openDiagram(tab.connId, tab.schema)}><Icon name="schema" size={14} />{tr('Abrir o diagrama do esquema', 'Open the schema diagram')}</button>
</div>

<style>
  .rel {
    height: 100%;
    overflow: auto;
    padding: 18px;
    max-width: 760px;
  }
  section {
    margin-bottom: 24px;
  }
  h3 {
    margin: 0 0 8px;
    font: 600 13.5px var(--font);
  }
  section button {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-radius: 7px;
    cursor: pointer;
    font-size: 13px;
  }
  section button:hover {
    background: var(--panel-2);
  }
  section button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  code {
    margin-left: auto;
    font: 12px var(--mono);
    color: var(--muted);
  }
  p {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }
  .bad {
    color: var(--red);
  }
</style>
