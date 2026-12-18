<script lang="ts">
  import { app, formatMs, type SqlTab } from '../lib/state.svelte';
  import type { ResultSet } from '../lib/types';
  import SqlEditor from './SqlEditor.svelte';
  import Grid from './Grid.svelte';
  import Icon from './Icon.svelte';

  let { tab }: { tab: SqlTab } = $props();

  let editor: SqlEditor | undefined = $state();
  let split = $state(0.46);
  let box: HTMLDivElement | undefined = $state();
  let showHistory = $state(false);
  let now = $state(performance.now());

  const conn = $derived(app.conn(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const schemaName = $derived(app.sqlSchema(tab));
  const completion = $derived(schemaName ? (app.completion[`${tab.connId}|${schemaName}`] ?? {}) : {});
  const rs = $derived<ResultSet | undefined>(tab.results[tab.activeResult]);

  $effect(() => {
    const s = schemaName;
    if (s && app.servers[tab.connId] && !app.completion[`${tab.connId}|${s}`]) void app.loadCompletion(tab.connId, s);
  });

  // Running clock
  $effect(() => {
    if (!tab.running) return;
    const t = setInterval(() => (now = performance.now()), 100);
    return () => clearInterval(t);
  });

  function errorRange(r: ResultSet | undefined) {
    if (!r?.error) return null;
    if (r.error.position) {
      const chars = [...r.statement];
      const before = chars.slice(0, r.error.position - 1).join('');
      const from = r.start + before.length;
      const word = /^[^\s,;()]+/.exec(chars.slice(r.error.position - 1).join(''))?.[0] ?? ' ';
      return { from, to: from + word.length };
    }
    return { from: r.start, to: r.end };
  }

  function startDrag(e: PointerEvent) {
    e.preventDefault();
    const move = (ev: PointerEvent) => {
      if (!box) return;
      const r = box.getBoundingClientRect();
      split = Math.min(0.85, Math.max(0.12, (ev.clientY - r.top) / r.height));
    };
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  }

  function resultLabel(r: ResultSet, i: number) {
    const kw = r.statement.replace(/^(\s|--[^\n]*\n|\/\*[\s\S]*?\*\/)*/, '').split(/\s+/)[0]?.toUpperCase() ?? '';
    if (r.error) return `${i + 1} · erro`;
    if (r.isQuery) return `${i + 1} · ${kw} ${r.rows.length}${r.truncated ? '+' : ''}`;
    return `${i + 1} · ${kw}`;
  }

  const history = $derived(app.history.filter((h) => h.connId === tab.connId).slice(0, 60));
  function ago(t: number) {
    const s = Math.round((Date.now() - t) / 1000);
    if (s < 60) return 'agora';
    if (s < 3600) return `${Math.floor(s / 60)} min`;
    if (s < 86400) return `${Math.floor(s / 3600)} h`;
    return new Date(t).toLocaleDateString('pt-BR');
  }
</script>

<section class="sqltab">
  <div class="toolbar">
    <div class="left">
      <button class="btn primary run" disabled={tab.running} onclick={() => editor?.runCurrent()} title="Executar o comando sob o cursor (Ctrl+Enter)">
        <Icon name="play" size={14} />Executar
        <kbd>Ctrl ↵</kbd>
      </button>
      <button class="btn" disabled={tab.running} onclick={() => editor?.runAll()} title="Executar o script inteiro (Ctrl+Shift+Enter)">
        <Icon name="playall" size={14} />Script
      </button>
      {#if tab.running}
        <button class="btn danger" onclick={() => app.cancel(tab)} disabled={dialect === 'sqlite'} title={dialect === 'sqlite' ? 'O SQLite não permite cancelar' : 'Cancelar o comando em andamento'}>
          <Icon name="stop" size={13} />Cancelar
        </button>
      {/if}
    </div>
    <div class="right">
      <label class="target" title="Conexão deste editor">
        <span class="dot" style:background={conn?.color ?? 'var(--faint)'}></span>
        <select bind:value={tab.connId} aria-label="Conexão">
          {#each app.connections as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
        </select>
      </label>
      {#if (app.schemas[tab.connId] ?? []).length > 1}
        <label class="target" title="Esquema usado no autocompletar">
          <Icon name="schema" size={13} />
          <select value={schemaName} onchange={(e) => (tab.schema = (e.target as HTMLSelectElement).value)} aria-label="Esquema">
            {#each (app.schemas[tab.connId] ?? []).filter((s) => !s.system || s.name === schemaName) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
          </select>
        </label>
      {/if}
      <button class="btn icon ghost" class:on={showHistory} title="Histórico" aria-label="Histórico" onclick={() => (showHistory = !showHistory)}><Icon name="history" /></button>
    </div>
  </div>

  <div class="body" bind:this={box}>
    <div class="edit" style:height="{split * 100}%">
      <div class="editor-host">
        <SqlEditor
          bind:this={editor}
          value={tab.sql}
          {dialect}
          {completion}
          defaultSchema={schemaName}
          error={errorRange(rs)}
          onChange={(v) => (tab.sql = v)}
          onRun={(mode, cursor, sel) => app.run(tab, mode, cursor, sel)}
        />
      </div>
      {#if showHistory}
        <aside class="history scroll-thin">
          <header>Histórico <span>{history.length}</span></header>
          {#if history.length === 0}<p class="none">As consultas executadas aparecem aqui.</p>{/if}
          {#each history as h, i (i)}
            <button class="hitem" class:bad={!h.ok} onclick={() => editor?.insert(h.sql + (h.sql.trim().endsWith(';') ? '\n' : ';\n'))} title="Inserir no editor">
              <code>{h.sql}</code>
              <span>{ago(h.at)} · {formatMs(h.ms)}</span>
            </button>
          {/each}
        </aside>
      {/if}
    </div>

    <div class="splitter" role="separator" aria-orientation="horizontal" onpointerdown={startDrag}><span></span></div>

    <div class="results">
      {#if tab.results.length > 1}
        <div class="rtabs scroll-thin">
          {#each tab.results as r, i (i)}
            <button class="rtab" class:active={i === tab.activeResult} class:err={!!r.error} onclick={() => (tab.activeResult = i)}>{resultLabel(r, i)}</button>
          {/each}
        </div>
      {/if}

      <div class="rbody">
        {#if tab.running && !rs}
          <div class="state"><span class="pulse"></span>Executando… {formatMs(now - tab.startedAt)}</div>
        {:else if !rs}
          <div class="state idle">
            <div class="keys">
              <span><kbd>Ctrl</kbd> <kbd>Enter</kbd> executa o comando sob o cursor</span>
              <span><kbd>Ctrl</kbd> <kbd>Shift</kbd> <kbd>Enter</kbd> executa o script</span>
              <span><kbd>Ctrl</kbd> <kbd>Espaço</kbd> sugere tabelas e colunas</span>
            </div>
          </div>
        {:else if rs.error}
          <div class="error">
            <div class="etitle"><Icon name="warn" size={16} />{rs.error.message}</div>
            {#if rs.error.detail}<p><b>Detalhe</b> {rs.error.detail}</p>{/if}
            {#if rs.error.hint}<p><b>Dica</b> {rs.error.hint}</p>{/if}
            <p class="emeta">{#if rs.error.code}Código {rs.error.code} · {/if}{formatMs(rs.durationMs)}</p>
            <pre>{rs.statement}</pre>
          </div>
        {:else if rs.isQuery}
          <Grid columns={rs.columns} rows={rs.rows} truncated={rs.truncated} loading={tab.running} onLoadMore={() => app.loadMore(tab)} emptyText="A consulta não retornou linhas" />
        {:else}
          <div class="state done">
            <Icon name="info" size={16} />
            {rs.rowsAffected === null ? 'Comando executado' : `${rs.rowsAffected.toLocaleString('pt-BR')} ${rs.rowsAffected === 1 ? 'linha afetada' : 'linhas afetadas'}`}
            <span class="muted">· {formatMs(rs.durationMs)}</span>
          </div>
        {/if}
        {#if tab.running && rs}<div class="busy"></div>{/if}
      </div>

      {#if rs && rs.isQuery && !rs.error}
        <footer class="rfoot">
          <span><b>{rs.rows.length.toLocaleString('pt-BR')}</b> {rs.rows.length === 1 ? 'linha' : 'linhas'}{rs.truncated ? ', há mais' : ''}</span>
          <span class="muted">{formatMs(rs.durationMs)}</span>
          {#if rs.truncated}<button class="btn sm ghost" disabled={tab.running} onclick={() => app.loadMore(tab)}>Carregar mais {app.rowLimit.toLocaleString('pt-BR')}</button>{/if}
          <span class="grow"></span>
          <span class="muted tip">Clique duplo abre o valor · Ctrl+C copia</span>
          <button class="btn sm" onclick={() => app.exportResult(tab.connId, rs, 'resultado', schemaName)} title="Exporta o resultado completo, não só as linhas carregadas"><Icon name="download" size={14} />CSV</button>
        </footer>
      {/if}
    </div>
  </div>
</section>

<style>
  .sqltab {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .toolbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    background: var(--panel);
    flex-wrap: wrap;
  }
  .left,
  .right {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .run kbd {
    background: rgba(255, 255, 255, 0.16);
    border-color: rgba(255, 255, 255, 0.25);
    color: inherit;
    margin-left: 2px;
  }
  .target {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 4px 0 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--panel-2);
    color: var(--muted);
  }
  .target select {
    background-color: transparent;
    border: none;
    color: var(--ink);
    height: 28px;
    outline: none;
    max-width: 180px;
    cursor: pointer;
  }
  .target select option {
    background: var(--panel-2);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .btn.on {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .body {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .edit {
    display: flex;
    min-height: 60px;
  }
  .editor-host {
    flex: 1;
    min-width: 0;
  }
  .history {
    width: 300px;
    border-left: 1px solid var(--line);
    background: var(--panel-2);
    overflow: auto;
  }
  .history header {
    position: sticky;
    top: 0;
    padding: 9px 12px;
    font-weight: 600;
    font-size: 12.5px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--line);
  }
  .history header span {
    color: var(--faint);
    font-weight: 400;
    margin-left: 4px;
  }
  .none {
    padding: 12px;
    margin: 0;
    color: var(--muted);
    font-size: 13px;
  }
  .hitem {
    all: unset;
    box-sizing: border-box;
    display: block;
    width: 100%;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-soft);
    cursor: pointer;
  }
  .hitem:hover {
    background: var(--panel-3);
  }
  .hitem code {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font: 12px/1.45 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
    word-break: break-word;
  }
  .hitem.bad code {
    color: var(--red);
  }
  .hitem span {
    font-size: 11px;
    color: var(--faint);
  }
  .splitter {
    height: 7px;
    cursor: row-resize;
    display: grid;
    place-items: center;
    background: var(--panel);
    border-top: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    touch-action: none;
  }
  .splitter span {
    width: 36px;
    height: 3px;
    border-radius: 2px;
    background: var(--line);
  }
  .splitter:hover span {
    background: var(--accent);
  }
  .results {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
  }
  .rtabs {
    display: flex;
    gap: 2px;
    padding: 6px 8px 0;
    border-bottom: 1px solid var(--line);
    overflow-x: auto;
    background: var(--panel-2);
  }
  .rtab {
    all: unset;
    padding: 5px 11px 6px;
    font: 12px var(--mono);
    color: var(--muted);
    border-radius: 6px 6px 0 0;
    cursor: pointer;
    white-space: nowrap;
  }
  .rtab:hover {
    color: var(--ink);
  }
  .rtab.active {
    background: var(--panel);
    color: var(--ink);
    box-shadow: inset 0 2px 0 var(--teal);
  }
  .rtab.err {
    color: var(--red);
  }
  .rtab.active.err {
    box-shadow: inset 0 2px 0 var(--red);
  }
  .rbody {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .state {
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--muted);
  }
  .state.done {
    color: var(--ink);
  }
  .keys {
    display: grid;
    gap: 9px;
    font-size: 13px;
  }
  .muted {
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
    background: linear-gradient(90deg, transparent, var(--teal), transparent);
    background-size: 40% 100%;
    background-repeat: no-repeat;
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
  .error {
    padding: 16px 18px;
    overflow: auto;
    height: 100%;
  }
  .etitle {
    display: flex;
    gap: 9px;
    align-items: flex-start;
    color: var(--red);
    font-weight: 600;
    font-size: 14.5px;
  }
  .etitle :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .error p {
    margin: 8px 0 0 25px;
    color: var(--ink-2);
  }
  .error p b {
    color: var(--muted);
    font-weight: 600;
    margin-right: 6px;
  }
  .error .emeta {
    color: var(--faint);
    font-size: 12px;
  }
  .error pre {
    margin: 12px 0 0 25px;
    padding: 10px 12px;
    border-radius: 6px;
    background: var(--panel-2);
    font: 12px/1.5 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
    max-height: 160px;
    overflow: auto;
  }
  .rfoot {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 36px;
    padding: 0 10px;
    border-top: 1px solid var(--line);
    font-size: 12.5px;
    background: var(--panel-2);
  }
  .rfoot b {
    font-variant-numeric: tabular-nums;
  }
  .grow {
    flex: 1;
  }
  .tip {
    font-size: 11.5px;
  }
  @media (max-width: 760px) {
    .tip {
      display: none;
    }
  }
</style>
