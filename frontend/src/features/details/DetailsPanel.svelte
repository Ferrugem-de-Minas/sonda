<script lang="ts">
  /** Follows the selection of the open tab: the whole row of a grid, or the table and its columns. */
  import { locale, tr } from '../../lib/i18n';
  import { formatBytes, formatCount } from '../../lib/units';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { cellBytes } from '../../lib/binary';
  import { isSpatialType, parseGeometry } from '../../lib/geo';
  import { foreignKeys } from '../table/relations';
  import Icon from '../../components/Icon.svelte';
  import ValueViewer from '../../components/ValueViewer.svelte';

  const tab = $derived(workspace.activeTab);
  const pick = $derived(tab ? (ui.picks.get(tab.id)?.() ?? null) : null);
  const table = $derived(tab?.kind === 'table' ? tab : null);
  const d = $derived(table?.details ?? null);
  const meta = $derived(new Map(d?.columns.map((c) => [c.name, c]) ?? []));
  const keys = $derived(table && d ? foreignKeys(table.connId, table.schema, table.name, d) : []);

  const showType = (t: string) => (t === t.toUpperCase() ? t.toLowerCase() : t);

  /** The value has more to show than its text in the list. */
  const rich = $derived.by(() => {
    if (!pick) return false;
    const v = pick.values[pick.col];
    const c = pick.columns[pick.col];
    if (v === null || pick.isDefault(pick.col)) return false;
    if (c.kind === 'binary' || c.kind === 'json' || isSpatialType(c.typeName) || parseGeometry(v, c.typeName)) return true;
    const s = String(v);
    return s.length > 140 || s.includes('\n') || /^\s*[[{]/.test(s) || (s.startsWith('data:') && !!cellBytes(v));
  });
  const short = (v: unknown) => {
    const s = String(v);
    return s.length > 2000 ? s.slice(0, 2000) + '…' : s;
  };

  let list: HTMLElement | undefined = $state();
  $effect(() => {
    const col = pick?.col;
    if (col === undefined) return;
    list?.querySelector(`[data-col="${col}"]`)?.scrollIntoView({ block: 'nearest' });
  });

  const reference = (name: string) => {
    const k = keys.find((x) => x.columns.includes(name));
    return k ? { table: k.refTable, schema: k.refSchema, text: `${k.refTable}.${k.refColumns[k.columns.indexOf(name)] ?? ''}` } : null;
  };
  const indexesOf = (name: string) => d?.indexes.filter((i) => i.columns.includes(name)) ?? [];
</script>

<div class="details scroll-thin" class:split={rich}>
  {#if pick}
    <header class="row">
      <button class="btn sm icon ghost" aria-label={tr('Linha anterior', 'Previous row')} disabled={pick.row === 0} onclick={() => pick.move(-1)}><Icon name="chevron-left" size={14} /></button>
      {#if pick.name}<b class="which" title={pick.name}>{pick.name}</b>{/if}
      <span class="nth">{#if !pick.name}{tr('Linha', 'Row')} {/if}<b>{(pick.row + 1).toLocaleString(locale)}</b> {tr('de', 'of')} {pick.total.toLocaleString(locale)}{pick.more ? '+' : ''}</span>
      <button class="btn sm icon ghost" aria-label={tr('Próxima linha', 'Next row')} disabled={pick.row >= pick.total - 1} onclick={() => pick.move(1)}><Icon name="chevron-right" size={14} /></button>
      {#if pick.mark}<em class:del={pick.mark === 'del'}>{pick.mark === 'new' ? tr('nova', 'new') : tr('será excluída', 'will be deleted')}</em>{/if}
    </header>
    <div class="fields scroll-thin" bind:this={list}>
      {#each pick.columns as c, i (i)}
        {@const v = pick.values[i]}
        {@const m = meta.get(c.name)}
        <!-- svelte-ignore a11y_no_static_element_interactions -->
        <div class="field" class:on={i === pick.col} class:edited={pick.edited(i)} data-col={i} onfocusin={() => i !== pick.col && pick.choose(i)}>
          <div class="name">
            {#if m?.primaryKey}<span class="pk" title={tr('Chave primária', 'Primary key')}><Icon name="key" size={11} /></span>{/if}
            <button class="label" title={m?.comment ?? tr('Selecionar na grade', 'Select in the grid')} onclick={() => pick.choose(i)}>{c.name}</button>
            <small>{showType(c.typeName)}</small>
            <span class="grow"></span>
            {#if pick.references[i] && v !== null && pick.follow}<button class="act" title={tr(`Abrir ${pick.references[i]}`, `Open ${pick.references[i]}`)} onclick={() => pick.follow?.(i)}><Icon name="link" size={11} />{pick.references[i].split('.')[0]}</button>{/if}
            {#if i === pick.col}
              {#if pick.canEdit(i) && v !== null && m?.nullable !== false}<button class="act" title={tr('Gravar NULL nesta coluna', 'Set this column to NULL')} onclick={() => pick.setNull(i)}>NULL</button>{/if}
              {#if v !== null}<button class="act" aria-label={tr('Copiar valor', 'Copy value')} title={tr('Copiar valor', 'Copy value')} onclick={() => pick.copy(String(v))}><Icon name="copy" size={11} /></button>{/if}
            {/if}
          </div>
          {#if pick.edited(i) && pick.before}
            {@const old = pick.before(i)}
            <div class="was"><s>{old === null ? 'NULL' : old === '' ? tr('(vazio)', '(empty)') : short(old).slice(0, 200)}</s><button class="act" aria-label={tr(`Voltar ${c.name} ao valor de antes`, `Restore the value of ${c.name}`)} title={tr('Voltar ao valor de antes', 'Restore the old value')} onclick={() => pick.restore?.(i)}><Icon name="undo" size={11} /></button></div>
          {/if}
          {#if pick.isDefault(i) && !pick.canEdit(i)}
            <div class="value none">{tr('padrão', 'default')}</div>
          {:else if pick.canEdit(i) && String(v ?? '').length <= 2000}
            <textarea class="value scroll-thin" rows={1} value={v === null ? '' : String(v)} placeholder={pick.isDefault(i) ? tr('padrão', 'default') : v === null ? 'NULL' : ''} aria-label={c.name} spellcheck="false" onchange={(e) => pick.edit(i, e.currentTarget.value)}></textarea>
          {:else}
            <div class="value ro scroll-thin" class:none={v === null}>{v === null ? 'NULL' : v === '' ? tr('(vazio)', '(empty)') : short(v)}</div>
          {/if}
        </div>
      {/each}
    </div>
    {#if pick.sql}
      <div class="willrun">
        <span>{tr('SQL que vai rodar', 'SQL that will run')}</span>
        <button class="act" aria-label={tr('Copiar o SQL', 'Copy the SQL')} onclick={() => pick.copy(pick.sql ?? '')}><Icon name="copy" size={11} /></button>
        <pre class="scroll-thin">{pick.sql}</pre>
      </div>
    {/if}
    {#if rich}
      <div class="whole">
        <ValueViewer value={pick.values[pick.col]} col={pick.columns[pick.col]} row={pick.row} column={pick.column} selected={pick.selected} onCopy={pick.copy} />
      </div>
    {/if}
  {:else if table && d}
    <div class="table">
      <h3>{table.name}</h3>
      {#if d.comment}<p class="comment">{d.comment}</p>{/if}
      <dl class="facts">
        {#if d.rowEstimate != null}<div><dt>{tr('Linhas', 'Rows')}</dt><dd>~{formatCount(d.rowEstimate)}</dd></div>{/if}
        {#if d.sizeBytes != null}<div><dt>{tr('Tamanho', 'Size')}</dt><dd>{formatBytes(d.sizeBytes)}</dd></div>{/if}
        <div><dt>{tr('Colunas', 'Columns')}</dt><dd>{d.columns.length}</dd></div>
      </dl>
      {#if table.view === 'data'}<p class="tip">{tr('Clique em um valor para ver a linha inteira aqui.', 'Click a value to see its whole row here.')}</p>{/if}
      <ul>
        {#each d.columns as c (c.name)}
          {@const ref = reference(c.name)}
          {@const open = table.column === c.name}
          <li class:open>
            <button class="col" aria-expanded={open} onclick={() => (table.column = open ? null : c.name)}>
              <span class="ic" class:pk={c.primaryKey} class:fk={!c.primaryKey && !!ref}>{#if c.primaryKey}<Icon name="key" size={11} />{:else if ref}<Icon name="link" size={11} />{/if}</span>
              <b>{c.name}</b><small>{c.dataType}</small>
            </button>
            {#if open}
              <dl class="more">
                {#if c.comment}<div class="wide">{c.comment}</div>{/if}
                <dt>{tr('Aceita nulo', 'Accepts null')}</dt><dd>{c.nullable ? tr('sim', 'yes') : tr('não', 'no')}</dd>
                {#if c.default}<dt>{tr('Padrão', 'Default')}</dt><dd class="mono">{c.default}</dd>{/if}
                {#if c.extra}<dt>Extra</dt><dd class="mono">{c.extra}</dd>{/if}
                {#if ref}<dt>{tr('Aponta para', 'Points to')}</dt><dd><button class="act" onclick={() => workspace.openTable(table.connId, ref.schema ?? table.schema, ref.table, 'table')}>{ref.text}</button></dd>{/if}
                {#each indexesOf(c.name) as x (x.name)}<dt>{x.primary ? tr('Chave', 'Key') : x.unique ? tr('Índice único', 'Unique index') : tr('Índice', 'Index')}</dt><dd class="mono">{x.name}</dd>{/each}
              </dl>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {:else}
    <div class="empty">
      <Icon name="record" size={22} />
      <p>{tr('Selecione um valor nos resultados para ver a linha inteira aqui.', 'Select a value in the results to see its whole row here.')}</p>
    </div>
  {/if}
</div>

<style>
  .details {
    height: 100%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    font-size: 12.5px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border-bottom: 1px solid var(--line-soft);
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .which {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .nth {
    white-space: nowrap;
  }
  .which + .nth {
    margin-left: auto;
  }
  .which + .nth b {
    font-weight: 400;
    color: inherit;
  }
  .was {
    display: flex;
    gap: 8px;
    padding: 2px 7px 3px;
    font: 12px var(--mono);
    color: var(--muted);
  }
  .was s {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .willrun {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    flex: none;
    padding: 9px 12px 11px;
    border-top: 1px solid var(--line);
    font-size: 11.5px;
    color: var(--muted);
  }
  .willrun pre {
    width: 100%;
    max-height: 150px;
    margin: 5px 0 0;
    overflow: auto;
    font: 12px/1.55 var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    color: var(--ink-2);
    user-select: text;
  }
  .row b {
    color: var(--ink);
  }
  .row em {
    font-style: normal;
    color: var(--yellow);
  }
  .row em.del {
    color: var(--red);
  }
  .fields {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 0;
  }
  .split .fields {
    flex: 1 1 45%;
  }
  .whole {
    flex: 1 1 55%;
    min-height: 0;
    border-top: 1px solid var(--line);
  }
  .field {
    padding: 5px 12px 6px 10px;
    border-left: 2px solid transparent;
  }
  .field.on {
    border-left-color: var(--accent);
    background: var(--accent-soft);
  }
  .field.edited .value {
    background: var(--edit);
    border-color: var(--edit-line);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 20px;
  }
  .label {
    all: unset;
    font-weight: 600;
    color: var(--ink-2);
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .label:focus-visible,
  .col:focus-visible,
  .act:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
    border-radius: 4px;
  }
  small {
    color: var(--faint);
    font: 11px var(--mono);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .grow {
    flex: 1;
  }
  .act {
    all: unset;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
    max-width: 50%;
    font-size: 11px;
    color: var(--accent);
    cursor: pointer;
  }
  .act:hover {
    text-decoration: underline;
  }
  .value {
    display: block;
    width: 100%;
    padding: 3px 7px;
    border: 1px solid transparent;
    border-radius: 5px;
    background: none;
    font: 12.5px/1.45 var(--mono);
    color: var(--ink);
    max-height: 120px;
    overflow: auto;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    field-sizing: content;
    resize: none;
    user-select: text;
  }
  textarea.value {
    border-color: var(--line-soft);
    background: var(--bg);
  }
  textarea.value:focus {
    outline: none;
    border-color: var(--accent);
  }
  .value.none,
  .value::placeholder {
    color: var(--faint);
    font-style: italic;
  }
  .pk,
  .ic.pk {
    color: var(--yellow);
  }
  .ic.fk {
    color: var(--teal);
  }
  .table {
    overflow: auto;
    padding: 12px 0;
  }
  .table > :not(ul) {
    margin-left: 14px;
    margin-right: 14px;
  }
  h3 {
    margin: 0 0 4px;
    font: 600 15px var(--display);
    overflow-wrap: anywhere;
  }
  .comment,
  .tip {
    margin: 0 0 8px;
    color: var(--muted);
  }
  .facts {
    display: flex;
    gap: 22px;
    margin: 10px 0 12px;
  }
  dt {
    color: var(--muted);
    font-size: 11.5px;
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .facts dd {
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 6px 0 0;
    border-top: 1px solid var(--line-soft);
  }
  li.open {
    background: var(--row-hover);
  }
  .col {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 14px;
    cursor: pointer;
  }
  .col:hover {
    background: var(--row-hover);
  }
  .col b {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .col small {
    margin-left: auto;
  }
  .ic {
    width: 12px;
    flex: none;
    display: grid;
  }
  .more {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 12px;
    margin: 0;
    padding: 2px 14px 10px 33px;
  }
  .wide {
    grid-column: 1 / -1;
    color: var(--ink-2);
  }
  .mono {
    font: 12px var(--mono);
  }
  .empty {
    margin: auto;
    padding: 24px;
    text-align: center;
    color: var(--muted);
  }
</style>
