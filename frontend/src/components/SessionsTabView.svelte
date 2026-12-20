<script lang="ts">
  import { locale, tr } from '../lib/i18n';
  import { app, type SessionsTab } from '../lib/state.svelte';
  import { rpc } from '../lib/api';
  import type { ResultSet } from '../lib/types';
  import Icon from './Icon.svelte';

  let { tab, embedded = false }: { tab: SessionsTab; embedded?: boolean } = $props();

  const conn = $derived(app.conn(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const canKill = $derived(!conn?.readOnly);

  // One query per server; each lists the other client connections, not this one.
  const LIST: Record<string, string> = {
    postgres: `SELECT pid AS id, usename AS usuario, datname AS banco, NULLIF(application_name, '') AS aplicacao,
  client_addr::text AS cliente, state AS estado, wait_event_type || ': ' || wait_event AS espera,
  EXTRACT(EPOCH FROM (now() - COALESCE(query_start, backend_start)))::float8 AS segundos,
  EXTRACT(EPOCH FROM (now() - xact_start))::float8 AS transacao, query AS consulta
FROM pg_stat_activity
WHERE pid <> pg_backend_pid() AND backend_type = 'client backend'
ORDER BY state = 'active' DESC, query_start NULLS LAST`,
    mysql: `SELECT ID AS id, USER AS usuario, DB AS banco, NULL AS aplicacao, HOST AS cliente,
  CASE WHEN COMMAND = 'Sleep' THEN 'idle' ELSE 'active' END AS estado, STATE AS espera,
  TIME AS segundos, NULL AS transacao, INFO AS consulta
FROM information_schema.PROCESSLIST
WHERE ID <> CONNECTION_ID()
ORDER BY COMMAND = 'Sleep', TIME DESC`,
    clickhouse: `SELECT query_id AS id, user AS usuario, current_database AS banco, client_name AS aplicacao,
  toString(address) AS cliente, 'active' AS estado,
  concat(formatReadableQuantity(read_rows), '${tr(' linhas lidas, ', ' rows read, ')}', formatReadableSize(memory_usage)) AS espera,
  elapsed AS segundos, NULL AS transacao, query AS consulta
FROM system.processes
WHERE query_id != queryID()
ORDER BY elapsed DESC`,
  };

  interface Session {
    id: string;
    user: string;
    db: string;
    app: string;
    client: string;
    state: string;
    wait: string;
    secs: number | null;
    xact: number | null;
    query: string;
  }

  let error = $state<string | null>(null);
  let filter = $state('');
  let open = $state<string | null>(null);
  let auto = $state(false);
  let lastRead = $state<Date | null>(null);

  function rowsOf(rs: ResultSet | null): Session[] {
    if (!rs) return [];
    const at = (n: string) => rs.columns.findIndex((c) => c.name === n);
    const ix = ['id', 'usuario', 'banco', 'aplicacao', 'cliente', 'estado', 'espera', 'segundos', 'transacao', 'consulta'].map(at);
    const s = (v: unknown) => (v == null ? '' : String(v));
    const n = (v: unknown) => (v == null || v === '' ? null : Number(v));
    return rs.rows.map((r) => ({
      id: s(r[ix[0]]),
      user: s(r[ix[1]]),
      db: s(r[ix[2]]),
      app: s(r[ix[3]]),
      client: s(r[ix[4]]),
      state: s(r[ix[5]]) || 'idle',
      wait: s(r[ix[6]]),
      secs: n(r[ix[7]]),
      xact: n(r[ix[8]]),
      query: s(r[ix[9]]).trim(),
    }));
  }

  const all = $derived(rowsOf(tab.data));
  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return all.filter(
      (s) =>
        (!tab.onlyActive || s.state !== 'idle') &&
        (!q || [s.id, s.user, s.db, s.app, s.client, s.query].some((v) => v.toLowerCase().includes(q))),
    );
  });
  const counts = $derived({
    active: all.filter((s) => s.state === 'active').length,
    stuck: all.filter((s) => s.state.startsWith('idle in transaction')).length,
  });

  async function load() {
    if (dialect === 'sqlite' || tab.loading) return;
    tab.loading = true;
    error = null;
    try {
      await app.ensureConnected(tab.connId);
      const r = await rpc('query', { id: tab.connId, session: tab.id, sql: LIST[dialect], mode: 'exact', limit: 2000 });
      const rs = r.results[0];
      if (rs?.error) error = rs.error.message;
      else tab.data = rs ?? null;
      lastRead = new Date();
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      tab.loading = false;
    }
  }

  // Loads when the tab first shows; refreshes every 3 s while "Atualizar sozinho" is on
  // and this tab is the one on screen.
  $effect(() => {
    if (!tab.data && !error) void load();
  });
  $effect(() => {
    if (!auto || app.activeTabId !== tab.id) return;
    const t = setInterval(() => void load(), 3000);
    return () => clearInterval(t);
  });

  function kill(s: Session, whole: boolean) {
    const sql =
      dialect === 'postgres'
        ? `SELECT ${whole ? 'pg_terminate_backend' : 'pg_cancel_backend'}(${Number(s.id)})`
        : dialect === 'mysql'
          ? `KILL ${whole ? '' : 'QUERY '}${Number(s.id)}`
          : `KILL QUERY WHERE query_id = '${s.id.replace(/'/g, "''")}' ASYNC`;
    const who = [s.user, s.app || s.client].filter(Boolean).join(' · ');
    app.confirm({
      title: whole ? tr('Encerrar a sessão?', 'End the session?') : tr('Cancelar a consulta?', 'Cancel the query?'),
      body: whole
        ? tr(`A conexão ${s.id}${who ? ` (${who})` : ''} cai, e o que estiver numa transação aberta é desfeito. O programa do outro lado vai receber um erro.`, `Connection ${s.id}${who ? ` (${who})` : ''} is dropped, and anything in an open transaction is undone. The program on the other side will get an error.`)
        : tr(`A consulta em andamento na sessão ${s.id}${who ? ` (${who})` : ''} para com erro. A conexão continua aberta.`, `The query running in session ${s.id}${who ? ` (${who})` : ''} stops with an error. The connection stays open.`),
      sql,
      buttons: [
        {
          label: whole ? tr('Encerrar sessão', 'End session') : tr('Cancelar consulta', 'Cancel query'),
          tone: 'danger',
          action: async () => {
            try {
              const r = await rpc('query', { id: tab.connId, session: tab.id, sql, mode: 'exact', limit: 10 });
              const rs = r.results[0];
              if (rs?.error) throw new Error(rs.error.message);
              const v = rs?.rows[0]?.[0];
              if (v === false || v === 'f' || v === 0) app.notify(tr(`A sessão ${s.id} já tinha terminado.`, `Session ${s.id} had already ended.`), 'info');
              else app.notify(whole ? tr(`Sessão ${s.id} encerrada.`, `Session ${s.id} ended.`) : tr(`Consulta da sessão ${s.id} cancelada.`, `Query in session ${s.id} canceled.`), 'ok');
              await load();
            } catch (e) {
              app.notify(String((e as Error).message ?? e), 'error');
            }
          },
        },
      ],
    });
  }

  function duration(secs: number | null) {
    if (secs == null || !isFinite(secs)) return '';
    if (secs < 1) return `${Math.round(secs * 1000)} ms`;
    if (secs < 60) return `${secs.toFixed(secs < 10 ? 1 : 0)} s`;
    const m = Math.floor(secs / 60);
    if (m < 60) return `${m} min ${Math.floor(secs % 60)} s`;
    const h = Math.floor(m / 60);
    return h < 48 ? `${h} h ${m % 60} min` : tr(`${Math.floor(h / 24)} dias`, `${Math.floor(h / 24)} days`);
  }

  const STATE: Record<string, [string, string]> = {
    active: [tr('Executando', 'Running'), 'run'],
    idle: [tr('Parada', 'Idle'), 'idle'],
    'idle in transaction': [tr('Parada em transação', 'Idle in transaction'), 'stuck'],
    'idle in transaction (aborted)': [tr('Transação com erro', 'Transaction with an error'), 'stuck'],
    fastpath: [tr('Executando', 'Running'), 'run'],
  };
  const stateOf = (s: string) => STATE[s] ?? [s, 'idle'];
</script>

<div class="sessions">
  <div class="bar">
    <div class="title">
      {#if !embedded}
        <Icon name="activity" size={16} />
        <h2>{tr('Sessões do servidor', 'Server sessions')}</h2>
      {/if}
      {#if tab.data}
        <span class="sum">
          {#if dialect === 'clickhouse'}{all.length} {all.length === 1 ? tr('consulta rodando', 'query running') : tr('consultas rodando', 'queries running')}{:else}{all.length} {all.length === 1 ? tr('conexão', 'connection') : tr('conexões', 'connections')} · {counts.active} {tr('executando', 'running')}{/if}{#if counts.stuck}<span class="warn"> · {counts.stuck} {tr('parada', 'idle')}{counts.stuck === 1 ? '' : 's'} {tr('em transação', 'in transaction')}</span>{/if}
        </span>
      {/if}
    </div>
    <span class="grow"></span>
    {#if dialect !== 'sqlite'}
      <input class="input search" placeholder={tr('Filtrar por usuário, banco, consulta…', 'Filter by user, database, query…')} bind:value={filter} aria-label={tr('Filtrar sessões', 'Filter sessions')} />
      {#if dialect !== 'clickhouse'}
        <label class="toggle"><input type="checkbox" bind:checked={tab.onlyActive} /><span>{tr('Só executando', 'Only running')}</span></label>
      {/if}
      <label class="toggle"><input type="checkbox" bind:checked={auto} /><span>{tr('Atualizar sozinho', 'Refresh automatically')}</span></label>
      <button class="btn" onclick={load} disabled={tab.loading}><Icon name="refresh" size={14} />{tr('Atualizar', 'Refresh')}</button>
    {/if}
  </div>

  {#if dialect === 'sqlite'}
    <div class="empty"><p>{tr('O SQLite é um arquivo no seu computador e não tem sessões de servidor para listar.', 'SQLite is a file on your computer and has no server sessions to list.')}</p></div>
  {:else if error}
    <div class="empty err"><Icon name="warn" size={16} /><p>{error}</p></div>
  {:else if !tab.data}
    <div class="empty"><span class="spin"></span></div>
  {:else if shown.length === 0}
    <div class="empty">
      <p>{all.length === 0 ? (dialect === 'clickhouse' ? tr('Nenhuma consulta rodando agora no servidor.', 'No queries running on the server right now.') : tr('Nenhuma outra conexão aberta agora.', 'No other open connections right now.')) : tr('Nenhuma sessão com esse filtro.', 'No sessions with this filter.')}</p>
    </div>
  {:else}
    <div class="list" class:dim={tab.loading}>
      <div class="head">
        <span>{tr('Sessão', 'Session')}</span>
        <span>{tr('Usuário e origem', 'User and origin')}</span>
        <span>{tr('Estado', 'State')}</span>
        <span class="r">{tr('Há', 'For')}</span>
        <span>{tr('Consulta', 'Query')}</span>
        <span></span>
      </div>
      {#each shown as s (s.id)}
        {@const [label, tone] = stateOf(s.state)}
        <div class="row" class:open={open === s.id}>
          <button class="main" onclick={() => (open = open === s.id ? null : s.id)} aria-expanded={open === s.id}>
            <span class="mono id" title={s.id}>{s.id}</span>
            <span class="who">
              <b>{s.user || '—'}</b>{#if s.db}<span class="db">{s.db}</span>{/if}
              <small>{[s.app, s.client].filter(Boolean).join(' · ')}</small>
            </span>
            <span class="state {tone}"><i></i>{label}{#if s.wait && tone !== 'idle'}<small>{s.wait}</small>{/if}</span>
            <span class="r mono dur">{duration(s.secs)}{#if s.xact != null && tone === 'stuck'}<small>{tr('transação há', 'transaction for')} {duration(s.xact)}</small>{/if}</span>
            <span class="q mono">{s.query || '—'}</span>
          </button>
          <span class="acts">
            {#if canKill}
              {#if dialect !== 'clickhouse' || s.state !== 'idle'}
                <button class="btn icon ghost" title={tr('Cancelar a consulta', 'Cancel the query')} aria-label={tr(`Cancelar a consulta da sessão ${s.id}`, `Cancel the query in session ${s.id}`)} disabled={tone === 'idle' && dialect !== 'clickhouse'} onclick={() => kill(s, false)}><Icon name="stop" size={14} /></button>
              {/if}
              {#if dialect !== 'clickhouse'}
                <button class="btn icon ghost danger" title={tr('Encerrar a sessão', 'End the session')} aria-label={tr(`Encerrar a sessão ${s.id}`, `End session ${s.id}`)} onclick={() => kill(s, true)}><Icon name="close" size={14} /></button>
              {/if}
            {/if}
          </span>
          {#if open === s.id}
            <div class="detail">
              <pre class="sql">{s.query || tr('Sem consulta registrada.', 'No query recorded.')}</pre>
              <div class="dacts">
                {#if s.query}
                  <button class="btn" onclick={() => app.newSqlTab(tab.connId, s.query)}><Icon name="sql" size={14} />{tr('Abrir no editor', 'Open in editor')}</button>
                  <button class="btn ghost" onclick={() => (navigator.clipboard?.writeText(s.query), app.notify(tr('Consulta copiada.', 'Query copied.'), 'ok'))}>{tr('Copiar', 'Copy')}</button>
                {/if}
                {#if !canKill}<span class="ro">{tr('Conexão somente leitura: cancelar e encerrar estão desligados.', 'Read-only connection: canceling and ending are turned off.')}</span>{/if}
              </div>
            </div>
          {/if}
        </div>
      {/each}
    </div>
  {/if}

  <footer>
    {#if lastRead}<span>{tr('Lido às', 'Read at')} {lastRead.toLocaleTimeString(locale)}</span>{/if}
    {#if auto}<span class="live"><i></i>{tr('atualizando a cada 3 s', 'refreshing every 3 s')}</span>{/if}
    <span class="grow"></span>
    {#if dialect === 'postgres'}<span>{tr('Cancelar para só a consulta. Encerrar derruba a conexão e desfaz a transação dela.', 'Cancel stops only the query. End drops the connection and undoes its transaction.')}</span>{/if}
    {#if dialect === 'clickhouse'}<span>{tr('No ClickHouse cada linha é uma consulta em execução.', 'In ClickHouse each row is a running query.')}</span>{/if}
  </footer>
</div>

<style>
  .sessions {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--line);
    flex-wrap: wrap;
  }
  .title {
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--muted);
  }
  h2 {
    margin: 0;
    font: 600 15px var(--display);
    color: var(--ink);
  }
  .sum {
    font-size: 12.5px;
  }
  .warn {
    color: var(--yellow);
  }
  .grow {
    flex: 1;
  }
  .search {
    width: 240px;
  }
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
    user-select: none;
  }
  .toggle input {
    accent-color: var(--accent);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    transition: opacity 0.15s;
    --cols: 92px minmax(150px, 1.1fr) 150px 92px minmax(200px, 3fr) 72px;
  }
  .list.dim {
    opacity: 0.75;
  }
  .head,
  .main {
    display: grid;
    grid-template-columns: var(--cols);
    gap: 12px;
    align-items: center;
  }
  .head {
    position: sticky;
    top: 0;
    z-index: 1;
    padding: 8px 16px;
    background: var(--panel);
    border-bottom: 1px solid var(--line);
    font-size: 11.5px;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .head span:nth-child(6) {
    display: none;
  }
  .row {
    position: relative;
    border-bottom: 1px solid var(--line);
  }
  .row:hover {
    background: var(--row-hover);
  }
  .row.open {
    background: color-mix(in srgb, var(--accent) 6%, transparent);
  }
  .main {
    width: 100%;
    padding: 9px 88px 9px 16px;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .main:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .r {
    text-align: right;
  }
  .id {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--muted);
  }
  .who {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 8px;
    min-width: 0;
  }
  .who b {
    font-weight: 600;
  }
  .db {
    font-size: 12px;
    color: var(--muted);
  }
  .who small,
  .state small,
  .dur small {
    flex-basis: 100%;
    font-size: 11.5px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .state {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 7px;
    font-size: 12.5px;
    min-width: 0;
  }
  .state i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--muted);
    opacity: 0.6;
  }
  .state.run i {
    background: var(--green);
    opacity: 1;
    animation: pulse 1.6s ease-in-out infinite;
  }
  .state.stuck {
    color: var(--yellow);
  }
  .state.stuck i {
    background: var(--yellow);
    opacity: 1;
  }
  .dur {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
  }
  .q {
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row:hover .q,
  .row.open .q {
    color: var(--ink);
  }
  .acts {
    position: absolute;
    right: 12px;
    top: 7px;
    display: flex;
    gap: 2px;
  }
  .btn.danger:hover:not(:disabled) {
    color: var(--red);
  }
  .detail {
    padding: 0 16px 14px 120px;
    animation: rise 0.16s ease-out;
  }
  .detail pre {
    margin: 0 0 10px;
    max-height: 260px;
    overflow: auto;
    white-space: pre-wrap;
  }
  .dacts {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .ro {
    font-size: 12px;
    color: var(--muted);
  }
  .empty {
    flex: 1;
    display: grid;
    place-items: center;
    color: var(--muted);
    font-size: 13.5px;
    text-align: center;
    padding: 24px;
  }
  .empty.err {
    display: flex;
    justify-content: center;
    gap: 8px;
    color: var(--red);
  }
  footer {
    display: flex;
    gap: 14px;
    align-items: center;
    padding: 7px 16px;
    border-top: 1px solid var(--line);
    font-size: 12px;
    color: var(--muted);
  }
  .live {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .live i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--green);
    animation: pulse 1.6s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.35;
    }
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .state.run i,
    .live i,
    .detail {
      animation: none;
    }
  }
</style>
