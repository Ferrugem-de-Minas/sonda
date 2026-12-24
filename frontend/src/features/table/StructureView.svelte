<script lang="ts">
  /** Everything about a table in one page: its columns, indexes, constraints, relations and DDL. */
  import { traits } from '../../lib/traits';
  import { tr } from '../../lib/i18n';
  import { quoteIdent } from '../../lib/dialects.svelte';
  import { formatBytes, formatCount } from '../../lib/units';
  import { connections } from '../../state/connections.svelte';
  import type { TableTab } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import type { TableDetails } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import Relations from './Relations.svelte';
  import { foreignKeys } from './relations';

  let { tab, d, copy }: { tab: TableTab; d: TableDetails; copy: (text: string) => void } = $props();

  const conn = $derived(connections.get(tab.connId));
  const keys = $derived(foreignKeys(tab.connId, tab.schema, tab.name, d));
  const targets = $derived([...new Set(keys.map((k) => k.refTable))]);
  const pk = $derived(d.columns.filter((c) => c.primaryKey).map((c) => c.name));
  const hasRelations = $derived(['table', 'partitioned'].includes(tab.objKind) && traits(conn?.driver).relations);
  const hasComments = $derived(d.columns.some((c) => c.comment));
  const CONSTRAINT: Record<string, string> = { primary: tr('Chave primária', 'Primary key'), foreign: tr('Chave estrangeira', 'Foreign key'), unique: tr('Única', 'Unique'), check: tr('Verificação', 'Check'), exclusion: tr('Exclusão', 'Exclusion') };

  const reference = (name: string) => {
    const k = keys.find((x) => x.columns.includes(name));
    return k ? { schema: k.refSchema ?? tab.schema, table: k.refTable, column: k.refColumns[k.columns.indexOf(name)] ?? '' } : null;
  };
  /** Indexes that help a search by this column alone: the ones it comes first in. */
  const indexesOf = (name: string) => d.indexes.filter((i) => !i.primary && i.columns.includes(name)).map((i) => ({ ...i, first: i.columns[0] === name }));

  let filter = $state('');
  const columns = $derived(d.columns.filter((c) => !filter || `${c.name} ${c.dataType} ${c.comment ?? ''}`.toLowerCase().includes(filter.toLowerCase())));

  let page: HTMLElement | undefined = $state();
  let here = $state('columns');
  const sections = $derived([
    { id: 'columns', label: tr('Colunas', 'Columns'), n: d.columns.length },
    { id: 'indexes', label: tr('Índices', 'Indexes'), n: d.indexes.length },
    { id: 'constraints', label: tr('Restrições', 'Constraints'), n: d.constraints.length },
    ...(hasRelations ? [{ id: 'relations', label: tr('Relações', 'Relations'), n: null }] : []),
    { id: 'ddl', label: 'DDL', n: null },
  ]);
  const at = (id: string) => page?.querySelector<HTMLElement>(`[data-section="${id}"]`);
  function go(id: string) {
    at(id)?.scrollIntoView({ block: 'start' });
    here = id;
  }
  function follow() {
    if (!page) return;
    const top = page.getBoundingClientRect().top + 60;
    // The last ones may never reach the top.
    if (page.scrollTop + page.clientHeight >= page.scrollHeight - 2 && page.scrollTop > 0) return;
    here = sections.filter((s) => (at(s.id)?.getBoundingClientRect().top ?? Infinity) <= top).at(-1)?.id ?? 'columns';
  }
</script>

<div class="page scroll-thin" bind:this={page} onscroll={follow}>
  <dl class="facts">
    {#if d.rowEstimate != null}<div><dt>{tr('Linhas', 'Rows')}</dt><dd>~{formatCount(d.rowEstimate)}</dd></div>{/if}
    {#if d.sizeBytes != null}<div><dt>{tr('Tamanho', 'Size')}</dt><dd>{formatBytes(d.sizeBytes)}</dd></div>{/if}
    <div>
      <dt>{tr('Chave primária', 'Primary key')}</dt>
      <dd class="mono" class:missing={!pk.length}>{pk.join(', ') || tr('nenhuma', 'none')}</dd>
    </div>
    {#if keys.length}<div><dt>{tr('Aponta para', 'Points to')}</dt><dd>{targets.length > 2 ? tr(`${targets.length} tabelas`, `${targets.length} tables`) : targets.join(', ')}</dd></div>{/if}
  </dl>

  <nav aria-label={tr('Partes da estrutura', 'Parts of the structure')}>
    {#each sections as s (s.id)}<button class:on={here === s.id} aria-current={here === s.id ? 'location' : undefined} onclick={() => go(s.id)}>{s.label}{#if s.n !== null}<span>{s.n}</span>{/if}</button>{/each}
    <span class="grow"></span>
    {#if d.columns.length > 12}<input class="input" placeholder={tr('Achar coluna…', 'Find column…')} aria-label={tr('Achar coluna', 'Find column')} bind:value={filter} oninput={() => go('columns')} />{/if}
  </nav>

  <section data-section="columns">
    <h3>{tr('Colunas', 'Columns')}</h3>
    <table>
      <thead><tr><th>{tr('Coluna', 'Column')}</th><th>{tr('Tipo', 'Type')}</th><th>{tr('Nulo', 'Null')}</th><th>{tr('Padrão', 'Default')}</th><th>{tr('Chave e índices', 'Key and indexes')}</th>{#if hasComments}<th>{tr('Comentário', 'Comment')}</th>{/if}</tr></thead>
      <tbody>
        {#each columns as c (c.name)}
          {@const ref = reference(c.name)}
          <tr class:on={tab.column === c.name} onclick={() => (tab.column = c.name)}>
            <td class="name"><button class="copyable" title={tr('Copiar nome', 'Copy name')} onclick={() => copy(quoteIdent(c.name, conn?.driver))}>{c.name}</button></td>
            <td class="mono type">{c.dataType}{#if c.extra}<span class="extra">{c.extra}</span>{/if}</td>
            <td>{#if c.nullable}<span class="muted">{tr('sim', 'yes')}</span>{:else}{tr('não', 'no')}{/if}</td>
            <td class="mono dim">{c.default ?? ''}</td>
            <td class="keys">
              {#if c.primaryKey}<span class="tag primary"><Icon name="key" size={11} />{tr('primária', 'primary')}</span>{/if}
              {#if ref}<button class="tag foreign" title={tr(`Abrir ${ref.table}`, `Open ${ref.table}`)} onclick={() => workspace.openTable(tab.connId, ref.schema, ref.table, 'table')}><Icon name="link" size={11} />{ref.table}.{ref.column}</button>{/if}
              {#each indexesOf(c.name) as i (i.name)}<span class="tag" class:second={!i.first} title={`${i.name} (${i.columns.join(', ')})`}>{(i.unique ? tr('única', 'unique') : tr('índice', 'index')) + (i.columns.length > 1 ? ` ${i.columns.indexOf(c.name) + 1}/${i.columns.length}` : '')}</span>{/each}
            </td>
            {#if hasComments}<td class="dim">{c.comment ?? ''}</td>{/if}
          </tr>
        {:else}<tr><td colspan="6" class="none">{tr('Nenhuma coluna com esse nome.', 'No column with that name.')}</td></tr>{/each}
      </tbody>
    </table>
  </section>

  <section data-section="indexes">
    <h3>{tr('Índices', 'Indexes')}</h3>
    {#if !d.indexes.length}<p class="none">{tr('Esta tabela não tem índices.', 'This table has no indexes.')}</p>{:else}
      <table>
        <thead><tr><th>{tr('Índice', 'Index')}</th><th>{tr('Colunas', 'Columns')}</th><th>{tr('Tipo', 'Type')}</th><th>{tr('Definição', 'Definition')}</th></tr></thead>
        <tbody>
          {#each d.indexes as ix (ix.name)}
            <tr>
              <td class="name">{ix.name}</td>
              <td class="mono">{ix.columns.join(', ')}</td>
              <td class="keys">
                {#if ix.primary}<span class="tag primary">{tr('primária', 'primary')}</span>{:else if ix.unique}<span class="tag">{tr('única', 'unique')}</span>{/if}
                {#if ix.method}<span class="muted">{ix.method}</span>{/if}
              </td>
              <td class="mono dim def">{ix.definition ?? ''}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>

  <section data-section="constraints">
    <h3>{tr('Restrições', 'Constraints')}</h3>
    {#if !d.constraints.length}<p class="none">{tr('Esta tabela não tem restrições.', 'This table has no constraints.')}</p>{:else}
      <table>
        <thead><tr><th>{tr('Restrição', 'Constraint')}</th><th>{tr('Tipo', 'Type')}</th><th>{tr('Colunas', 'Columns')}</th><th>{tr('Referência ou regra', 'Reference or rule')}</th></tr></thead>
        <tbody>
          {#each d.constraints as c (c.name)}
            <tr>
              <td class="name">{c.name}</td>
              <td class="keys"><span class="tag {c.kind}">{CONSTRAINT[c.kind] ?? c.kind}</span></td>
              <td class="mono">{c.columns.join(', ')}</td>
              <td class="mono">
                {#if c.refTable}{c.refSchema ? c.refSchema + '.' : ''}{c.refTable}({c.refColumns.join(', ')})
                  {#if c.onDelete && c.onDelete !== 'NO ACTION'}<span class="muted"> {tr('· ao excluir', '· on delete')} {c.onDelete.toLowerCase()}</span>{/if}
                {:else if !['primary', 'unique'].includes(c.kind)}<span class="dim def">{c.definition ?? ''}</span>{/if}
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    {/if}
  </section>

  {#if hasRelations}
    <section data-section="relations">
      <h3>{tr('Relações', 'Relations')}</h3>
      <Relations {tab} details={d} />
    </section>
  {/if}

  <section data-section="ddl">
    <h3>DDL <button class="btn sm ghost" onclick={() => copy(d.ddl ?? '')} disabled={!d.ddl}><Icon name="copy" size={13} />{tr('Copiar', 'Copy')}</button></h3>
    <pre class="scroll-thin">{d.ddl ?? tr('Definição indisponível.', 'Definition unavailable.')}</pre>
  </section>
</div>

<style>
  .page {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding-bottom: 24px;
  }
  .facts {
    display: flex;
    flex-wrap: wrap;
    gap: 10px 34px;
    margin: 0;
    padding: 14px 18px 12px;
  }
  dt {
    font-size: 11.5px;
    color: var(--muted);
  }
  dd {
    margin: 1px 0 0;
    font-size: 15px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  dd.mono {
    font: 600 14px var(--mono);
  }
  dd.missing {
    color: var(--muted);
    font-weight: 400;
  }
  nav {
    position: sticky;
    top: 0;
    z-index: 3;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 6px 12px;
    border-block: 1px solid var(--line);
    background: var(--panel-2);
    overflow-x: auto;
  }
  nav button {
    all: unset;
    padding: 3px 9px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--muted);
    white-space: nowrap;
    cursor: pointer;
  }
  nav button:hover {
    color: var(--ink);
  }
  nav button.on {
    color: var(--ink);
    background: var(--panel-3);
  }
  nav button:focus-visible,
  .copyable:focus-visible {
    outline: 2px solid var(--accent);
  }
  nav button span {
    margin-left: 5px;
    color: var(--faint);
    font-variant-numeric: tabular-nums;
  }
  nav .input {
    height: 24px;
    width: 170px;
    font-size: 12.5px;
  }
  .grow {
    flex: 1;
  }
  section {
    scroll-margin-top: 38px;
    padding-top: 14px;
    overflow-x: auto;
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 18px 6px;
    font: 600 14px var(--display);
  }
  table {
    border-collapse: collapse;
    width: 100%;
    font-size: 13px;
  }
  th {
    padding: 5px 18px;
    text-align: left;
    font-weight: 500;
    font-size: 12px;
    color: var(--muted);
    border-bottom: 1px solid var(--line);
    white-space: nowrap;
  }
  td {
    padding: 5px 18px;
    border-bottom: 1px solid var(--line-soft);
    vertical-align: top;
  }
  tr:hover td {
    background: var(--row-hover);
  }
  tr.on td {
    background: var(--accent-soft);
  }
  .name {
    white-space: nowrap;
    font-weight: 500;
  }
  .copyable {
    all: unset;
    cursor: pointer;
  }
  .copyable:hover {
    text-decoration: underline dotted;
  }
  .mono {
    font-family: var(--mono);
  }
  .type {
    white-space: nowrap;
    color: var(--ink-2);
  }
  .extra {
    margin-left: 8px;
    font-size: 11px;
    color: var(--muted);
  }
  .muted,
  .dim {
    color: var(--muted);
  }
  .def {
    font-size: 12px;
    word-break: break-word;
  }
  .tag {
    all: unset;
    display: inline-flex;
    align-items: center;
    vertical-align: middle;
    gap: 4px;
    margin-right: 6px;
    padding: 0 7px;
    border-radius: 5px;
    font-size: 11.5px;
    line-height: 19px;
    background: var(--panel-3);
    color: var(--ink-2);
    white-space: nowrap;
  }
  .tag.second {
    background: none;
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--muted);
  }
  .tag.primary {
    background: color-mix(in srgb, var(--accent) 18%, transparent);
    color: var(--ink);
  }
  .tag.foreign {
    color: var(--teal);
  }
  button.tag {
    cursor: pointer;
  }
  button.tag:hover {
    text-decoration: underline;
  }
  button.tag:focus-visible {
    outline: 2px solid var(--accent);
  }
  .none {
    margin: 0;
    padding: 4px 18px 8px;
    color: var(--muted);
  }
  pre {
    margin: 0 18px;
    padding: 12px 14px;
    overflow: auto;
    border-radius: 8px;
    background: var(--panel-2);
    font: 12.5px/1.6 var(--mono);
    color: var(--ink-2);
    user-select: text;
  }
</style>
