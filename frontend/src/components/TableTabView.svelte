<script lang="ts">
  import { app, formatBytes, formatCount, quoteIdent, type TableTab } from '../lib/state.svelte';
  import Grid from './Grid.svelte';
  import Icon from './Icon.svelte';

  let { tab }: { tab: TableTab } = $props();

  const conn = $derived(app.conn(tab.connId));
  const d = $derived(tab.details);
  const isRoutine = $derived(['function', 'procedure', 'trigger', 'sequence'].includes(tab.objKind));
  const KIND: Record<string, string> = {
    table: 'Tabela',
    partitioned: 'Tabela particionada',
    view: 'View',
    matview: 'View materializada',
    dictionary: 'Dicionário',
    foreign: 'Tabela estrangeira',
    function: 'Função',
    procedure: 'Procedimento',
    sequence: 'Sequência',
    trigger: 'Trigger',
    system: 'Tabela do sistema',
  };

  const views = $derived(
    isRoutine
      ? ([['ddl', 'Definição']] as const)
      : ([
          ['data', 'Dados'],
          ['columns', `Colunas ${d ? d.columns.length : ''}`],
          ['indexes', `Índices ${d ? d.indexes.length : ''}`],
          ['constraints', `Restrições ${d ? d.constraints.length : ''}`],
          ['ddl', 'DDL'],
        ] as const),
  );

  let whereDraft = $state('');
  let orderDraft = $state('');
  $effect(() => {
    whereDraft = tab.where;
    orderDraft = tab.orderBy;
  });

  async function applyFilter() {
    tab.where = whereDraft;
    tab.orderBy = orderDraft;
    tab.loading = true;
    try {
      await app.loadTableData(tab);
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.loading = false;
    }
  }

  async function more() {
    if (tab.loading) return;
    tab.loading = true;
    try {
      await app.loadTableData(tab, true);
    } finally {
      tab.loading = false;
    }
  }

  function openInEditor() {
    app.newSqlTab(tab.connId, (tab.view === 'ddl' && d?.ddl ? d.ddl : app.tableSql(tab)) + '\n', tab.schema);
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      app.notify('Copiado', 'ok');
    } catch {
      app.notify('Não foi possível copiar', 'error');
    }
  }

  function key(e: KeyboardEvent) {
    if (e.key === 'Enter') void applyFilter();
  }

  const fkByColumn = $derived.by(() => {
    const m: Record<string, string> = {};
    for (const c of d?.constraints ?? []) if (c.kind === 'foreign' && c.columns.length === 1 && c.refTable) m[c.columns[0]] = `${c.refTable}.${c.refColumns[0] ?? ''}`;
    return m;
  });

  const CONSTRAINT: Record<string, string> = { primary: 'Chave primária', foreign: 'Chave estrangeira', unique: 'Única', check: 'Verificação', exclusion: 'Exclusão' };
</script>

<section class="tt">
  <header class="head">
    <div class="title">
      <span class="kindicon"><Icon name={tab.objKind === 'system' ? 'table' : tab.objKind} size={18} /></span>
      <div>
        <h2><span class="schema">{tab.schema}.</span>{tab.name}</h2>
        <p>
          {KIND[tab.objKind] ?? tab.objKind}
          {#if d?.engine && d.engine !== 'View' && d.engine !== 'Dictionary'}· {d.engine}{/if}
          {#if d?.rowEstimate != null}· ~{formatCount(d.rowEstimate)} linhas{/if}
          {#if d?.sizeBytes != null}· {formatBytes(d.sizeBytes)}{/if}
          {#if conn}· <span class="connname" style:--c={conn.color ?? 'var(--faint)'}>{conn.name}</span>{/if}
          {#if d?.comment}<span class="comment">— {d.comment}</span>{/if}
        </p>
      </div>
    </div>
    <div class="actions">
      <button class="btn sm" onclick={openInEditor}><Icon name="sql" size={14} />Abrir no editor</button>
      <button class="btn sm icon ghost" title="Atualizar" aria-label="Atualizar" onclick={() => app.refreshTable(tab, tab.view === 'data')}><Icon name="refresh" size={15} /></button>
    </div>
  </header>

  <nav class="views">
    {#each views as [v, label] (v)}
      <button class:active={tab.view === v} onclick={() => (tab.view = v)}>{label}</button>
    {/each}
  </nav>

  <div class="content">
    {#if tab.error}
      <div class="err"><Icon name="warn" size={16} />{tab.error}</div>
    {:else if !d && tab.loading}
      <div class="loading"><span class="pulse"></span>Carregando…</div>
    {:else if tab.view === 'data'}
      <div class="filter">
        <label class="f where">
          <span>WHERE</span>
          <input class="mono" placeholder={d?.columns[0] ? `${d.columns[0].name} > 100` : ''} bind:value={whereDraft} onkeydown={key} spellcheck="false" />
        </label>
        <label class="f order">
          <span>ORDER BY</span>
          <input class="mono" placeholder={d?.columns.find((c) => c.primaryKey)?.name ?? d?.columns[0]?.name ?? ''} bind:value={orderDraft} onkeydown={key} spellcheck="false" />
        </label>
        <button class="btn sm primary" onclick={applyFilter} disabled={tab.loading}><Icon name="filter" size={13} />Aplicar</button>
      </div>
      <div class="gridwrap">
        {#if tab.data?.error}
          <div class="err"><Icon name="warn" size={16} />{tab.data.error.message}</div>
        {:else if tab.data}
          <Grid columns={tab.data.columns} rows={tab.data.rows} truncated={tab.data.truncated} loading={tab.loading} onLoadMore={more} />
          {#if tab.loading}<div class="busy"></div>{/if}
        {/if}
      </div>
      {#if tab.data && !tab.data.error}
        <footer class="foot">
          <span><b>{tab.data.rows.length.toLocaleString('pt-BR')}</b> {tab.data.rows.length === 1 ? 'carregada' : 'carregadas'}{d?.rowEstimate != null ? ` de ~${formatCount(d.rowEstimate)}` : ''}</span>
          <span class="muted">{tab.data.durationMs < 1 ? '<1 ms' : `${Math.round(tab.data.durationMs)} ms`}</span>
          {#if tab.data.truncated}<button class="btn sm ghost" onclick={more} disabled={tab.loading}>Carregar mais</button>{/if}
          <span class="grow"></span>
          <button class="btn sm" onclick={() => tab.data && app.exportResult(tab.connId, { ...tab.data, statement: app.tableSql(tab) }, tab.name)}><Icon name="download" size={14} />CSV</button>
        </footer>
      {/if}
    {:else if tab.view === 'columns' && d}
      <div class="tablewrap scroll-thin">
        <table>
          <thead><tr><th class="n">#</th><th>Coluna</th><th>Tipo</th><th>Nulo</th><th>Padrão</th><th>Comentário</th></tr></thead>
          <tbody>
            {#each d.columns as c (c.name)}
              <tr>
                <td class="n">{c.position}</td>
                <td class="name">
                  {#if c.primaryKey}<span class="pk" title="Chave primária"><Icon name="key" size={13} /></span>{:else if fkByColumn[c.name]}<span class="fk" title="Referencia {fkByColumn[c.name]}"><Icon name="link" size={13} /></span>{/if}
                  <button class="copyable" title="Copiar nome" onclick={() => copy(quoteIdent(c.name, conn?.driver))}>{c.name}</button>
                  {#if fkByColumn[c.name]}<span class="ref">→ {fkByColumn[c.name]}</span>{/if}
                </td>
                <td class="mono type">{c.dataType}{#if c.extra}<span class="extra">{c.extra}</span>{/if}</td>
                <td>{#if c.nullable}<span class="muted">sim</span>{:else}<b class="nn">não</b>{/if}</td>
                <td class="mono dim">{c.default ?? ''}</td>
                <td class="dim">{c.comment ?? ''}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else if tab.view === 'indexes' && d}
      <div class="tablewrap scroll-thin">
        {#if d.indexes.length === 0}<p class="none">Esta tabela não tem índices.</p>{:else}
          <table>
            <thead><tr><th>Índice</th><th>Colunas</th><th>Tipo</th><th>Definição</th></tr></thead>
            <tbody>
              {#each d.indexes as ix (ix.name)}
                <tr>
                  <td class="name">{ix.name}</td>
                  <td class="mono">{ix.columns.join(', ')}</td>
                  <td>
                    {#if ix.primary}<span class="tag pk">primária</span>{:else if ix.unique}<span class="tag">única</span>{/if}
                    {#if ix.method}<span class="muted">{ix.method}</span>{/if}
                  </td>
                  <td class="mono dim def">{ix.definition ?? ''}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {:else if tab.view === 'constraints' && d}
      <div class="tablewrap scroll-thin">
        {#if d.constraints.length === 0}<p class="none">Esta tabela não tem restrições.</p>{:else}
          <table>
            <thead><tr><th>Restrição</th><th>Tipo</th><th>Colunas</th><th>Referência</th><th>Definição</th></tr></thead>
            <tbody>
              {#each d.constraints as c (c.name)}
                <tr>
                  <td class="name">{c.name}</td>
                  <td><span class="tag {c.kind}">{CONSTRAINT[c.kind] ?? c.kind}</span></td>
                  <td class="mono">{c.columns.join(', ')}</td>
                  <td class="mono">
                    {#if c.refTable}{c.refSchema ? c.refSchema + '.' : ''}{c.refTable}({c.refColumns.join(', ')})
                      {#if c.onDelete && c.onDelete !== 'NO ACTION'}<span class="muted"> · ao excluir {c.onDelete.toLowerCase()}</span>{/if}
                    {/if}
                  </td>
                  <td class="mono dim def">{c.definition ?? ''}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {:else if tab.view === 'ddl'}
      <div class="ddl">
        <button class="btn sm copybtn" onclick={() => copy(d?.ddl ?? '')}><Icon name="copy" size={13} />Copiar</button>
        <pre class="scroll-thin">{d?.ddl ?? 'Definição indisponível.'}</pre>
      </div>
    {/if}
  </div>
</section>

<style>
  .tt {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--panel);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 14px 18px 10px;
  }
  .title {
    display: flex;
    gap: 12px;
    align-items: center;
    min-width: 0;
  }
  .kindicon {
    width: 36px;
    height: 36px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h2 {
    margin: 0;
    font: 600 18px/1.2 var(--display);
    letter-spacing: -0.01em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .schema {
    color: var(--faint);
    font-weight: 500;
  }
  .head p {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .connname::before {
    content: '';
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--c);
    margin-right: 5px;
    vertical-align: 1px;
  }
  .comment {
    font-style: italic;
  }
  .actions {
    display: flex;
    gap: 6px;
    flex: none;
  }
  .views {
    display: flex;
    gap: 4px;
    padding: 0 14px;
    border-bottom: 1px solid var(--line);
  }
  .views button {
    all: unset;
    padding: 8px 10px 9px;
    font-size: 13px;
    color: var(--muted);
    cursor: pointer;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
    font-variant-numeric: tabular-nums;
  }
  .views button:hover {
    color: var(--ink);
  }
  .views button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: 4px;
  }
  .views button.active {
    color: var(--ink);
    border-bottom-color: var(--teal);
    font-weight: 600;
  }
  .content {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .filter {
    display: flex;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    background: var(--panel-2);
  }
  .f {
    display: flex;
    align-items: center;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--panel);
    min-width: 0;
  }
  .f:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .where {
    flex: 3;
  }
  .order {
    flex: 1.3;
  }
  .f span {
    padding: 0 8px 0 10px;
    font: 600 10.5px var(--mono);
    letter-spacing: 0.04em;
    color: var(--teal);
    white-space: nowrap;
  }
  .f input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: transparent;
    height: 28px;
    color: var(--ink);
    font-size: 12.5px;
  }
  .mono {
    font-family: var(--mono);
  }
  .gridwrap {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 36px;
    padding: 0 10px;
    border-top: 1px solid var(--line);
    font-size: 12.5px;
    background: var(--panel-2);
  }
  .grow {
    flex: 1;
  }
  .muted {
    color: var(--muted);
  }
  .err {
    margin: 16px;
    padding: 12px 14px;
    display: flex;
    gap: 9px;
    color: var(--red);
    border: 1px solid color-mix(in srgb, var(--red) 35%, transparent);
    border-radius: 8px;
    background: color-mix(in srgb, var(--red) 8%, transparent);
  }
  .loading {
    display: flex;
    gap: 10px;
    align-items: center;
    justify-content: center;
    height: 100%;
    color: var(--muted);
  }
  .pulse {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--teal);
    animation: pulse 1s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
      transform: scale(0.7);
    }
  }
  .busy {
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--teal), transparent) no-repeat;
    background-size: 40% 100%;
    animation: slide 1s linear infinite;
  }
  @keyframes slide {
    from {
      background-position: -40% 0;
    }
    to {
      background-position: 140% 0;
    }
  }
  .tablewrap {
    overflow: auto;
    flex: 1;
  }
  table {
    border-collapse: collapse;
    width: 100%;
    font-size: 13px;
  }
  th {
    position: sticky;
    top: 0;
    background: var(--panel-2);
    text-align: left;
    font-weight: 600;
    font-size: 11.5px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
    white-space: nowrap;
  }
  td {
    padding: 7px 12px;
    border-bottom: 1px solid var(--line-soft);
    vertical-align: top;
  }
  tr:hover td {
    background: var(--row-hover);
  }
  .n {
    width: 32px;
    color: var(--faint);
    text-align: right;
    font-variant-numeric: tabular-nums;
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
  .pk {
    color: var(--yellow);
    margin-right: 5px;
    vertical-align: -1px;
  }
  .fk {
    color: var(--teal);
    margin-right: 5px;
    vertical-align: -1px;
  }
  .ref {
    margin-left: 6px;
    font-size: 11.5px;
    color: var(--faint);
    font-weight: 400;
  }
  .type {
    color: var(--accent);
    white-space: nowrap;
  }
  .extra {
    margin-left: 8px;
    font-size: 11px;
    color: var(--teal);
  }
  .nn {
    font-weight: 600;
  }
  .dim {
    color: var(--muted);
  }
  .def {
    font-size: 12px;
    word-break: break-word;
  }
  .tag {
    display: inline-block;
    padding: 1px 7px;
    border-radius: 99px;
    font-size: 11.5px;
    background: var(--panel-3);
    color: var(--ink-2);
    margin-right: 6px;
    white-space: nowrap;
  }
  .tag.pk,
  .tag.primary {
    background: color-mix(in srgb, var(--yellow) 18%, transparent);
    color: var(--yellow);
  }
  .tag.foreign {
    background: color-mix(in srgb, var(--teal) 16%, transparent);
    color: var(--teal);
  }
  .tag.check {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .none {
    padding: 18px;
    color: var(--muted);
  }
  .ddl {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .ddl pre {
    flex: 1;
    margin: 0;
    padding: 16px 18px;
    overflow: auto;
    font: 12.5px/1.6 var(--mono);
    color: var(--ink-2);
    white-space: pre;
  }
  .copybtn {
    position: absolute;
    right: 16px;
    top: 12px;
  }
</style>
