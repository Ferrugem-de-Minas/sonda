<script lang="ts">
  /** Which columns are shown and which stay pinned at the left. */
  import type { ColumnInfo } from '../../api/types';
  import { tr } from '../../lib/i18n';
  import Icon from '../Icon.svelte';
  import { showType } from './cells';

  let {
    columns,
    vis,
    frozen,
    onShow,
    onPin,
    onShowAll,
    onUnpin,
    onNew,
    onClose,
  }: {
    columns: ColumnInfo[];
    vis: number[];
    frozen: number;
    onShow: (col: number, on: boolean) => void;
    onPin: (col: number) => void;
    onShowAll: () => void;
    onUnpin: () => void;
    /** Creates a calculated column, where that is possible. */
    onNew?: () => void;
    onClose: () => void;
  } = $props();

  let filter = $state('');
</script>

<!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
<div class="cols-back" onclick={() => onClose()}></div>
<div class="cols" role="dialog" aria-label={tr('Colunas', 'Columns')}>
  <header>
    <b>{tr('Colunas', 'Columns')}</b>
    <span class="muted">{vis.length} {tr('de', 'of')} {columns.length} {tr('à mostra', 'shown')}</span>
    <span class="grow"></span>
    <button class="btn sm icon ghost" aria-label={tr('Fechar', 'Close')} onclick={() => onClose()}><Icon name="close" size={13} /></button>
  </header>
  {#if columns.length > 8}<input class="input sm" placeholder={tr('Achar coluna…', 'Find column…')} bind:value={filter} aria-label={tr('Achar coluna', 'Find column')} />{/if}
  <ul class="scroll-thin">
    {#each columns as c, ci (ci)}
      {#if !filter || c.name.toLowerCase().includes(filter.toLowerCase())}
        {@const on = vis.includes(ci)}
        {@const d = vis.indexOf(ci)}
        <li>
          <label>
            <input type="checkbox" checked={on} disabled={on && vis.length === 1} onchange={(e) => onShow(ci, (e.target as HTMLInputElement).checked)} />
            <span class="cn">{c.name}</span>
            <span class="ct mono">{showType(c.typeName)}</span>
          </label>
          {#if on}
            <button class="pin" class:on={d < frozen} title={d < frozen ? tr('Fixa à esquerda (clique para soltar até aqui)', 'Pinned to the left (click to unpin up to here)') : tr('Fixar até esta coluna', 'Pin up to this column')} aria-label={tr(`Fixar até ${c.name}`, `Pin up to ${c.name}`)} onclick={() => onPin(ci)}><Icon name="pin" size={12} /></button>
          {/if}
        </li>
      {/if}
    {/each}
  </ul>
  <footer>
    <button class="link" onclick={onShowAll} disabled={vis.length === columns.length && !frozen}>{tr('Mostrar todas', 'Show all')}</button>
    {#if frozen}<button class="link" onclick={() => onUnpin()}>{tr('Soltar fixas (', 'Unpin (')}{frozen})</button>{/if}
    {#if onNew}<button class="link" onclick={onNew}>{tr('Nova calculada…', 'New calculated…')}</button>{/if}
  </footer>
</div>

<style>
  .cols-back {
    position: absolute;
    inset: 0;
    z-index: 9;
  }
  .cols {
    position: absolute;
    top: 36px;
    left: 6px;
    z-index: 10;
    width: 300px;
    max-height: min(460px, calc(100% - 44px));
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    background: var(--panel-2);
    border: 1px solid var(--line);
    border-radius: 10px;
    box-shadow: var(--shadow);
    font-size: 12.5px;
  }
  .cols header,
  .cols footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .cols header .muted {
    font-size: 11.5px;
  }
  .cols ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: auto;
    min-height: 0;
  }
  .cols li {
    display: flex;
    align-items: center;
    border-radius: 6px;
  }
  .cols li:hover {
    background: var(--panel-3);
  }
  .cols label {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 6px;
    min-width: 0;
    cursor: pointer;
  }
  .cols input[type='checkbox'] {
    accent-color: var(--accent);
  }
  .cn {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ink);
  }
  .ct {
    margin-left: auto;
    font-size: 10.5px;
    color: var(--faint);
    white-space: nowrap;
  }
  .pin {
    all: unset;
    padding: 4px 6px;
    color: var(--faint);
    cursor: pointer;
    border-radius: 5px;
    opacity: 0.5;
  }
  .cols li:hover .pin,
  .pin:focus-visible,
  .pin.on {
    opacity: 1;
  }
  .pin.on {
    color: var(--accent);
  }
  .pin:hover {
    color: var(--ink);
  }
  .link {
    all: unset;
    cursor: pointer;
    color: var(--accent);
    font-size: 12px;
  }
  .link:disabled {
    color: var(--faint);
    cursor: default;
  }
  .link:not(:disabled):hover,
  .link:focus-visible {
    text-decoration: underline;
  }
  .grow {
    flex: 1;
  }
</style>
