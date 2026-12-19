<script lang="ts">
  import { app, type SessionsTab } from '../lib/state.svelte';
  import { rpc, dumpToFile, openSqlFile, type DumpResult } from '../lib/api';
  import type { Dialect } from '../lib/generated/Dialect';
  import Icon from './Icon.svelte';

  let { tab }: { tab: SessionsTab } = $props();

  const conn = $derived(app.conn(tab.connId));
  const dialect = $derived((conn?.driver ?? 'postgres') as Dialect);
  const readOnly = $derived(!!conn?.readOnly);

  // ------------------------------------------------------------ backup

  const schemas = $derived((app.schemas[tab.connId] ?? []).filter((s) => !s.system));
  let schema = $state<string>('');
  $effect(() => {
    if (!app.schemas[tab.connId]) void app.ensureConnected(tab.connId).then(() => app.loadSchemas(tab.connId));
  });
  $effect(() => {
    if (schema || !schemas.length) return;
    const want = tab.schema ?? app.servers[tab.connId]?.database;
    schema = schemas.find((s) => s.name === want)?.name ?? schemas.find((s) => s.name === 'public')?.name ?? schemas[0].name;
  });
  $effect(() => {
    if (schema) void app.loadObjects(tab.connId, schema);
  });
  const objects = $derived.by(() => {
    const v = app.objects[`${tab.connId}|${schema}`];
    return Array.isArray(v) ? v : null;
  });
  const TABLES = ['table', 'partitioned'];
  const tables = $derived((objects ?? []).filter((o) => TABLES.includes(o.kind)));
  const code = $derived((objects ?? []).filter((o) => !TABLES.includes(o.kind) && o.kind !== 'system'));

  let all = $state(true);
  let picked = $state<string[]>([]);
  let structure = $state(true);
  let data = $state(true);
  let drop = $state(false);
  let withCode = $state(true);
  let tableFilter = $state('');
  let saving = $state(false);
  let saved = $state<DumpResult | null>(null);
  let saveError = $state<string | null>(null);

  const listed = $derived(tables.filter((t) => !tableFilter.trim() || t.name.toLowerCase().includes(tableFilter.trim().toLowerCase())));
  const KIND: Record<string, [string, string]> = {
    view: ['view', 'views'],
    matview: ['view materializada', 'views materializadas'],
    function: ['função', 'funções'],
    procedure: ['procedimento', 'procedimentos'],
    sequence: ['sequência', 'sequências'],
    trigger: ['trigger', 'triggers'],
    dictionary: ['dicionário', 'dicionários'],
    foreign: ['tabela estrangeira', 'tabelas estrangeiras'],
  };
  const codeSummary = $derived.by(() => {
    const m = new Map<string, number>();
    for (const o of code) m.set(o.kind, (m.get(o.kind) ?? 0) + 1);
    return [...m].map(([k, n]) => `${n} ${KIND[k]?.[n === 1 ? 0 : 1] ?? k}`).join(', ');
  });

  function stamp() {
    const d = new Date();
    const p = (n: number) => String(n).padStart(2, '0');
    return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}-${p(d.getHours())}${p(d.getMinutes())}`;
  }

  async function save() {
    if (!schema) return;
    saving = true;
    saved = null;
    saveError = null;
    try {
      await app.ensureConnected(tab.connId);
      const r = await dumpToFile(
        { id: tab.connId, schema, tables: all ? [] : picked, structure, data, drop, code: withCode },
        `${(conn?.name ?? 'banco').replace(/[^\p{L}\p{N}_-]+/gu, '-')}-${schema}-${stamp()}.sql`,
      );
      if (r) {
        saved = r;
        app.notify(`Backup de ${schema} salvo.`, 'ok');
      }
    } catch (e) {
      saveError = String((e as Error).message ?? e);
    } finally {
      saving = false;
    }
  }
  const nf = new Intl.NumberFormat('pt-BR');

  // ------------------------------------------------------------ restore

  interface Loaded {
    name: string;
    text: string;
    statements: { start: number; end: number }[];
    drops: number;
  }
  let file = $state<Loaded | null>(null);
  let reading = $state(false);
  let asOne = $state(true);
  let keepGoing = $state(false);
  let target = $state('');
  let run = $state<{ done: number; failed: { at: number; sql: string; error: string }[]; state: 'running' | 'stopping' | 'ok' | 'failed' | 'stopped' | 'undone'; ms: number } | null>(null);
  let stopFlag = false;
  const canTx = $derived(dialect === 'postgres' || dialect === 'sqlite');

  async function pick() {
    const f = await openSqlFile();
    if (!f) return;
    reading = true;
    run = null;
    try {
      const statements = (await rpc('split', { sql: f.text, dialect })).map((s) => ({ start: s.start, end: s.end }));
      const drops = statements.filter((s) => /^\s*(?:--[^\n]*\n\s*)*DROP\s/i.test(f.text.slice(s.start, s.end))).length;
      file = { name: f.name, text: f.text, statements, drops };
      if (!target) target = app.servers[tab.connId]?.database ?? schema;
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    } finally {
      reading = false;
    }
  }

  function askRestore() {
    if (!file) return;
    const f = file;
    const where = dialect === 'mysql' && target ? `${conn?.name} · ${target}` : conn?.name;
    app.confirm({
      title: `Carregar ${f.name}?`,
      body:
        `Vão rodar ${nf.format(f.statements.length)} comandos em ${where}.` +
        (f.drops ? ` O arquivo apaga ${f.drops} ${f.drops === 1 ? 'objeto' : 'objetos'} antes de recriar: o que estiver lá com esses nomes some.` : '') +
        (asOne && canTx ? ' Se algum comando falhar, tudo é desfeito.' : keepGoing ? ' Comandos com erro são pulados.' : ' Para no primeiro erro; o que já rodou fica.'),
      buttons: [{ label: 'Carregar', tone: f.drops ? 'danger' : 'primary', action: () => void restore(f) }],
    });
  }

  async function restore(f: Loaded) {
    const session = `${tab.id}:restore`;
    const tx = asOne && canTx;
    stopFlag = false;
    const t0 = performance.now();
    run = { done: 0, failed: [], state: 'running', ms: 0 };
    let broke = false;
    try {
      await app.ensureConnected(tab.connId);
      // Sends the script in pieces so the page can show progress and stop between them.
      let i = 0;
      while (i < f.statements.length) {
        if (stopFlag) break;
        let j = i;
        let size = 0;
        while (j < f.statements.length && j - i < 200 && size < 400_000) {
          size += f.statements[j].end - f.statements[j].start;
          j++;
        }
        const start = f.statements[i].start;
        const sql = f.text.slice(start, f.statements[j - 1].end);
        const r = await rpc('query', {
          id: tab.connId,
          session,
          sql,
          mode: 'all',
          base: start,
          limit: 1,
          continueOnError: keepGoing && !tx,
          manualCommit: tx,
          schema: dialect === 'mysql' && target ? target : null,
        });
        let ran = 0;
        for (const rs of r.results) {
          ran++;
          if (rs.error) {
            run.failed.push({ at: i + ran, sql: rs.statement.slice(0, 400), error: rs.error.message });
            if (!(keepGoing && !tx)) broke = true;
          }
        }
        // A piece that stopped early on an error still counts the statements it ran.
        run.done = i + (broke ? ran : j - i);
        run.ms = performance.now() - t0;
        if (broke) break;
        i = j;
      }
      if (tx) {
        const commit = !broke && !stopFlag;
        await rpc('endTransaction', { id: tab.connId, session, commit });
        run.state = commit ? 'ok' : broke ? 'undone' : 'stopped';
        if (!commit) run.done = 0;
      } else {
        run.state = broke ? 'failed' : stopFlag ? 'stopped' : run.failed.length ? 'failed' : 'ok';
      }
      run.ms = performance.now() - t0;
      if (run.state === 'ok') app.notify(`${f.name} carregado.`, 'ok');
      void app.loadSchemas(tab.connId);
      // Tables the file made show up in the tree and in the save list without a manual refresh.
      for (const k of Object.keys(app.objects)) {
        if (k.startsWith(`${tab.connId}|`)) void app.loadObjects(tab.connId, k.slice(tab.connId.length + 1));
      }
    } catch (e) {
      run.state = 'failed';
      run.failed.push({ at: run.done + 1, sql: '', error: String((e as Error).message ?? e) });
      if (tx) await rpc('endTransaction', { id: tab.connId, session, commit: false }).catch(() => {});
    } finally {
      void rpc('closeSession', { id: tab.connId, session }).catch(() => {});
    }
  }
  function stop() {
    stopFlag = true;
    if (run) run.state = 'stopping';
    void rpc('cancel', { id: tab.connId, session: `${tab.id}:restore` }).catch(() => {});
  }
  const pct = $derived(run && file ? Math.round((run.done / Math.max(1, file.statements.length)) * 100) : 0);
  const preview = $derived(file ? file.text.split('\n').slice(0, 14).join('\n') : '');
  function secs(ms: number) {
    return ms < 1000 ? `${Math.round(ms)} ms` : `${(ms / 1000).toFixed(1).replace('.', ',')} s`;
  }
</script>

<div class="backup scroll-thin">
  <section class="card">
    <header>
      <span class="ic"><Icon name="save" size={16} /></span>
      <div>
        <h3>Salvar backup</h3>
        <p>Um arquivo .sql com a estrutura e os dados, que volta em qualquer {dialect === 'postgres' ? 'PostgreSQL' : dialect === 'mysql' ? 'MySQL' : dialect === 'clickhouse' ? 'ClickHouse' : 'SQLite'}.</p>
      </div>
    </header>

    <label class="f">
      {dialect === 'mysql' || dialect === 'clickhouse' ? 'Banco' : 'Esquema'}
      <select class="input" bind:value={schema} onchange={() => (picked = [])}>
        {#each schemas as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
      </select>
    </label>

    <div class="f">
      <div class="lab">
        <span>Tabelas</span>
        <div class="seg sm" role="radiogroup" aria-label="Quais tabelas">
          <button type="button" role="radio" aria-checked={all} class:on={all} onclick={() => (all = true)}>Todas ({tables.length})</button>
          <button type="button" role="radio" aria-checked={!all} class:on={!all} onclick={() => (all = false)}>Escolher{#if !all && picked.length} ({picked.length}){/if}</button>
        </div>
      </div>
      {#if !all}
        <div class="pickbox">
          <div class="ptools">
            <input class="input sm" placeholder="Filtrar…" bind:value={tableFilter} aria-label="Filtrar tabelas" />
            <button class="link" type="button" onclick={() => (picked = [...new Set([...picked, ...listed.map((t) => t.name)])])}>marcar</button>
            <button class="link" type="button" onclick={() => (picked = picked.filter((p) => !listed.some((t) => t.name === p)))}>desmarcar</button>
          </div>
          <div class="plist scroll-thin">
            {#each listed as t (t.name)}
              <label class="ck">
                <input type="checkbox" checked={picked.includes(t.name)} onchange={(e) => (picked = e.currentTarget.checked ? [...picked, t.name] : picked.filter((x) => x !== t.name))} />
                <Icon name={t.kind === 'partitioned' ? 'partitioned' : 'table'} size={13} /><span class="mono">{t.name}</span>
              </label>
            {:else}
              <p class="muted">{objects ? 'Nenhuma tabela.' : 'Carregando…'}</p>
            {/each}
          </div>
        </div>
      {/if}
    </div>

    <div class="opts">
      <label class="ck"><input type="checkbox" bind:checked={structure} />Estrutura <small>CREATE das tabelas, índices e chaves</small></label>
      <label class="ck"><input type="checkbox" bind:checked={data} />Dados <small>INSERT de todas as linhas, 200 por comando</small></label>
      <label class="ck"><input type="checkbox" bind:checked={withCode} disabled={!structure} />Views, funções e triggers {#if codeSummary}<small>{codeSummary}</small>{/if}</label>
      <label class="ck"><input type="checkbox" bind:checked={drop} disabled={!structure} />Começar apagando o que existir <small>DROP … IF EXISTS antes de cada CREATE, para carregar por cima</small></label>
    </div>

    <div class="go">
      <button
        class="btn"
        disabled={!schema || (!structure && !data) || (!all && picked.length === 0)}
        title="Guarda este backup para rodar de novo em Tarefas"
        onclick={() =>
          app.openTasks({
            id: '',
            name: `Backup de ${schema}`,
            job: { export: null, backup: { id: tab.connId, schema, tables: all ? [] : [...picked], structure, data, drop, code: withCode }, copy: null },
            folder: '',
            fileName: `${(conn?.name ?? 'banco').replace(/[^\p{L}\p{N}_-]+/gu, '-')}-${schema}-{data}.sql`,
            everyMinutes: null,
            runs: [],
          })}><Icon name="event" size={14} />Salvar como tarefa</button>
      <button class="btn primary" onclick={save} disabled={saving || !schema || (!structure && !data) || (!all && picked.length === 0)}>
        {#if saving}<span class="spin sm"></span>Salvando…{:else}<Icon name="download" size={14} />Salvar backup…{/if}
      </button>
      {#if !all && picked.length === 0}<span class="muted">Marque pelo menos uma tabela.</span>{/if}
    </div>

    {#if saveError}
      <p class="msg err"><Icon name="warn" size={14} />{saveError}</p>
    {:else if saved}
      <div class="result">
        <div class="nums">
          <span><b>{nf.format(saved.tables)}</b> {saved.tables === 1 ? 'tabela' : 'tabelas'}</span>
          <span><b>{nf.format(saved.rows)}</b> {saved.rows === 1 ? 'linha' : 'linhas'}</span>
          {#if saved.other}<span><b>{nf.format(saved.other)}</b> outros objetos</span>{/if}
        </div>
        <p class="where mono" title={saved.where}>{saved.where}</p>
        {#each saved.notes as n (n)}<p class="note"><Icon name="info" size={13} />{n}</p>{/each}
      </div>
    {/if}
  </section>

  <section class="card">
    <header>
      <span class="ic up"><Icon name="upload" size={16} /></span>
      <div>
        <h3>Carregar um backup</h3>
        <p>Roda um arquivo .sql nesta conexão, comando por comando, mostrando o andamento.</p>
      </div>
    </header>

    {#if readOnly}
      <p class="msg"><Icon name="lock" size={14} />Conexão somente leitura: carregar está desligado.</p>
    {:else}
      <button class="drop" onclick={pick} disabled={reading || run?.state === 'running'}>
        {#if reading}
          <span class="spin sm"></span>Lendo o arquivo…
        {:else if file}
          <Icon name="snippet" size={18} />
          <span class="fn"><b>{file.name}</b><small>{nf.format(file.statements.length)} comandos · {(file.text.length / 1024 / 1024).toFixed(1).replace('.', ',')} MB{#if file.drops} · apaga {file.drops} {file.drops === 1 ? 'objeto' : 'objetos'} antes{/if}</small></span>
          <span class="change">Trocar</span>
        {:else}
          <Icon name="folder" size={18} />Escolher arquivo .sql
        {/if}
      </button>

      {#if file}
        <pre class="peek mono">{preview}</pre>
        {#if dialect === 'mysql'}
          <label class="f">
            Carregar no banco
            <select class="input" bind:value={target}>
              {#each schemas as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
            </select>
          </label>
        {/if}
        <div class="opts">
          {#if canTx}
            <label class="ck"><input type="checkbox" bind:checked={asOne} />Tudo ou nada <small>numa transação: se um comando falhar, nada fica</small></label>
          {/if}
          {#if !(asOne && canTx)}
            <label class="ck"><input type="checkbox" bind:checked={keepGoing} />Seguir depois de erro <small>pula o comando com erro e continua</small></label>
          {/if}
          {#if dialect === 'mysql'}<p class="hint">No MySQL, CREATE e DROP confirmam sozinhos, então não dá para desfazer tudo no fim.</p>{/if}
          {#if dialect === 'clickhouse'}<p class="hint">O ClickHouse não tem transação: o que rodou fica.</p>{/if}
        </div>

        {#if run}
          <div class="prog" class:bad={run.state === 'failed' || run.state === 'undone'} class:good={run.state === 'ok'}>
            <div class="pbar"><i style:width="{run.state === 'undone' ? 100 : pct}%"></i></div>
            <div class="pline">
              <span>
                {#if run.state === 'running'}Rodando… {nf.format(run.done)} de {nf.format(file.statements.length)}
                {:else if run.state === 'stopping'}Parando…
                {:else if run.state === 'ok'}Pronto: {nf.format(file.statements.length - run.failed.length)} comandos em {secs(run.ms)}{#if run.failed.length}, {run.failed.length} com erro{/if}
                {:else if run.state === 'undone'}Um comando falhou e tudo foi desfeito
                {:else if run.state === 'stopped'}Parado{asOne && canTx ? ' e desfeito' : ` depois de ${nf.format(run.done)} comandos`}
                {:else}Parou no comando {nf.format(run.failed.at(-1)?.at ?? run.done)}{#if !asOne || !canTx}; os {nf.format(Math.max(0, run.done - 1))} antes dele ficaram{/if}{/if}
              </span>
              <span class="grow"></span>
              {#if run.state === 'running'}<button class="btn sm" onclick={stop}><Icon name="stop" size={12} />Parar</button>{/if}
            </div>
            {#each run.failed.slice(-5) as f (f.at)}
              <div class="ferr">
                <span>Comando {nf.format(f.at)}: {f.error}</span>
                {#if f.sql}<pre class="mono">{f.sql}</pre>{/if}
              </div>
            {/each}
          </div>
        {/if}

        <div class="go">
          <button class="btn primary" onclick={askRestore} disabled={!file.statements.length || run?.state === 'running' || run?.state === 'stopping'}><Icon name="playall" size={14} />Carregar…</button>
        </div>
      {/if}
    {/if}
  </section>
</div>

<style>
  .backup {
    overflow: auto;
    padding: 20px;
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(380px, 1fr));
    gap: 16px;
    align-content: start;
    align-items: start;
  }
  .card {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 12px;
    padding: 18px 20px 20px;
    min-width: 0;
  }
  header {
    display: flex;
    gap: 12px;
    margin-bottom: 18px;
  }
  .ic {
    flex: none;
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .ic.up {
    background: color-mix(in srgb, var(--teal) 18%, transparent);
    color: var(--teal);
  }
  h3 {
    margin: 0 0 3px;
    font: 600 15px var(--display);
  }
  header p {
    margin: 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .f {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 14px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .f .input {
    color: var(--ink);
  }
  .lab {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .seg {
    display: flex;
    gap: 2px;
    padding: 2px;
    background: var(--panel-2);
    border-radius: 7px;
  }
  .seg button {
    padding: 4px 10px;
    border: 0;
    border-radius: 5px;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--panel);
    color: var(--ink);
    box-shadow: var(--shadow);
  }
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .pickbox {
    border: 1px solid var(--line);
    border-radius: 8px;
    overflow: hidden;
  }
  .ptools {
    display: flex;
    gap: 10px;
    align-items: center;
    padding: 6px;
    border-bottom: 1px solid var(--line);
    background: var(--panel-2);
  }
  .ptools .input {
    flex: 1;
  }
  .plist {
    max-height: 190px;
    overflow: auto;
    padding: 6px 8px;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(160px, 1fr));
    gap: 2px 10px;
  }
  .ck {
    display: flex;
    align-items: baseline;
    gap: 7px;
    font-size: 13px;
    color: var(--ink);
    cursor: pointer;
    flex-wrap: wrap;
  }
  .plist .ck {
    align-items: center;
    padding: 3px 2px;
    flex-wrap: nowrap;
    min-width: 0;
  }
  .plist .ck span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12.5px;
  }
  .ck small {
    color: var(--muted);
    font-size: 12px;
    flex-basis: 100%;
    padding-left: 23px;
    margin-top: -2px;
  }
  .ck:has(input:disabled) {
    opacity: 0.5;
    cursor: default;
  }
  .opts {
    display: flex;
    flex-direction: column;
    gap: 9px;
    padding: 12px 0 4px;
    border-top: 1px solid var(--line-soft);
  }
  .hint {
    margin: 0;
    font-size: 12px;
    color: var(--muted);
  }
  .go {
    display: flex;
    gap: 12px;
    align-items: center;
    margin-top: 16px;
  }
  .muted {
    color: var(--muted);
    font-size: 12.5px;
  }
  .link {
    border: 0;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .msg {
    display: flex;
    gap: 7px;
    align-items: center;
    font-size: 12.5px;
    color: var(--muted);
    margin: 14px 0 0;
  }
  .msg.err {
    color: var(--red);
  }
  .result {
    margin-top: 16px;
    padding: 12px 14px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--green) 8%, var(--panel-2));
    border: 1px solid color-mix(in srgb, var(--green) 30%, var(--line));
    animation: rise 0.18s ease-out;
  }
  .nums {
    display: flex;
    gap: 18px;
    font-size: 13px;
    color: var(--muted);
  }
  .nums b {
    color: var(--ink);
    font: 600 17px var(--display);
  }
  .where {
    margin: 6px 0 0;
    font-size: 12px;
    color: var(--ink-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .note {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    margin: 8px 0 0;
    font-size: 12px;
    color: var(--ink-2);
  }
  .note :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--yellow);
  }
  .drop {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 16px;
    border: 1.5px dashed var(--line);
    border-radius: 10px;
    background: var(--panel-2);
    color: var(--ink-2);
    font: inherit;
    font-size: 13.5px;
    text-align: left;
    cursor: pointer;
    transition:
      border-color 0.12s,
      background 0.12s;
  }
  .drop:hover:not(:disabled) {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .drop:active:not(:disabled) {
    transform: translateY(1px);
  }
  .drop:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .fn {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }
  .fn b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .fn small {
    font-size: 12px;
    color: var(--muted);
  }
  .change {
    font-size: 12px;
    color: var(--accent);
  }
  .peek {
    margin: 12px 0 14px;
    padding: 10px 12px;
    max-height: 170px;
    overflow: hidden;
    font-size: 11.5px;
    line-height: 1.5;
    color: var(--muted);
    background: var(--panel-2);
    border-radius: 8px;
    mask-image: linear-gradient(to bottom, #000 70%, transparent);
    white-space: pre;
  }
  .prog {
    margin-top: 14px;
    padding: 12px 14px;
    border-radius: 9px;
    background: var(--panel-2);
    border: 1px solid var(--line);
  }
  .prog.bad {
    border-color: color-mix(in srgb, var(--red) 45%, var(--line));
  }
  .prog.good {
    border-color: color-mix(in srgb, var(--green) 40%, var(--line));
  }
  .pbar {
    height: 6px;
    border-radius: 3px;
    background: var(--panel-3);
    overflow: hidden;
  }
  .pbar i {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 0.25s ease;
  }
  .prog.bad .pbar i {
    background: var(--red);
  }
  .prog.good .pbar i {
    background: var(--green);
  }
  .pline {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 8px;
    font-size: 13px;
  }
  .grow {
    flex: 1;
  }
  .ferr {
    margin-top: 10px;
    font-size: 12.5px;
    color: var(--red);
  }
  .ferr pre {
    margin: 4px 0 0;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--panel);
    color: var(--ink-2);
    font-size: 11.5px;
    white-space: pre-wrap;
    max-height: 90px;
    overflow: auto;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .result {
      animation: none;
    }
    .pbar i {
      transition: none;
    }
  }
</style>
