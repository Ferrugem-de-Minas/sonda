<script lang="ts">
  /** The indexes of a table being designed. */
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import type { DesignTab } from '../../state/types';
  import type { TableDesign } from '../../api/generated/TableDesign';
  import type { TableDetails } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import ColumnPicker from './ColumnPicker.svelte';
  import { fixedIndex } from './designEdits';

  let { d, tab }: { d: TableDesign; tab: DesignTab } = $props();

  // The table as it is, for what the design alone doesn't say (index definitions).
  let details = $state<TableDetails | null>(null);
  $effect(() => {
    const name = tab.original;
    if (!name) return;
    void catalog.tableDetails(tab.connId, tab.schema, name, true).then((t) => (details = t)).catch(() => {});
  });
</script>

<section>
  <header>
    <h3>{tr('Índices', 'Indexes')} <small>{d.indexes.length}</small></h3>
    <button class="btn sm" onclick={() => d.indexes.push({ original: null, name: '', columns: [], unique: false })} disabled={!d.columns.length}><Icon name="plus" size={13} />{tr('Índice', 'Index')}</button>
  </header>
  {#if !d.indexes.length}<p class="none">{tr('Nenhum índice além da chave primária.', 'No indexes besides the primary key.')}</p>{/if}
  {#each d.indexes as ix, i (ix)}
    {@const sp = fixedIndex(ix, details)}
    <div class="item" class:new={!ix.original}>
      <input class="input mono iname" bind:value={ix.name} placeholder={tr('nome gerado sozinho', 'name generated automatically')} aria-label={tr('Nome do índice', 'Index name')} spellcheck="false" disabled={!!sp} />
      <ColumnPicker list={ix.columns} options={d.columns.map((c) => c.name)} label={tr('Adicionar coluna ao índice', 'Add column to the index')} fixed={!!sp} />
      <label class="check"><input type="checkbox" bind:checked={ix.unique} disabled={!!sp} />{tr('Único', 'Unique')}</label>
      <button class="btn icon ghost sm del" title={tr('Excluir índice', 'Delete index')} aria-label={tr(`Excluir índice ${ix.name}`, `Delete index ${ix.name}`)} onclick={() => d.indexes.splice(i, 1)}><Icon name="trash" size={13} /></button>
      {#if sp}<p class="special mono" title={tr('Definição própria: o editor mantém ou exclui este índice', 'Custom definition: the editor keeps or deletes this index')}>{sp}</p>{/if}
    </div>
  {/each}
</section>

<style>
  section header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 8px;
  }
  h3 {
    margin: 0;
    font: 600 12px var(--display);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
  }
  h3 small {
    margin-left: 6px;
    color: var(--faint);
    font-weight: 500;
  }
  .item.new {
    box-shadow: inset 2px 0 0 var(--green);
  }
  input[type='checkbox'] {
    accent-color: var(--accent);
    width: 15px;
    height: 15px;
  }
  .del {
    color: var(--muted);
  }
  .del:hover {
    color: var(--red);
  }
  .item {
    display: grid;
    grid-template-columns: minmax(150px, 230px) minmax(0, 1fr) auto 32px;
    gap: 10px;
    align-items: center;
    padding: 8px 8px 8px 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
    margin-bottom: 6px;
  }
  .iname {
    height: 28px;
    font-size: 12.5px;
  }
  .special {
    grid-column: 1 / -1;
    margin: 0;
    font-size: 11.5px;
    color: var(--muted);
    white-space: pre-wrap;
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--ink-2);
    cursor: pointer;
  }
  .none {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--muted);
  }
</style>
