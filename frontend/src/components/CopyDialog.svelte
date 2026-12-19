<script lang="ts">
  import { app } from '../lib/state.svelte';
  import { rpc } from '../lib/api';
  import type { CopyTableResult } from '../lib/generated/CopyTableResult';
  import type { CopyMode } from '../lib/generated/CopyMode';
  import Icon from './Icon.svelte';

  let { connId, schema, tables }: { connId: string; schema: string; tables: string[] } = $props();

  const DATA_KINDS = ['table', 'partitioned', 'view', 'matview', 'foreign'];
  const source = $derived(app.conn(connId));
  const all = $derived.by(() => {
    const o = app.objects[`${connId}|${schema}`];
    return Array.isArray(o) ? o.filter((x) => DATA_KINDS.includes(x.kind)) : [];
  });

  // svelte-ignore state_referenced_locally
  let picked = $state<Record<string, boolean>>(Object.fromEntries(tables.map((t) => [t, true])));
  let filter = $state('');
  const shown = $derived(all.filter((o) => !filter || o.name.toLowerCase().includes(filter.toLowerCase())));
  const chosen = $derived(all.filter((o) => picked[o.name]).map((o) => o.name));

  const targets = $derived(app.connections.filter((c) => !c.readOnly));
  let targetId = $state<string>('');
  let targetSchema = $state<string>('');
  let mode = $state<CopyMode>('create');
  let connecting = $state(false);

  let preview = $state<CopyTableResult[] | null>(null);
  let showSql = $state(false);
  let running = $state(false);
  let results = $state<CopyTableResult[] | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    void app.loadObjects(connId, schema);
  });

  const targetSchemas = $derived((app.schemas[targetId] ?? []).filter((s) => !s.system));

  async function chooseTarget(id: string) {
    targetId = id;
    targetSchema = '';
    preview = null;
    results = null;
    error = null;
    if (!id) return;
    connecting = true;
    try {
      if (!(await app.ensureConnected(id))) return;
      if (!app.schemas[id]) await app.loadSchemas(id);
      const list = (app.schemas[id] ?? []).filter((s) => !s.system);
      const info = app.servers[id];
      targetSchema =
        (list.find((s) => s.name === schema) ?? list.find((s) => s.name === info?.database) ?? list.find((s) => s.name === 'public') ?? list[0])?.name ??
        '';
    } finally {
      connecting = false;
    }
  }

  const same = $derived(targetId === connId && targetSchema === schema);
  const ready = $derived(!!targetId && !!targetSchema && chosen.length > 0 && !same);

  function arg(dryRun: boolean) {
    return { sourceId: connId, sourceSchema: schema, tables: chosen, targetId, targetSchema, mode, dryRun };
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    void JSON.stringify(chosen);
    void mode;
    void targetSchema;
    clearTimeout(timer);
    preview = null;
    if (!ready) return;
    timer = setTimeout(async () => {
      try {
        preview = await rpc('copyTables', arg(true));
      } catch (e) {
        error = String((e as Error).message ?? e);
      }
    }, 250);
  });

  const previewProblems = $derived((preview ?? []).filter((p) => p.result.error));
  const notes = $derived((preview ?? []).filter((p) => p.result.note && !p.result.error));

  async function run() {
    running = true;
    error = null;
    results = null;
    try {
      results = await rpc('copyTables', arg(false));
      const ok = results.filter((r) => !r.result.error);
      const rows = ok.reduce((n, r) => n + r.result.rows, 0);
      void app.loadObjects(targetId, targetSchema, true);
      for (const t of app.tabs) {
        if (t.kind === 'table' && t.connId === targetId && t.schema === targetSchema && ok.some((r) => r.table === t.name)) void app.refreshTable(t);
      }
      if (ok.length === results.length) {
        app.notify(`${ok.length === 1 ? '1 tabela copiada' : `${ok.length} tabelas copiadas`}, ${rows.toLocaleString('pt-BR')} linhas`, 'ok');
      }
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      running = false;
    }
  }

  function close() {
    app.dialog = null;
  }

  const MODES: { id: CopyMode; title: string; text: string }[] = [
    { id: 'create', title: 'Criar tabela', text: 'Cria a tabela no destino e copia as linhas' },
    { id: 'append', title: 'Adicionar linhas', text: 'A tabela já existe; as linhas dela ficam' },
    { id: 'replace', title: 'Substituir linhas', text: 'A tabela já existe; apaga as linhas dela antes' },
  ];
  const DRIVER: Record<string, string> = { postgres: 'PostgreSQL', mysql: 'MySQL', sqlite: 'SQLite', clickhouse: 'ClickHouse' };
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !running && close()} />

<div class="modal-backdrop" role="presentation" onclick={() => !running && close()}></div>
<div class="modal cp" role="dialog" aria-modal="true" aria-labelledby="cptitle" style:--w="900px">
  <header>
    <h2 id="cptitle"><Icon name="copy" size={16} /> Copiar tabelas</h2>
    <button class="btn icon ghost sm x" aria-label="Fechar" onclick={close} disabled={running}><Icon name="close" size={14} /></button>
  </header>

  {#if results}
    <div class="body scroll-thin">
      <ul class="results">
        {#each results as r (r.table)}
          <li class:bad={!!r.result.error}>
            <Icon name={r.result.error ? 'warn' : 'check'} size={14} />
            <span class="mono name">{r.table}</span>
            {#if r.result.error}
              <span class="msg">
                {r.result.error.message}
                {#if r.result.partial}<em>{r.result.rows.toLocaleString('pt-BR')} linhas ficaram gravadas.</em>{:else}<em>Nada foi gravado nessa tabela.</em>{/if}
              </span>
            {:else}
              <span class="msg">{r.result.rows.toLocaleString('pt-BR')} linhas{r.result.created ? ', tabela criada' : ''}</span>
            {/if}
          </li>
        {/each}
      </ul>
    </div>
    <footer>
      <span class="small muted">Em {app.conn(targetId)?.name} · {targetSchema}</span>
      <button class="btn primary" onclick={close}>Fechar</button>
    </footer>
  {:else}
    <div class="cols">
      <section class="src">
        <h3>De <span class="count">{source?.name} · {schema}</span></h3>
        <div class="search">
          <Icon name="search" size={13} />
          <input class="input" bind:value={filter} placeholder="Filtrar tabelas" spellcheck="false" />
        </div>
        <div class="list scroll-thin">
          {#each shown as o (o.name)}
            <label class="item">
              <input type="checkbox" bind:checked={picked[o.name]} />
              <Icon name={o.kind === 'view' || o.kind === 'matview' ? o.kind : 'table'} size={13} />
              <span class="mono">{o.name}</span>
              {#if o.rowEstimate != null}<span class="rows">{o.rowEstimate.toLocaleString('pt-BR')}</span>{/if}
            </label>
          {:else}
            <p class="muted small pad">{Array.isArray(app.objects[`${connId}|${schema}`]) ? 'Nenhuma tabela.' : 'Carregando…'}</p>
          {/each}
        </div>
        <div class="listfoot">
          <span>{chosen.length} {chosen.length === 1 ? 'escolhida' : 'escolhidas'}</span>
          <button class="btn ghost sm" onclick={() => shown.forEach((o) => (picked[o.name] = true))}>Todas</button>
          <button class="btn ghost sm" onclick={() => (picked = {})}>Nenhuma</button>
        </div>
      </section>

      <section class="dst">
        <h3>Para</h3>
        <div class="row2">
          <label>
            <span>Conexão</span>
            <select class="input" value={targetId} onchange={(e) => chooseTarget((e.target as HTMLSelectElement).value)}>
              <option value="">Escolha…</option>
              {#each targets as c (c.id)}
                <option value={c.id}>{c.name} · {DRIVER[c.driver] ?? c.driver}</option>
              {/each}
            </select>
          </label>
          <label>
            <span>Esquema</span>
            <select class="input" bind:value={targetSchema} disabled={!targetId || connecting}>
              {#if connecting}<option value="">Conectando…</option>{/if}
              {#each targetSchemas as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
            </select>
          </label>
        </div>

        <div class="modes" role="radiogroup" aria-label="Como copiar">
          {#each MODES as m (m.id)}
            <button class="mode" class:on={mode === m.id} role="radio" aria-checked={mode === m.id} onclick={() => (mode = m.id)}>
              <strong>{m.title}</strong><span>{m.text}</span>
            </button>
          {/each}
        </div>

        <p class="keep">
          <Icon name="info" size={13} />
          <span>Copia colunas, chave primária, índices simples e dados. Chaves estrangeiras, gatilhos e numeração automática ficam de fora.</span>
        </p>

        {#if same}
          <p class="warn"><Icon name="warn" size={13} />Escolha um destino diferente da origem.</p>
        {:else if previewProblems.length}
          {#each previewProblems as p (p.table)}
            <p class="warn"><Icon name="warn" size={13} /><span><b class="mono">{p.table}</b>: {p.result.error?.message}</span></p>
          {/each}
        {/if}
        {#each notes as p (p.table)}
          <p class="note"><b class="mono">{p.table}</b>: {p.result.note}</p>
        {/each}
        {#if error}<p class="warn"><Icon name="warn" size={13} />{error}</p>{/if}

        {#if preview && preview.length}
          <button class="btn ghost sm sqlbtn" onclick={() => (showSql = !showSql)}>
            <Icon name="sql" size={13} />{showSql ? 'Esconder o SQL' : 'Ver o SQL'}
          </button>
          {#if showSql}
            <pre class="sql scroll-thin">{preview.map((p) => `-- ${p.table}\n${p.result.statements.join(';\n')};`).join('\n\n')}</pre>
          {/if}
        {/if}
      </section>
    </div>

    <footer>
      <span class="small muted">
        {#if app.conn(targetId)?.driver === 'clickhouse'}O ClickHouse não desfaz: se der erro no meio, as linhas anteriores ficam.{:else}Cada tabela vai numa transação.{/if}
      </span>
      <button class="btn ghost" onclick={close} disabled={running}>Cancelar</button>
      <button
        class="btn"
        disabled={!ready || running}
        title="Guarda esta cópia para rodar de novo em Tarefas"
        onclick={() => {
          const draft = {
            id: '',
            name: `Copiar para ${app.conn(targetId)?.name ?? 'outra conexão'}`,
            job: { export: null, backup: null, copy: { sourceId: connId, sourceSchema: schema, tables: [...chosen], targetId, targetSchema, mode: mode === 'create' ? ('replace' as CopyMode) : mode, dryRun: false } },
            folder: '',
            fileName: '',
            everyMinutes: null,
            runs: [],
          };
          close();
          app.openTasks(draft);
        }}><Icon name="event" size={13} />Salvar como tarefa</button>
      <button class="btn primary" onclick={run} disabled={!ready || running || previewProblems.length > 0}>
        {#if running}<span class="spin"></span>Copiando…{:else}<Icon name="copy" size={13} />Copiar {chosen.length === 1 ? '1 tabela' : `${chosen.length} tabelas`}{/if}
      </button>
    </footer>
  {/if}
</div>

<style>
  .cp {
    padding: 0;
    max-height: calc(100vh - 48px);
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 16px 20px 12px;
    border-bottom: 1px solid var(--line-soft);
  }
  header h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
  }
  .x {
    margin-left: auto;
  }
  .cols {
    display: grid;
    grid-template-columns: 300px 1fr;
    min-height: 0;
  }
  section {
    padding: 14px 20px;
    min-width: 0;
  }
  .src {
    border-right: 1px solid var(--line-soft);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  h3 {
    margin: 0 0 8px;
    font: 600 11.5px var(--display);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .src h3 {
    margin: 0;
  }
  .count {
    margin-left: 6px;
    font-weight: 500;
    letter-spacing: 0;
    text-transform: none;
    color: var(--ink-2);
  }
  .search {
    position: relative;
  }
  .search :global(svg) {
    position: absolute;
    left: 9px;
    top: 50%;
    transform: translateY(-50%);
    color: var(--faint);
  }
  .search .input {
    width: 100%;
    padding-left: 28px;
  }
  .list {
    height: 300px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 9px;
    padding: 4px;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 5px 7px;
    border-radius: 6px;
    font-size: 13px;
    color: var(--ink);
    cursor: pointer;
  }
  .item:hover {
    background: var(--row-hover);
  }
  .item :global(svg) {
    color: var(--muted);
    flex: none;
  }
  .item .mono {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rows {
    margin-left: auto;
    font-size: 11.5px;
    color: var(--faint);
    font-variant-numeric: tabular-nums;
  }
  .listfoot {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .listfoot span {
    margin-right: auto;
  }
  .row2 {
    display: grid;
    grid-template-columns: 1.3fr 1fr;
    gap: 12px;
  }
  .row2 label {
    display: grid;
    gap: 4px;
  }
  .row2 label > span {
    font-size: 12px;
    color: var(--muted);
  }
  .modes {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
    margin: 14px 0 10px;
  }
  .mode {
    display: grid;
    align-content: start;
    gap: 3px;
    text-align: left;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--panel-2);
    color: var(--ink-2);
    font: inherit;
    cursor: pointer;
    transition: border-color 0.12s, background 0.12s;
  }
  .mode:hover {
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line));
  }
  .mode strong {
    color: var(--ink);
    font-size: 13.5px;
  }
  .mode span {
    font-size: 12px;
    color: var(--muted);
    line-height: 1.35;
  }
  .mode.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .mode:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .keep,
  .warn,
  .note {
    display: flex;
    gap: 7px;
    align-items: flex-start;
    margin: 0 0 8px;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--ink-2);
  }
  .keep :global(svg) {
    color: var(--teal);
    flex: none;
    margin-top: 2px;
  }
  .warn {
    color: var(--red);
  }
  .warn :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .note {
    display: block;
    color: var(--muted);
  }
  .sqlbtn {
    margin-top: 4px;
  }
  pre.sql {
    max-height: 200px;
    overflow: auto;
    margin-top: 8px;
  }
  .body {
    padding: 14px 20px;
    overflow: auto;
  }
  .results {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--line);
    border-radius: 9px;
  }
  .results li {
    display: grid;
    grid-template-columns: 16px minmax(120px, 220px) 1fr;
    gap: 10px;
    align-items: baseline;
    padding: 9px 12px;
    font-size: 13px;
    color: var(--ink);
  }
  .results li + li {
    border-top: 1px solid var(--line-soft);
  }
  .results li :global(svg) {
    color: var(--green);
    align-self: center;
  }
  .results li.bad :global(svg) {
    color: var(--red);
  }
  .results .name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .results .msg {
    color: var(--ink-2);
    word-break: break-word;
  }
  .results em {
    display: block;
    color: var(--muted);
    font-style: normal;
    margin-top: 2px;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 20px 16px;
    border-top: 1px solid var(--line-soft);
  }
  footer .small {
    margin-right: auto;
  }
  .small {
    font-size: 12.5px;
  }
  .muted {
    color: var(--muted);
  }
  .pad {
    padding: 8px;
    margin: 0;
  }
  .spin {
    width: 12px;
    height: 12px;
    border: 2px solid currentColor;
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (max-width: 760px) {
    .cols {
      grid-template-columns: 1fr;
    }
    .src {
      border-right: 0;
      border-bottom: 1px solid var(--line-soft);
    }
    .modes {
      grid-template-columns: 1fr;
    }
  }
</style>
