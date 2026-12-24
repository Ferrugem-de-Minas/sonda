<script lang="ts">
  /** One row at a time, with a field per line. */
  import type { Cell, ColumnInfo } from '../../api/types';
  import { locale, tr } from '../../lib/i18n';
  import Icon from '../Icon.svelte';
  import { showType } from './cells';

  let {
    columns,
    vis,
    at,
    total,
    truncated,
    row,
    mark,
    edited,
    canEdit,
    onEdit,
    onMove,
    onClose,
  }: {
    columns: ColumnInfo[];
    /** Shown columns, in order. */
    vis: number[];
    at: number;
    total: number;
    truncated: boolean;
    row: Cell[];
    mark?: 'new' | 'del';
    edited: (col: number) => boolean;
    canEdit: (col: number) => boolean;
    onEdit: (col: number, text: string) => void;
    onMove: (by: number) => void;
    onClose: () => void;
  } = $props();

  function key(e: KeyboardEvent) {
    if ((e.target as HTMLElement).tagName === 'TEXTAREA') return;
    if (e.key === 'ArrowLeft' || e.key === 'PageUp') {
      e.preventDefault();
      onMove(-1);
    } else if (e.key === 'ArrowRight' || e.key === 'PageDown') {
      e.preventDefault();
      onMove(1);
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div class="record scroll-thin" tabindex="0" role="region" aria-label={tr('Registro', 'Record')} onkeydown={key}>
  <header class="rechead">
    <button class="btn sm icon ghost" aria-label={tr('Registro anterior', 'Previous record')} disabled={at === 0} onclick={() => onMove(-1)}><Icon name="chevron-left" size={14} /></button>
    <span>{tr('Registro', 'Record')} <b>{total ? at + 1 : 0}</b> {tr('de', 'of')} {total.toLocaleString(locale)}{truncated ? '+' : ''}</span>
    <button class="btn sm icon ghost" aria-label={tr('Próximo registro', 'Next record')} disabled={at >= total - 1} onclick={() => onMove(1)}><Icon name="chevron-right" size={14} /></button>
    {#if mark === 'new'}<span class="badge new">{tr('nova', 'new')}</span>{:else if mark === 'del'}<span class="badge del">{tr('será excluída', 'will be deleted')}</span>{/if}
    <span class="grow"></span>
    <button class="btn sm ghost" onclick={() => onClose()}><Icon name="table" size={13} />{tr('Ver como grade', 'View as grid')}</button>
  </header>
  <dl>
    {#each vis as ci (ci)}
      {@const c = columns[ci]}
      {@const v = row[ci]}
      <dt title={c.typeName}>
        <span class="rname">{c.name}</span>
        <span class="rtype">{showType(c.typeName)}</span>
      </dt>
      <dd class:edited={edited(ci)}>
        {#if canEdit(ci)}
          <textarea
            class="rval k-{c.kind}"
            class:null={v === null}
            rows={1}
            placeholder={v === null ? 'NULL' : ''}
            value={v === null ? '' : String(v)}
            spellcheck="false"
            onchange={(e) => onEdit(ci, (e.target as HTMLTextAreaElement).value)}
          ></textarea>
        {:else}
          <div class="rval ro k-{c.kind}" class:null={v === null}>{v === null ? 'NULL' : String(v)}</div>
        {/if}
      </dd>
    {/each}
  </dl>
</div>

<style>
  .k-number {
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: var(--ink);
  }
  .k-date {
    color: var(--teal);
  }
  .k-json,
  .k-array {
    color: var(--yellow);
  }
  .k-binary {
    color: var(--faint);
  }
  .record {
    flex: 1;
    overflow: auto;
    outline: none;
    background: var(--panel);
  }
  .rechead {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--line);
    font-size: 12.5px;
    color: var(--muted);
  }
  .rechead b {
    color: var(--ink);
  }
  .grow {
    flex: 1;
  }
  .badge {
    font-size: 11px;
    font-weight: 600;
    padding: 1px 7px;
    border-radius: 999px;
  }
  .badge.new {
    color: var(--green);
    background: color-mix(in srgb, var(--green) 14%, transparent);
  }
  .badge.del {
    color: var(--red);
    background: color-mix(in srgb, var(--red) 14%, transparent);
  }
  .record dl {
    display: grid;
    grid-template-columns: minmax(140px, 240px) 1fr;
    margin: 0;
  }
  .record dt,
  .record dd {
    margin: 0;
    border-bottom: 1px solid var(--line-soft);
    min-height: 34px;
  }
  .record dt {
    display: flex;
    flex-direction: column;
    justify-content: center;
    padding: 5px 12px;
    background: var(--panel-2);
    border-right: 1px solid var(--line-soft);
  }
  .rname {
    font: 600 12.5px var(--font);
    color: var(--ink);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rtype {
    font: 10.5px var(--mono);
    color: var(--faint);
  }
  .record dd.edited {
    background: var(--edit);
    box-shadow: inset 3px 0 0 var(--edit-line);
  }
  .rval {
    display: block;
    width: 100%;
    margin: 0;
    padding: 8px 12px;
    border: 0;
    background: transparent;
    color: var(--ink-2);
    font: var(--grid-font)/1.5 var(--mono);
    white-space: pre-wrap;
    word-break: break-word;
    resize: none;
    field-sizing: content;
    max-height: 240px;
    user-select: text;
  }
  textarea.rval:hover {
    background: var(--row-hover);
  }
  textarea.rval:focus {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    background: var(--panel);
  }
  .rval.null,
  textarea.rval::placeholder {
    color: var(--faint);
  }
</style>
