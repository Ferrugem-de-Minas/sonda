<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { formatCount } from '../../lib/units';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { runner } from '../../state/runner.svelte';
  import type { SearchTab } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import { rpc } from '../../api';
  import type { NameHit } from '../../api/generated/NameHit';
  import type { DataHit } from '../../api/generated/DataHit';
  import type { ObjectInfo } from '../../api/types';
  import Icon from '../../components/Icon.svelte';

  let { tab }: { tab: SearchTab } = $props();

  const conn = $derived(connections.get(tab.connId));
  const schemas = $derived((catalog.schemas[tab.connId] ?? []).filter((s) => !s.system || tab.schema === s.name));

  // The text search needs one schema: start on the connection's default one.
  $effect(() => {
    if (tab.mode !== 'data' || tab.schema) return;
    // The schema list comes with the connection.
    if (!catalog.schemas[tab.connId]) return void connections.ensureConnected(tab.connId).catch(() => {});
    const pick = runner.sqlSchema({ connId: tab.connId });
    if (pick) tab.schema = pick;
  });

  let text = $state('');
  let input: HTMLInputElement | undefined = $state();
  $effect(() => {
    if (workspace.activeTabId === tab.id) queueMicrotask(() => input?.focus());
  });

  // ------------------------------------------------------------ names

  let system = $state(false);
  let names = $state<{ text: string; hits: NameHit[]; truncated: boolean; schemas: number; errors: string[]; ms: number } | null>(null);
  let namesBusy = $state(false);
  let namesError = $state<string | null>(null);

  async function searchNames() {
    const t = text.trim();
    if (!t) return;
    namesBusy = true;
    namesError = null;
    const started = performance.now();
    try {
      await connections.ensureConnected(tab.connId);
      const r = await rpc('searchNames', { id: tab.connId, text: t, system });
      names = { text: t, ...r, ms: performance.now() - started };
    } catch (e) {
      namesError = String((e as Error).message ?? e);
    } finally {
      namesBusy = false;
    }
  }

  const bySchema = $derived.by(() => {
    const m = new Map<string, NameHit[]>();
    for (const h of names?.hits ?? []) {
      const list = m.get(h.schema) ?? [];
      list.push(h);
      m.set(h.schema, list);
    }
    return [...m.entries()];
  });

  function openHit(h: NameHit) {
    workspace.openTable(tab.connId, h.schema, h.name, h.kind);
  }

  /** The matched part of a name, for bold; `*` searches show no mark. */
  function marked(name: string, q: string): [string, string, string] {
    if (q.includes('*')) return [name, '', ''];
    const fold = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
    // Folding keeps the length for the accents we search without.
    const at = fold(name).indexOf(fold(q));
    if (at < 0 || fold(name).length !== name.length) return [name, '', ''];
    return [name.slice(0, at), name.slice(at, at + q.length), name.slice(at + q.length)];
  }

  // ------------------------------------------------------------- data

  let views = $state(false);
  let limit = $state(1000);
  type Row = DataHit & { kind: string };
  let data = $state<{ text: string; schema: string; total: number; done: number; rows: Row[]; ms: number; stopped: boolean } | null>(null);
  let dataBusy = $state(false);
  let dataError = $state<string | null>(null);
  let run = 0;

  async function searchData() {
    const t = text.trim();
    const schema = tab.schema;
    if (!t || !schema) return;
    const mine = ++run;
    dataBusy = true;
    dataError = null;
    const started = performance.now();
    try {
      await connections.ensureConnected(tab.connId);
      await catalog.loadObjects(tab.connId, schema);
      const objs = catalog.objects[`${tab.connId}|${schema}`];
      if (!Array.isArray(objs)) throw new Error(objs && typeof objs === 'object' ? objs.error : tr('Não consegui ler as tabelas do esquema.', "Couldn't read the schema's tables."));
      const kinds = views ? ['table', 'partitioned', 'matview', 'view', 'foreign'] : ['table', 'partitioned', 'matview'];
      const tables = (objs as ObjectInfo[]).filter((o) => kinds.includes(o.kind));
      data = { text: t, schema, total: tables.length, done: 0, rows: [], ms: 0, stopped: false };
      let next = 0;
      const worker = async () => {
        while (next < tables.length && mine === run) {
          const o = tables[next++];
          const hit = await rpc('searchTable', { id: tab.connId, schema, table: o.name, text: t, limit }).catch(
            (e) => ({ table: o.name, count: 0, capped: false, columns: [], filter: '', skipped: null, error: String((e as Error).message ?? e) }) as DataHit,
          );
          if (mine !== run || !data) return;
          data.rows.push({ ...hit, kind: o.kind });
          data.done++;
          data.ms = performance.now() - started;
        }
      };
      await Promise.all([worker(), worker(), worker()]);
    } catch (e) {
      dataError = String((e as Error).message ?? e);
    } finally {
      if (mine === run) dataBusy = false;
    }
  }

  function stop() {
    run++;
    dataBusy = false;
    if (data) data.stopped = true;
  }

  const found = $derived((data?.rows ?? []).filter((r) => r.count > 0).sort((a, b) => b.count - a.count || a.table.localeCompare(b.table)));
  const failed = $derived((data?.rows ?? []).filter((r) => r.error));
  const skipped = $derived((data?.rows ?? []).filter((r) => r.skipped));
  const empty = $derived((data?.rows ?? []).filter((r) => !r.error && !r.skipped && r.count === 0));
  const totalRows = $derived(found.reduce((n, r) => n + r.count, 0));
  let showEmpty = $state(false);

  function openRows(r: Row) {
    if (!data) return;
    workspace.openTable(tab.connId, data.schema, r.table, r.kind, r.filter);
  }

  function go() {
    if (tab.mode === 'names') void searchNames();
    else void searchData();
  }

  const ms = (n: number) => (n < 1000 ? `${Math.round(n)} ms` : `${(n / 1000).toFixed(1).replace('.', ',')} s`);
  const KIND: Record<string, string> = {
    table: tr('tabela', 'table'),
    partitioned: tr('tabela', 'table'),
    view: 'view',
    matview: tr('view mat.', 'mat. view'),
    foreign: tr('estrangeira', 'foreign'),
    dictionary: tr('dicionário', 'dictionary'),
    function: tr('função', 'function'),
    procedure: tr('procedimento', 'procedure'),
    sequence: tr('sequência', 'sequence'),
    trigger: 'trigger',
    event: tr('evento', 'event'),
    extension: tr('extensão', 'extension'),
    system: tr('sistema', 'system'),
  };
</script>

<div class="search">
  <header>
    <div class="title">
      <span class="badge"><Icon name="search" size={16} /></span>
      <div>
        <h2>{tr('Buscar', 'Search')}</h2>
        <p>{conn?.name ?? ''}</p>
      </div>
    </div>
    <div class="seg" role="tablist" aria-label={tr('O que buscar', 'What to search')}>
      <button role="tab" aria-selected={tab.mode === 'names'} class:on={tab.mode === 'names'} onclick={() => (tab.mode = 'names')}>
        <Icon name="table" size={13} />{tr('Nomes de objetos e colunas', 'Names of objects and columns')}
      </button>
      <button role="tab" aria-selected={tab.mode === 'data'} class:on={tab.mode === 'data'} onclick={() => (tab.mode = 'data')}>
        <Icon name="braces" size={13} />{tr('Texto dentro das tabelas', 'Text inside the tables')}
      </button>
    </div>
  </header>

  <form
    class="bar"
    onsubmit={(e) => {
      e.preventDefault();
      go();
    }}
  >
    <label class="field">
      <Icon name="search" size={15} />
      <input
        bind:this={input}
        bind:value={text}
        placeholder={tab.mode === 'names' ? tr('Nome ou parte dele, como cliente ou ped*id', 'Name or part of it, like customer or ord*id') : tr('Texto ou número para procurar', 'Text or number to look for')}
        aria-label={tr('Texto da busca', 'Search text')}
        spellcheck="false"
      />
    </label>
    {#if tab.mode === 'data'}
      <label class="pick">
        <span>{tr('Esquema', 'Schema')}</span>
        <select class="input sm" bind:value={tab.schema} aria-label={tr('Esquema', 'Schema')}>
          {#if !tab.schema}<option value={null}>{tr('Escolha…', 'Choose…')}</option>{/if}
          {#each schemas as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
        </select>
      </label>
      <label class="tg"><input type="checkbox" bind:checked={views} />{tr('Views também', 'Views too')}</label>
      <label class="pick" title={tr('Para de contar numa tabela ao chegar neste número', 'Stops counting in a table when it reaches this number')}>
        <span>{tr('Contar até', 'Count up to')}</span>
        <select class="input sm" bind:value={limit} aria-label={tr('Contar até', 'Count up to')}>
          <option value={100}>100</option>
          <option value={1000}>1.000</option>
          <option value={10000}>10.000</option>
        </select>
      </label>
    {:else}
      <label class="tg"><input type="checkbox" bind:checked={system} />{tr('Esquemas do sistema', 'System schemas')}</label>
    {/if}
    {#if dataBusy && tab.mode === 'data'}
      <button type="button" class="btn danger" onclick={stop}><Icon name="stop" size={14} />{tr('Parar', 'Stop')}</button>
    {:else}
      <button class="btn primary" disabled={!text.trim() || (tab.mode === 'data' && !tab.schema) || namesBusy}>
        {#if namesBusy && tab.mode === 'names'}<span class="spin"></span>{:else}<Icon name="search" size={14} />{/if}{tr('Buscar', 'Search')}
      </button>
    {/if}
  </form>

  <div class="body scroll-thin">
    {#if tab.mode === 'names'}
      {#if namesError}
        <div class="msg err"><Icon name="warn" size={15} />{namesError}</div>
      {:else if !names}
        <div class="empty">
          <Icon name="search" size={26} />
          <p>{tr('Procura tabelas, views, funções, triggers e colunas em todos os esquemas desta conexão.', 'Searches tables, views, functions, triggers and columns in all schemas of this connection.')}</p>
          <p class="sub">{tr('Maiúsculas e acentos não importam. Use * para juntar partes:', "Case and accents don't matter. Use * to join parts:")} <code>{tr('ped*id', 'ord*id')}</code> {tr('acha', 'finds')} <code>{tr('pedido_id', 'order_id')}</code>.</p>
        </div>
      {:else}
        <div class="sum">
          <span>{#if names.hits.length}
            <strong>{formatCount(names.hits.length)}{names.truncated ? '+' : ''}</strong> {names.hits.length === 1 ? tr('resultado', 'result') : tr('resultados', 'results')} {tr('em', 'in')} {bySchema.length} {tr('de', 'of')} {names.schemas} {names.schemas === 1 ? tr('esquema', 'schema') : tr('esquemas', 'schemas')}
          {:else}
            {tr('Nada com', 'Nothing with')} <strong>{names.text}</strong> {tr('em', 'in')} {names.schemas} {names.schemas === 1 ? tr('esquema', 'schema') : tr('esquemas', 'schemas')}
          {/if}</span>
          <span class="ms">{ms(names.ms)}</span>
        </div>
        {#each names.errors as e (e)}<div class="msg err small"><Icon name="warn" size={13} />{e}</div>{/each}
        {#each bySchema as [schema, hits] (schema)}
          <section>
            <h3><Icon name="schema" size={13} />{schema}<span>{hits.length}</span></h3>
            <ul>
              {#each hits as h, i (i)}
                {@const [a, b, c] = marked(h.column ?? h.name, names.text)}
                <li>
                  <button class="hit" onclick={() => openHit(h)} title={h.column ? tr(`Abrir ${h.name}`, `Open ${h.name}`) : tr(`Abrir ${h.name}`, `Open ${h.name}`)}>
                    <span class="ico k-{h.kind}"><Icon name={h.column ? 'column' : h.kind === 'system' ? 'table' : h.kind} size={14} /></span>
                    {#if h.column}
                      <span class="nm"><span class="owner">{h.name}.</span>{a}<b>{b}</b>{c}</span>
                      <span class="kind">{tr('coluna', 'column')}</span>
                    {:else}
                      <span class="nm">{a}<b>{b}</b>{c}{#if h.detail}<span class="det">({h.detail})</span>{/if}</span>
                      <span class="kind">{KIND[h.kind] ?? h.kind}</span>
                    {/if}
                  </button>
                </li>
              {/each}
            </ul>
          </section>
        {/each}
        {#if names.truncated}<p class="more">{tr('Há mais resultados. Escreva um nome mais completo para ver os outros.', 'There are more results. Type a more complete name to see the others.')}</p>{/if}
      {/if}
    {:else if dataError}
      <div class="msg err"><Icon name="warn" size={15} />{dataError}</div>
    {:else if !data}
      <div class="empty">
        <Icon name="braces" size={26} />
        <p>{tr('Lê as tabelas de um esquema e mostra em quais aparece o texto, e em quantas linhas.', 'Reads the tables of a schema and shows which ones contain the text, and in how many rows.')}</p>
        <p class="sub">{tr('Olha as colunas de texto e JSON; um número também é comparado às colunas numéricas. Tabelas grandes podem levar um tempo, e dá para parar a qualquer momento.', 'Looks at text and JSON columns; a number is also compared with numeric columns. Large tables may take a while, and you can stop at any time.')}</p>
      </div>
    {:else}
      <div class="sum">
        {#if dataBusy}
          <span class="spin"></span>{tr('Lendo', 'Reading')} {data.done} {tr('de', 'of')} {data.total} {tr('tabelas', 'tables')}
        {:else if found.length}
          <span><strong>{found.length}</strong> {found.length === 1 ? tr('tabela tem', 'table has') : tr('tabelas têm', 'tables have')} <strong>{data.text}</strong>{tr(', em', ', in')} {formatCount(totalRows)}{found.some((r) => r.capped) ? '+' : ''} {totalRows === 1 ? tr('linha', 'row') : tr('linhas', 'rows')}</span>
        {:else}
          <span>{tr('Nenhuma das', 'None of the')} {data.done} {tr('tabelas de', 'tables of')} {data.schema} {tr('tem', 'has')} <strong>{data.text}</strong></span>
        {/if}
        {#if data.stopped}<span class="tag">{tr('parado em', 'stopped at')} {data.done} {tr('de', 'of')} {data.total}</span>{/if}
        <span class="ms">{ms(data.ms)}</span>
      </div>
      <div class="progress" aria-hidden="true"><i style:width="{data.total ? (data.done / data.total) * 100 : 100}%" class:done={!dataBusy}></i></div>
      {#if found.length}
        <ul class="tables">
          {#each found as r (r.table)}
            <li>
              <button class="hit" onclick={() => openRows(r)} title={tr(`Abrir ${r.table} só com essas linhas`, `Open ${r.table} with only these rows`)}>
                <span class="ico k-{r.kind}"><Icon name={r.kind} size={14} /></span>
                <span class="nm">{r.table}</span>
                <span class="cols" title={r.columns.join(', ')}>{r.columns.length} {r.columns.length === 1 ? tr('coluna lida', 'column read') : tr('colunas lidas', 'columns read')}</span>
                <span class="n">{formatCount(r.count)}{r.capped ? '+' : ''} <small>{r.count === 1 && !r.capped ? tr('linha', 'row') : tr('linhas', 'rows')}</small></span>
                <span class="go"><Icon name="chevron" size={13} /></span>
              </button>
            </li>
          {/each}
        </ul>
      {/if}
      {#if failed.length}
        <section class="quiet">
          <h3><Icon name="warn" size={13} />{tr('Não deu para ler', "Couldn't read")}<span>{failed.length}</span></h3>
          {#each failed as r (r.table)}<p class="line"><b>{r.table}</b> {r.error}</p>{/each}
        </section>
      {/if}
      {#if empty.length || skipped.length}
        <section class="quiet">
          <button class="fold" onclick={() => (showEmpty = !showEmpty)} aria-expanded={showEmpty}>
            <span class="chev" class:open={showEmpty}><Icon name="chevron" size={12} /></span>
            {empty.length} {tr('sem o texto', 'without the text')}{#if skipped.length}, {skipped.length} {tr('sem colunas de texto', 'without text columns')}{/if}
          </button>
          {#if showEmpty}
            <p class="names">{[...empty.map((r) => r.table), ...skipped.map((r) => tr(`${r.table} (sem texto)`, `${r.table} (no text)`))].join(' · ')}</p>
          {/if}
        </section>
      {/if}
    {/if}
  </div>
</div>

<style>
  .search {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: 16px;
    padding: 16px 20px 12px;
    flex-wrap: wrap;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 12px;
    flex: 1;
    min-width: 200px;
  }
  .badge {
    width: 36px;
    height: 36px;
    border-radius: 9px;
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 600;
  }
  .title p {
    margin: 1px 0 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .seg {
    display: flex;
    padding: 3px;
    gap: 2px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--panel);
  }
  .seg button {
    all: unset;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 11px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
  }
  .seg button:hover {
    color: var(--ink);
  }
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .seg button.on {
    background: var(--panel-3);
    color: var(--ink);
    box-shadow: 0 1px 0 var(--line);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 0 20px 14px;
    border-bottom: 1px solid var(--line);
    flex-wrap: wrap;
  }
  .field {
    flex: 1;
    min-width: 260px;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 36px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--panel);
    color: var(--muted);
  }
  .field:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .field input {
    all: unset;
    flex: 1;
    font-size: 14px;
    color: var(--ink);
  }
  .field input::placeholder {
    color: var(--faint);
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .tg {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
  }
  .body {
    flex: 1;
    overflow: auto;
    padding: 14px 20px 28px;
  }
  .empty {
    max-width: 520px;
    margin: 56px auto;
    text-align: center;
    color: var(--muted);
  }
  .empty p {
    margin: 12px 0 0;
    color: var(--ink-2);
    font-size: 14px;
  }
  .empty p.sub {
    color: var(--muted);
    font-size: 12.5px;
    line-height: 1.55;
  }
  code {
    font: 12px var(--mono);
    background: var(--panel-2);
    padding: 1px 5px;
    border-radius: 4px;
    color: var(--ink-2);
  }
  .sum {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--ink-2);
    margin-bottom: 10px;
  }
  .sum strong {
    color: var(--ink);
  }
  .ms {
    margin-left: auto;
    font: 11.5px var(--mono);
    color: var(--faint);
  }
  .tag {
    font-size: 11px;
    color: var(--yellow);
    border: 1px solid color-mix(in srgb, var(--yellow) 40%, transparent);
    border-radius: 4px;
    padding: 0 5px;
  }
  .progress {
    height: 3px;
    border-radius: 2px;
    background: var(--panel-2);
    overflow: hidden;
    margin-bottom: 14px;
  }
  .progress i {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 0.2s;
  }
  .progress i.done {
    background: var(--line);
  }
  section {
    margin-bottom: 16px;
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 0 4px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    letter-spacing: 0.01em;
  }
  h3 span {
    font: 11px var(--mono);
    color: var(--faint);
    font-weight: 400;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--line-soft);
    border-radius: 8px;
    overflow: hidden;
    background: var(--panel);
  }
  li + li {
    border-top: 1px solid var(--line-soft);
  }
  .hit {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 12px;
    cursor: pointer;
    font-size: 13px;
  }
  .hit:hover {
    background: var(--row-hover);
  }
  .hit:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .hit:active {
    background: var(--sel);
  }
  .ico {
    display: grid;
    color: var(--muted);
  }
  .k-table,
  .k-partitioned {
    color: var(--teal);
  }
  .k-view,
  .k-matview {
    color: #8f9cff;
  }
  .k-function,
  .k-procedure {
    color: var(--yellow);
  }
  .k-trigger,
  .k-sequence {
    color: #e7a6ff;
  }
  .k-event {
    color: var(--teal);
  }
  .k-extension {
    color: var(--green);
  }
  .nm {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: 12.5px;
    color: var(--ink-2);
  }
  .nm b {
    color: var(--ink);
    font-weight: 600;
    background: color-mix(in srgb, var(--accent) 22%, transparent);
    border-radius: 3px;
  }
  .owner {
    color: var(--faint);
  }
  .det {
    color: var(--faint);
    font-family: var(--font);
    font-size: 12px;
    margin-left: 4px;
  }
  .kind {
    font-size: 11.5px;
    color: var(--faint);
  }
  .tables .nm {
    font-family: var(--font);
    font-size: 13.5px;
    color: var(--ink);
  }
  .cols {
    font-size: 11.5px;
    color: var(--faint);
  }
  .n {
    min-width: 92px;
    text-align: right;
    font: 600 13px var(--mono);
    color: var(--accent-ink, var(--accent));
  }
  .n small {
    font: 11px var(--font);
    color: var(--muted);
  }
  .go {
    color: var(--faint);
    display: grid;
  }
  .hit:hover .go {
    color: var(--ink-2);
  }
  .msg {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    border-radius: 8px;
    font-size: 13px;
  }
  .msg.err {
    color: var(--red);
    background: color-mix(in srgb, var(--red) 10%, transparent);
  }
  .msg.small {
    font-size: 12px;
    padding: 6px 10px;
    margin-bottom: 8px;
  }
  .quiet {
    margin-top: 14px;
  }
  .quiet .line {
    margin: 2px 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .quiet .line b {
    color: var(--ink-2);
    font-weight: 500;
  }
  .fold {
    all: unset;
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
  }
  .fold:hover {
    color: var(--ink);
  }
  .fold:focus-visible {
    outline: 2px solid var(--accent);
    border-radius: 4px;
  }
  .chev {
    display: grid;
    transition: transform 0.15s;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .names {
    margin: 6px 0 0 18px;
    font: 12px var(--mono);
    color: var(--faint);
    line-height: 1.7;
  }
  .more {
    font-size: 12.5px;
    color: var(--muted);
  }
  @media (prefers-reduced-motion: reduce) {
    .progress i,
    .chev {
      transition: none;
    }
  }
</style>
