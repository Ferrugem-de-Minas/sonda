<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import type { TableTab } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import type { TableDetails } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import { foreignKeys, incoming } from './relations';

  let { tab, details }: { tab: TableTab; details: TableDetails } = $props();
  const out = $derived(foreignKeys(tab.connId, tab.schema, tab.name, details));
  let adding = $state(false);
  let column = $state('');
  let to = $state('');
  let toColumn = $state('');
  let theirs = $state<string[]>([]);
  const tables = $derived.by(() => {
    const l = catalog.objects[`${tab.connId}|${tab.schema}`];
    return (Array.isArray(l) ? l : []).filter((o) => ['table', 'partitioned', 'view', 'matview', 'foreign'].includes(o.kind)).map((o) => o.name);
  });
  function start() {
    adding = true;
    column ||= details.columns[0]?.name ?? '';
    void catalog.loadObjects(tab.connId, tab.schema);
  }
  async function pick() {
    const d = await catalog.tableDetails(tab.connId, tab.schema, to).catch(() => null);
    theirs = d?.columns.map((c) => c.name) ?? [];
    toColumn = d?.columns.find((c) => c.primaryKey)?.name ?? theirs[0] ?? '';
  }
  function add() {
    catalog.addVirtualKey({ connId: tab.connId, schema: tab.schema, from: tab.name, fromColumns: [column], to, toColumns: [toColumn] });
    adding = false;
    to = toColumn = '';
  }
</script>

<div class="rel">
  <section>
    <h3>{tr(`${tab.name} aponta para`, `${tab.name} points to`)}</h3>
    {#each out as c (c.name)}
      <div class="item"><button onclick={() => workspace.openTable(tab.connId, c.refSchema ?? tab.schema, c.refTable, 'table')}><Icon name="table" size={15} /><b>{c.refTable}</b><code>{c.columns.join(', ')} → {c.refColumns.join(', ')}</code></button>{#if c.mine}<button class="x" title={tr('Relação anotada por você. Tirar', 'Relation noted by you. Remove')} aria-label={tr('Tirar a relação', 'Remove the relation')} onclick={() => catalog.removeVirtualKey(c.mine!)}><Icon name="close" size={12} /></button>{/if}</div>
    {:else}<p>{tr('Nenhuma chave estrangeira.', 'No foreign keys.')}</p>{/each}
    {#if adding}
      <form onsubmit={(e) => (e.preventDefault(), add())}>
        <select class="input sm" bind:value={column} aria-label={tr('Coluna', 'Column')}>{#each details.columns as c (c.name)}<option>{c.name}</option>{/each}</select> →
        <select class="input sm" bind:value={to} onchange={pick} aria-label={tr('Tabela', 'Table')}><option value="" disabled>{tr('tabela', 'table')}</option>{#each tables as t (t)}<option>{t}</option>{/each}</select>
        <select class="input sm" bind:value={toColumn} disabled={!theirs.length} aria-label={tr('Coluna de lá', 'Its column')}>{#each theirs as c (c)}<option>{c}</option>{/each}</select>
        <button type="submit" class="btn sm primary" disabled={!column || !toColumn}>{tr('Anotar', 'Note it')}</button>
        <button type="button" class="btn sm ghost" onclick={() => (adding = false)}>{tr('Cancelar', 'Cancel')}</button>
      </form>
    {:else}<button class="btn sm ghost" onclick={start} title={tr('Para bancos sem chaves declaradas. Fica só no Sonda; o banco não muda.', 'For databases without declared keys. It stays in Sonda only; the database does not change.')}><Icon name="plus" size={12} />{tr('Anotar uma relação que o banco não tem', 'Note a relation the database lacks')}</button>{/if}
  </section>
  <section>
    <h3>{tr(`Apontam para ${tab.name}`, `Point to ${tab.name}`)}</h3>
    {#await (catalog.virtualKeys.length, incoming(tab.connId, tab.schema, tab.name))}
      <p><span class="spin"></span> {tr('Lendo as chaves do esquema…', 'Reading the keys of the schema…')}</p>
    {:then links}
      {#each links as l (l.from + l.name + l.fromColumns.join())}
        <button onclick={() => workspace.openTable(tab.connId, tab.schema, l.from, 'table')}><Icon name="table" size={15} /><b>{l.from}</b><code>{l.fromColumns.join(', ')} → {l.toColumns.join(', ')}</code></button>
      {:else}<p>{tr(`Nenhuma tabela de ${tab.schema}.`, `No table in ${tab.schema}.`)}</p>{/each}
    {:catch e}<p class="bad">{String(e?.message ?? e)}</p>{/await}
  </section>
  <button class="btn" onclick={() => workspace.openDiagram(tab.connId, tab.schema)}><Icon name="schema" size={14} />{tr('Abrir o diagrama do esquema', 'Open the schema diagram')}</button>
</div>

<style>
  .rel {
    padding: 4px 18px;
    max-width: 760px;
  }
  section {
    margin-bottom: 24px;
  }
  h3 {
    margin: 0 0 8px;
    font: 600 13.5px var(--font);
  }
  .item {
    display: flex;
  }
  form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 7px;
    margin-top: 6px;
  }
  .item .x {
    width: auto;
    color: var(--muted);
  }
  section button:not(.btn) {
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
  section button:not(.btn):hover {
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
