<script lang="ts">
  import { app, type CompareTab } from '../lib/state.svelte';
  import { rpc } from '../lib/api';
  import type { SchemaDiff } from '../lib/generated/SchemaDiff';
  import type { DataDiff } from '../lib/generated/DataDiff';
  import type { DiffStatus } from '../lib/generated/DiffStatus';
  import Icon from './Icon.svelte';

  let { tab }: { tab: CompareTab } = $props();

  const src = $derived(app.conn(tab.connId));
  const dst = $derived(app.conn(tab.targetId));

  // Schemas of both sides, connecting where needed.
  function ensure(id: string) {
    if (!id || app.schemas[id]) return;
    void app.ensureConnected(id).then((ok) => {
      if (ok) void app.loadSchemas(id);
    });
  }
  $effect(() => ensure(tab.connId));
  $effect(() => ensure(tab.targetId));
  const userSchemas = (id: string) => (app.schemas[id] ?? []).filter((s) => !s.system);
  $effect(() => {
    if (!tab.targetSchema && app.schemas[tab.targetId]) {
      const list = userSchemas(tab.targetId);
      tab.targetSchema = list.find((s) => s.name === tab.sourceSchema)?.name ?? app.sqlSchema({ connId: tab.targetId }) ?? list[0]?.name ?? '';
    }
  });
  // Tables to pick for the rows comparison.
  $effect(() => {
    if (tab.sourceSchema && app.servers[tab.connId]) void app.loadObjects(tab.connId, tab.sourceSchema);
  });
  const tables = $derived.by(() => {
    const v = app.objects[`${tab.connId}|${tab.sourceSchema}`];
    return Array.isArray(v) ? v.filter((o) => o.kind === 'table' || o.kind === 'partitioned').map((o) => o.name) : [];
  });

  function swap() {
    [tab.connId, tab.targetId] = [tab.targetId, tab.connId];
    [tab.sourceSchema, tab.targetSchema] = [tab.targetSchema, tab.sourceSchema];
    schema = null;
    data = null;
  }

  // ------------------------------------------------------------ running

  let busy = $state(false);
  let error = $state<string | null>(null);
  let schema = $state<SchemaDiff | null>(null);
  let data = $state<DataDiff | null>(null);
  let open = $state<Record<string, boolean>>({});
  let showSame = $state(false);
  const ready = $derived(!!tab.sourceSchema && !!tab.targetSchema && (tab.mode === 'schema' || !!tab.table));
  const sameSide = $derived(tab.connId === tab.targetId && tab.sourceSchema === tab.targetSchema);

  async function run() {
    busy = true;
    error = null;
    try {
      for (const id of [tab.connId, tab.targetId]) if (!(await app.ensureConnected(id))) throw new Error('Conecte as duas conexões primeiro.');
      const arg = { sourceId: tab.connId, sourceSchema: tab.sourceSchema, targetId: tab.targetId, targetSchema: tab.targetSchema, table: tab.table || null, filter: tab.filter.trim() || null };
      if (tab.mode === 'schema') {
        schema = await rpc('compareSchemas', arg);
        open = Object.fromEntries(schema.tables.filter((t) => t.status === 'changed').slice(0, 3).map((t) => [t.name, true]));
      } else {
        data = await rpc('compareData', arg);
      }
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      busy = false;
    }
  }

  const LABEL: Record<DiffStatus, string> = { changed: 'Diferente', onlySource: 'Só na origem', onlyTarget: 'Só no destino', same: 'Igual' };
  const counts = $derived.by(() => {
    const c: Record<DiffStatus, number> = { changed: 0, onlySource: 0, onlyTarget: 0, same: 0 };
    for (const t of schema?.tables ?? []) c[t.status]++;
    return c;
  });
  const listed = $derived((schema?.tables ?? []).filter((t) => showSame || t.status !== 'same'));

  /** The schema script, with table drops left as comments to uncomment on purpose. */
  function schemaScript() {
    const out: string[] = [`-- Deixa ${tab.targetSchema} em ${dst?.name ?? ''} igual a ${tab.sourceSchema} em ${src?.name ?? ''}.`, '-- Leia antes de rodar. Tabelas que só existem no destino ficam comentadas.', ''];
    for (const t of schema?.tables ?? []) {
      if (!t.statements.length) continue;
      out.push(`-- ${t.name}: ${LABEL[t.status].toLowerCase()}`);
      for (const s of t.statements) out.push(t.status === 'onlyTarget' ? `-- ${s};` : `${s};`);
      out.push('');
    }
    return out.join('\n');
  }
  function openScript(text: string) {
    app.newSqlTab(tab.targetId, text, tab.targetSchema);
  }
  const hasSql = $derived((schema?.tables ?? []).some((t) => t.statements.length && t.status !== 'onlyTarget'));

  function cellText(v: unknown) {
    if (v === null || v === undefined) return 'NULL';
    return typeof v === 'object' ? JSON.stringify(v) : String(v);
  }
  function fmt(n: number) {
    return n.toLocaleString('pt-BR');
  }
</script>

<div class="cmp">
  <header class="head">
    <div class="title">
      <span class="ic"><Icon name="compare" size={18} /></span>
      <div>
        <h2>Comparar</h2>
        <p>{tab.mode === 'schema' ? 'Tabelas, colunas, chaves e índices de dois esquemas' : 'As linhas de uma tabela em dois lugares, pela chave primária'}</p>
      </div>
    </div>
    <div class="seg" role="radiogroup" aria-label="O que comparar">
      <button role="radio" aria-checked={tab.mode === 'schema'} class:on={tab.mode === 'schema'} onclick={() => (tab.mode = 'schema')}>Estrutura</button>
      <button role="radio" aria-checked={tab.mode === 'data'} class:on={tab.mode === 'data'} onclick={() => (tab.mode = 'data')}>Dados</button>
    </div>
  </header>

  <div class="pick">
    <div class="side">
      <span class="lab">Origem <small>como deve ficar</small></span>
      <div class="row">
        <select class="input" bind:value={tab.connId} onchange={() => { tab.sourceSchema = ''; schema = null; data = null; }} aria-label="Conexão de origem">
          {#each app.connections as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
        </select>
        <select class="input" bind:value={tab.sourceSchema} aria-label="Esquema de origem">
          {#each userSchemas(tab.connId) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
        </select>
      </div>
    </div>
    <button class="btn icon swap" title="Trocar origem e destino" aria-label="Trocar origem e destino" onclick={swap}><Icon name="swap" size={16} /></button>
    <div class="side">
      <span class="lab">Destino <small>o que vai mudar</small></span>
      <div class="row">
        <select class="input" bind:value={tab.targetId} onchange={() => { tab.targetSchema = ''; schema = null; data = null; }} aria-label="Conexão de destino">
          {#each app.connections as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
        </select>
        <select class="input" bind:value={tab.targetSchema} aria-label="Esquema de destino">
          {#each userSchemas(tab.targetId) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
        </select>
      </div>
    </div>
  </div>

  <div class="go">
    {#if tab.mode === 'data'}
      <label class="tbl"><span>Tabela</span>
        <select class="input" bind:value={tab.table}>
          <option value="" disabled>Escolha…</option>
          {#each tables as t (t)}<option value={t}>{t}</option>{/each}
        </select>
      </label>
      <label class="flt"><span>Filtro <span class="mono">WHERE</span></span>
        <input class="input mono" bind:value={tab.filter} placeholder="opcional, ex.: criado_em >= '2026-01-01'" spellcheck="false" onkeydown={(e) => e.key === 'Enter' && ready && run()} />
      </label>
    {/if}
    <button class="btn primary" disabled={!ready || busy} onclick={run}>
      {#if busy}<span class="spin"></span>Comparando…{:else}<Icon name="compare" size={14} />Comparar{/if}
    </button>
    {#if sameSide}<span class="warn"><Icon name="warn" size={12} />Origem e destino são o mesmo lugar.</span>{/if}
  </div>

  <div class="out scroll-thin">
    {#if error}
      <p class="err"><Icon name="warn" size={14} />{error}</p>
    {/if}

    {#if tab.mode === 'schema' && schema}
      <div class="sum">
        <span class="chip changed"><b>{counts.changed}</b> diferentes</span>
        <span class="chip onlySource"><b>{counts.onlySource}</b> só na origem</span>
        <span class="chip onlyTarget"><b>{counts.onlyTarget}</b> só no destino</span>
        <button class="chip same" class:on={showSame} onclick={() => (showSame = !showSame)} aria-pressed={showSame}><b>{counts.same}</b> iguais</button>
        <span class="grow"></span>
        {#if hasSql}<button class="btn sm" onclick={() => openScript(schemaScript())}><Icon name="sql" size={13} />Abrir SQL no editor</button>{/if}
      </div>
      {#each schema.notes as n (n)}<p class="note"><Icon name="info" size={12} />{n}</p>{/each}
      {#if listed.length === 0}
        <div class="same-all"><Icon name="check" size={20} /><p>As tabelas dos dois esquemas são iguais.</p></div>
      {/if}
      <ul class="tables">
        {#each listed as t (t.name)}
          <li class="st-{t.status}">
            <button class="trow" onclick={() => (open[t.name] = !open[t.name])} aria-expanded={!!open[t.name]}>
              <span class="chev" class:open={open[t.name]}><Icon name="chevron" size={12} /></span>
              <span class="dot"></span>
              <span class="tname mono">{t.name}</span>
              <span class="badge">{LABEL[t.status]}</span>
              {#if t.status === 'changed'}<span class="n">{t.changes.length} {t.changes.length === 1 ? 'diferença' : 'diferenças'}</span>{/if}
            </button>
            {#if open[t.name]}
              <div class="detail">
                {#if t.status === 'changed'}
                  <ul class="changes">{#each t.changes as c (c)}<li>{c}</li>{/each}</ul>
                {:else}
                  <p class="muted">{t.changes.join(' ')}</p>
                {/if}
                {#if t.statements.length}
                  <pre class="sql scroll-thin">{t.statements.map((s) => (t.status === 'onlyTarget' ? `-- ${s};` : `${s};`)).join('\n')}</pre>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {:else if tab.mode === 'data' && data}
      <div class="nums">
        <div class="num onlySource"><b>{fmt(data.onlySource)}</b><span>só na origem</span></div>
        <div class="num onlyTarget"><b>{fmt(data.onlyTarget)}</b><span>só no destino</span></div>
        <div class="num changed"><b>{fmt(data.changed)}</b><span>diferentes</span></div>
        <div class="num same"><b>{fmt(data.same)}</b><span>iguais</span></div>
      </div>
      <p class="note"><Icon name="info" size={12} />
        {fmt(data.sourceRows)} linhas na origem e {fmt(data.targetRows)} no destino, ligadas por {data.key.join(', ')}.
        {#if data.skippedColumns.length}Fora da comparação: {data.skippedColumns.join(', ')}.{/if}
      </p>
      {#if data.script}
        <div class="sum">
          <span class="grow"></span>
          {#if data.scriptTruncated}<span class="warn"><Icon name="warn" size={12} />O SQL traz só os primeiros 20 mil comandos.</span>{/if}
          <button class="btn sm" onclick={() => openScript(`-- Deixa ${data!.table} em ${dst?.name ?? ''} igual à origem. Leia antes de rodar.\n${data!.script}`)}><Icon name="sql" size={13} />Abrir SQL de sincronização no editor</button>
        </div>
      {/if}
      {#if data.samples.length}
        <div class="samples scroll-thin">
          <table>
            <thead>
              <tr>
                <th></th>
                {#each data.columns as c (c)}<th class:key={data.key.includes(c)}>{c}</th>{/each}
              </tr>
            </thead>
            <tbody>
              {#each data.samples as r, i (i)}
                {@const row = r.source ?? r.target ?? []}
                <tr class="st-{r.status}">
                  <td class="kind"><span class="dot"></span>{r.status === 'changed' ? 'diferente' : r.status === 'onlySource' ? 'só na origem' : 'só no destino'}</td>
                  {#each data.columns as c, j (c)}
                    {@const changed = r.columns.includes(c)}
                    <td class:diff={changed} class:null={row[j] === null}>
                      {#if changed}
                        <span class="new">{cellText(r.source?.[j])}</span><span class="old">{cellText(r.target?.[j])}</span>
                      {:else}
                        {cellText(row[j])}
                      {/if}
                    </td>
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
        {#if data.samples.length < data.onlySource + data.onlyTarget + data.changed}<p class="muted more">Mostrando as primeiras {data.samples.length} diferenças.</p>{/if}
      {:else}
        <div class="same-all"><Icon name="check" size={20} /><p>As linhas são iguais nos dois lugares.</p></div>
      {/if}
    {:else if !busy}
      <div class="hint">
        <Icon name="compare" size={22} />
        <p>{tab.mode === 'schema' ? 'Escolha os dois esquemas e compare. O SQL que deixa o destino igual à origem abre no editor para você ler antes de rodar.' : 'Escolha a tabela. As linhas são casadas pela chave primária; o SQL de sincronização abre no editor, sem rodar sozinho.'}</p>
      </div>
    {/if}
  </div>
</div>

<style>
  .cmp {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 16px 22px 12px;
  }
  .title {
    display: flex;
    gap: 12px;
    align-items: center;
  }
  .ic {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 10px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h2 {
    margin: 0 0 2px;
    font: 600 17px var(--display, var(--font));
  }
  .head p {
    margin: 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .seg {
    display: flex;
    padding: 2px;
    border-radius: 8px;
    background: var(--panel-2);
    border: 1px solid var(--line-soft);
  }
  .seg button {
    all: unset;
    padding: 5px 14px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
  }
  .seg button.on {
    background: var(--panel-3);
    color: var(--ink);
  }
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .pick {
    display: grid;
    grid-template-columns: 1fr auto 1fr;
    gap: 12px;
    align-items: end;
    padding: 4px 22px 12px;
  }
  .side {
    display: grid;
    gap: 6px;
    min-width: 0;
  }
  .lab {
    font-size: 12.5px;
    color: var(--ink-2);
    font-weight: 600;
  }
  .lab small {
    font-weight: 400;
    color: var(--faint);
    margin-left: 4px;
  }
  .row {
    display: grid;
    grid-template-columns: 1.3fr 1fr;
    gap: 6px;
  }
  .swap {
    margin-bottom: 1px;
  }
  .go {
    display: flex;
    align-items: end;
    gap: 10px;
    padding: 0 22px 14px;
    border-bottom: 1px solid var(--line);
    flex-wrap: wrap;
  }
  .go label {
    display: grid;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .tbl {
    min-width: 200px;
  }
  .flt {
    flex: 1;
    min-width: 240px;
  }
  .flt .mono {
    font-size: 11px;
    color: var(--faint);
  }
  .warn {
    display: inline-flex;
    gap: 5px;
    align-items: center;
    font-size: 12px;
    color: var(--yellow);
    align-self: center;
  }
  .out {
    flex: 1;
    overflow: auto;
    padding: 16px 22px 24px;
  }
  .err {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 10px 12px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--red) 12%, transparent);
    color: var(--red);
    font-size: 13px;
    margin: 0 0 12px;
  }
  .sum {
    display: flex;
    gap: 8px;
    align-items: center;
    margin-bottom: 10px;
    flex-wrap: wrap;
  }
  .grow {
    flex: 1;
  }
  .chip {
    all: unset;
    display: inline-flex;
    gap: 6px;
    align-items: baseline;
    padding: 4px 10px;
    border-radius: 999px;
    border: 1px solid var(--line);
    font-size: 12.5px;
    color: var(--muted);
  }
  .chip b {
    color: var(--ink);
    font-weight: 600;
  }
  button.chip {
    cursor: pointer;
  }
  button.chip.on,
  button.chip:hover {
    border-color: var(--accent);
  }
  button.chip:focus-visible {
    outline: 2px solid var(--accent);
  }
  .chip.changed b,
  .num.changed b {
    color: var(--yellow);
  }
  .chip.onlySource b,
  .num.onlySource b {
    color: var(--green);
  }
  .chip.onlyTarget b,
  .num.onlyTarget b {
    color: var(--red);
  }
  .note {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    margin: 0 0 8px;
    font-size: 12px;
    color: var(--faint);
    line-height: 1.45;
  }
  .note :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .tables {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 10px;
    overflow: hidden;
  }
  .tables > li + li {
    border-top: 1px solid var(--line-soft);
  }
  .trow {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 9px 12px;
    cursor: pointer;
    font-size: 13px;
  }
  .trow:hover {
    background: var(--row-hover);
  }
  .trow:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .chev {
    display: grid;
    color: var(--faint);
    transition: transform 0.15s;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    flex: none;
    background: var(--faint);
  }
  .st-changed .dot {
    background: var(--yellow);
  }
  .st-onlySource .dot {
    background: var(--green);
  }
  .st-onlyTarget .dot {
    background: var(--red);
  }
  .tname {
    color: var(--ink);
  }
  .badge {
    font-size: 11px;
    color: var(--muted);
    border: 1px solid var(--line);
    border-radius: 5px;
    padding: 1px 6px;
  }
  .n {
    margin-left: auto;
    font-size: 12px;
    color: var(--faint);
  }
  .detail {
    padding: 0 14px 12px 50px;
  }
  .changes {
    margin: 0 0 10px;
    padding-left: 16px;
    font-size: 12.5px;
    color: var(--ink-2);
    line-height: 1.6;
  }
  .sql {
    margin: 0;
    padding: 9px 11px;
    border-radius: 8px;
    background: var(--bg);
    border: 1px solid var(--line-soft);
    font: 12px/1.5 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
    max-height: 220px;
    overflow: auto;
  }
  .muted {
    color: var(--faint);
    font-size: 12.5px;
    margin: 0 0 8px;
  }
  .nums {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 10px;
    margin-bottom: 12px;
  }
  .num {
    padding: 12px 14px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--panel);
    display: grid;
    gap: 2px;
  }
  .num b {
    font: 600 22px var(--display, var(--font));
    color: var(--ink);
    font-variant-numeric: tabular-nums;
  }
  .num span {
    font-size: 12px;
    color: var(--muted);
  }
  .samples {
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 10px;
    max-height: 60vh;
  }
  table {
    border-collapse: collapse;
    font: 12px var(--mono);
    width: max-content;
    min-width: 100%;
  }
  th,
  td {
    padding: 6px 10px;
    border-bottom: 1px solid var(--line-soft);
    text-align: left;
    white-space: nowrap;
    max-width: 280px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  th {
    position: sticky;
    top: 0;
    background: var(--panel-2);
    color: var(--muted);
    font-weight: 500;
  }
  th.key {
    color: var(--yellow);
  }
  td.kind {
    font: 11.5px var(--font);
    color: var(--muted);
    display: flex;
    gap: 6px;
    align-items: center;
  }
  td.null {
    color: var(--faint);
  }
  td.diff {
    background: color-mix(in srgb, var(--yellow) 9%, transparent);
  }
  td.diff .new {
    color: var(--ink);
  }
  td.diff .old {
    margin-left: 8px;
    color: var(--red);
    text-decoration: line-through;
    opacity: 0.85;
  }
  tr.st-onlySource td {
    color: var(--green);
  }
  tr.st-onlyTarget td {
    color: var(--red);
  }
  .more {
    margin-top: 8px;
  }
  .hint,
  .same-all {
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: 48px 20px;
    text-align: center;
    color: var(--faint);
  }
  .same-all {
    color: var(--green);
  }
  .hint p,
  .same-all p {
    margin: 0;
    max-width: 460px;
    color: var(--muted);
    font-size: 13px;
    line-height: 1.5;
  }
  @media (prefers-reduced-motion: reduce) {
    .chev {
      transition: none;
    }
  }
</style>
