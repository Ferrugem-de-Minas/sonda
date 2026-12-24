<script lang="ts">
  /** The columns of a table being designed. */
  import { traits } from '../../lib/traits';
  import { tr } from '../../lib/i18n';
  import type { TableDesign } from '../../api/generated/TableDesign';
  import type { Dialect } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import { addColumn, changed, moveColumn, removeColumn, removedColumns, renameColumn, toggleKey } from './designEdits';

  let { d, original, isNew, dialect, listId }: { d: TableDesign; original: TableDesign | null; isNew: boolean; dialect: Dialect; listId: string } = $props();

  const hasComments = $derived(traits(dialect).comments);
  const removed = $derived(removedColumns(d, original));

  function add() {
    addColumn(d, dialect);
    focusLast = true;
  }
  let focusLast = $state(false);
  let colList = $state<HTMLElement>();
  $effect(() => {
    if (!focusLast || !colList) return;
    focusLast = false;
    const inputs = colList.querySelectorAll<HTMLInputElement>('input.name');
    const el = inputs[inputs.length - 1];
    el?.focus();
    el?.select();
  });
</script>

<section>
  <header>
    <h3>{tr('Colunas', 'Columns')} <small>{d.columns.length}</small></h3>
    <button class="btn sm" onclick={add}><Icon name="plus" size={13} />{tr('Coluna', 'Column')}</button>
  </header>
  <div class="cols" class:nocomment={!hasComments} bind:this={colList}>
    <div class="row head">
      <span></span><span>{tr('Nome', 'Name')}</span><span>{tr('Tipo', 'Type')}</span><span class="c" title={tr('Aceita valores nulos', 'Accepts null values')}>{tr('Nulo', 'Null')}</span><span>{tr('Padrão', 'Default')}</span>{#if hasComments}<span>{tr('Comentário', 'Comment')}</span>{/if}<span class="c" title={!traits(dialect).relations ? tr('Chave de ordenação (ORDER BY)', 'Sorting key (ORDER BY)') : tr('Chave primária', 'Primary key')}>{tr('Chave', 'Key')}</span><span></span>
    </div>
    {#each d.columns as c, i (c)}
      <div class="row" class:new={!c.original}>
        <span class="order">
          {#if isNew}
            <button class="mv" aria-label={tr(`Subir ${c.name}`, `Move ${c.name} up`)} disabled={i === 0} onclick={() => moveColumn(d, i, -1)}>▲</button>
            <button class="mv" aria-label={tr(`Descer ${c.name}`, `Move ${c.name} down`)} disabled={i === d.columns.length - 1} onclick={() => moveColumn(d, i, 1)}>▼</button>
          {:else if !c.original}
            <span class="tag">{tr('nova', 'new')}</span>
          {/if}
        </span>
        <input class="input mono name" class:changed={changed(original, c, 'name')} value={c.name} oninput={(e) => renameColumn(d, c, e.currentTarget.value)} aria-label={tr('Nome da coluna', 'Column name')} spellcheck="false" />
        <input class="input mono" class:changed={changed(original, c, 'dataType')} bind:value={c.dataType} title={c.dataType} list={listId} aria-label={tr(`Tipo de ${c.name}`, `Type of ${c.name}`)} spellcheck="false" placeholder={traits(dialect).file ? tr('sem tipo', 'no type') : ''} />
        <span class="c"><input type="checkbox" class:changed={changed(original, c, 'nullable')} bind:checked={c.nullable} aria-label={tr(`${c.name} aceita nulo`, `${c.name} accepts null`)} /></span>
        <input class="input mono" class:changed={changed(original, c, 'default')} value={c.default ?? ''} title={c.default ?? ''} oninput={(e) => (c.default = e.currentTarget.value || null)} aria-label={tr(`Padrão de ${c.name}`, `Default of ${c.name}`)} placeholder="—" spellcheck="false" />
        {#if hasComments}
          <input class="input" class:changed={changed(original, c, 'comment')} value={c.comment ?? ''} title={c.comment ?? ''} oninput={(e) => (c.comment = e.currentTarget.value || null)} aria-label={tr(`Comentário de ${c.name}`, `Comment of ${c.name}`)} />
        {/if}
        <span class="c"><button class="key" class:on={d.primaryKey.includes(c.name)} onclick={() => toggleKey(d, c, dialect)} aria-pressed={d.primaryKey.includes(c.name)} aria-label={tr(`${c.name} na chave`, `${c.name} in the key`)}><Icon name="key" size={13} /></button></span>
        <button class="btn icon ghost sm del" title={tr('Excluir coluna', 'Delete column')} aria-label={tr(`Excluir ${c.name}`, `Delete ${c.name}`)} onclick={() => removeColumn(d, c)}><Icon name="trash" size={13} /></button>
      </div>
    {/each}
    {#if !d.columns.length}
      <button class="first" onclick={add}><Icon name="plus" size={14} />{tr('Adicionar a primeira coluna', 'Add the first column')}</button>
    {/if}
  </div>
  {#if removed.length}
    <div class="removed">
      <Icon name="trash" size={13} />
      <span>{tr('Serão excluídas:', 'To be deleted:')}</span>
      {#each removed as o (o.original)}
        <button class="chip gone" onclick={() => d.columns.push({ ...o })} title={tr('Desfazer', 'Undo')}>{o.name}<Icon name="undo" size={11} /></button>
      {/each}
    </div>
  {/if}
  {#if d.primaryKey.length > 1}<p class="hint">{tr('Chave composta, nesta ordem:', 'Composite key, in this order:')} {d.primaryKey.join(', ')}.</p>{/if}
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
  .cols {
    --cols: 34px minmax(120px, 1fr) minmax(130px, 1.1fr) 46px minmax(90px, 0.8fr) minmax(110px, 1fr) 48px 32px;
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
  }
  .cols.nocomment {
    --cols: 34px minmax(120px, 1fr) minmax(130px, 1.1fr) 46px minmax(90px, 0.9fr) 48px 32px;
  }
  .row {
    display: grid;
    grid-template-columns: var(--cols);
    gap: 6px;
    align-items: center;
    padding: 5px 8px 5px 4px;
    border-top: 1px solid var(--line-soft);
  }
  .row.head {
    border-top: 0;
    background: var(--panel);
    font-size: 11px;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding-top: 7px;
    padding-bottom: 7px;
  }
  .row:not(.head):hover {
    background: var(--row-hover);
  }
  .row.new {
    box-shadow: inset 2px 0 0 var(--green);
  }
  .row .input {
    height: 28px;
    padding: 0 8px;
    font-size: 12.5px;
    min-width: 0;
  }
  .input.changed {
    border-color: color-mix(in srgb, var(--accent) 60%, transparent);
    background: var(--accent-soft);
  }
  input[type='checkbox'].changed {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .c {
    display: flex;
    justify-content: center;
  }
  input[type='checkbox'] {
    accent-color: var(--accent);
    width: 15px;
    height: 15px;
  }
  .order {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 0;
  }
  .mv {
    border: 0;
    background: none;
    color: var(--faint);
    font-size: 8px;
    line-height: 1;
    padding: 2px 4px;
    cursor: pointer;
    border-radius: 3px;
  }
  .mv:hover:not(:disabled) {
    color: var(--ink);
    background: var(--panel-3);
  }
  .mv:disabled {
    opacity: 0.3;
    cursor: default;
  }
  .tag {
    font-size: 9.5px;
    font-weight: 600;
    text-transform: uppercase;
    color: var(--green);
    letter-spacing: 0.04em;
  }
  .key {
    width: 28px;
    height: 26px;
    display: grid;
    place-items: center;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: transparent;
    color: var(--faint);
    cursor: pointer;
    transition: background 0.12s, color 0.12s, border-color 0.12s;
  }
  .key:hover {
    color: var(--ink-2);
    border-color: var(--muted);
  }
  .key.on {
    color: var(--yellow);
    border-color: color-mix(in srgb, var(--yellow) 55%, transparent);
    background: color-mix(in srgb, var(--yellow) 12%, transparent);
  }
  .key:focus-visible,
  .mv:focus-visible,
  .first:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .del {
    color: var(--muted);
  }
  .del:hover {
    color: var(--red);
  }
  .first {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    width: 100%;
    padding: 18px;
    border: 0;
    border-top: 1px dashed var(--line);
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .first:hover {
    background: var(--accent-soft);
  }
  .removed {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
    font-size: 12.5px;
    color: var(--red);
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
  .chip.gone {
    text-decoration: line-through;
    color: var(--red);
    border-color: color-mix(in srgb, var(--red) 40%, transparent);
    background: color-mix(in srgb, var(--red) 8%, transparent);
    cursor: pointer;
    padding-right: 8px;
  }
  .chip.gone:hover {
    text-decoration: none;
  }
  .hint {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--muted);
  }
</style>
