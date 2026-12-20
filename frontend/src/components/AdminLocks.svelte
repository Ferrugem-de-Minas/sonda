<script lang="ts">
  import { locale, tr } from '../lib/i18n';
  import { app, type SessionsTab } from '../lib/state.svelte';
  import { rpc } from '../lib/api';
  import type { ResultSet } from '../lib/types';
  import Icon from './Icon.svelte';

  let { tab }: { tab: SessionsTab } = $props();

  const conn = $derived(app.conn(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const canKill = $derived(!conn?.readOnly);

  // Who waits for whom. Every dialect answers with the same column names.
  const WAITS: Record<string, string> = {
    postgres: `SELECT w.pid AS w_id, w.usename AS w_user, w.query AS w_query,
  EXTRACT(EPOCH FROM now() - w.query_start)::float8 AS w_secs,
  b.pid AS b_id, b.usename AS b_user, b.state AS b_state, b.query AS b_query,
  EXTRACT(EPOCH FROM now() - b.xact_start)::float8 AS b_xact,
  COALESCE(
    (SELECT string_agg(DISTINCT n.nspname || '.' || c.relname, ', ')
       FROM pg_locks l JOIN pg_class c ON c.oid = l.relation JOIN pg_namespace n ON n.oid = c.relnamespace
      WHERE l.pid = w.pid AND NOT l.granted),
    -- Waiting on a row: the transaction id is the lock, the tuple lock names the table.
    (SELECT '${tr('linha de ', 'row of ')}' || string_agg(DISTINCT n.nspname || '.' || c.relname, ', ')
       FROM pg_locks l JOIN pg_class c ON c.oid = l.relation JOIN pg_namespace n ON n.oid = c.relnamespace
      WHERE l.pid = w.pid AND l.locktype = 'tuple'),
    (SELECT string_agg(DISTINCT l.locktype, ', ') FROM pg_locks l WHERE l.pid = w.pid AND NOT l.granted)) AS object,
  (SELECT string_agg(DISTINCT l.mode, ', ') FROM pg_locks l WHERE l.pid = w.pid AND NOT l.granted) AS mode
FROM pg_stat_activity w
CROSS JOIN LATERAL unnest(pg_blocking_pids(w.pid)) AS bp(pid)
JOIN pg_stat_activity b ON b.pid = bp.pid
ORDER BY w_secs DESC NULLS LAST`,
    mysql: `SELECT rt.PROCESSLIST_ID AS w_id, rt.PROCESSLIST_USER AS w_user, rt.PROCESSLIST_INFO AS w_query, rt.PROCESSLIST_TIME AS w_secs,
  bt.PROCESSLIST_ID AS b_id, bt.PROCESSLIST_USER AS b_user, bt.PROCESSLIST_COMMAND AS b_state, bt.PROCESSLIST_INFO AS b_query,
  (SELECT TIMESTAMPDIFF(SECOND, x.trx_started, NOW()) FROM information_schema.INNODB_TRX x WHERE x.trx_mysql_thread_id = bt.PROCESSLIST_ID) AS b_xact,
  CONCAT(l.OBJECT_SCHEMA, '.', l.OBJECT_NAME) AS object, l.LOCK_MODE AS mode
FROM performance_schema.data_lock_waits w
JOIN performance_schema.threads rt ON rt.THREAD_ID = w.REQUESTING_THREAD_ID
JOIN performance_schema.threads bt ON bt.THREAD_ID = w.BLOCKING_THREAD_ID
JOIN performance_schema.data_locks l ON l.ENGINE_LOCK_ID = w.REQUESTING_ENGINE_LOCK_ID
UNION ALL
SELECT rt.PROCESSLIST_ID, rt.PROCESSLIST_USER, rt.PROCESSLIST_INFO, rt.PROCESSLIST_TIME,
  bt.PROCESSLIST_ID, bt.PROCESSLIST_USER, bt.PROCESSLIST_COMMAND, bt.PROCESSLIST_INFO,
  (SELECT TIMESTAMPDIFF(SECOND, x.trx_started, NOW()) FROM information_schema.INNODB_TRX x WHERE x.trx_mysql_thread_id = bt.PROCESSLIST_ID),
  CONCAT(p.OBJECT_SCHEMA, '.', p.OBJECT_NAME), CONCAT('${tr('metadados ', 'metadata ')}', p.LOCK_TYPE)
FROM performance_schema.metadata_locks p
JOIN performance_schema.metadata_locks g ON g.OBJECT_TYPE = p.OBJECT_TYPE AND g.OBJECT_SCHEMA = p.OBJECT_SCHEMA
  AND g.OBJECT_NAME = p.OBJECT_NAME AND g.LOCK_STATUS = 'GRANTED' AND g.OWNER_THREAD_ID <> p.OWNER_THREAD_ID
JOIN performance_schema.threads rt ON rt.THREAD_ID = p.OWNER_THREAD_ID
JOIN performance_schema.threads bt ON bt.THREAD_ID = g.OWNER_THREAD_ID
WHERE p.LOCK_STATUS = 'PENDING' AND p.OBJECT_TYPE = 'TABLE' AND bt.PROCESSLIST_ID IS NOT NULL`,
  };

  // Locks other connections hold on tables, rows and advisory keys.
  const HELD: Record<string, string> = {
    postgres: `SELECT l.pid AS id, a.usename AS usuario,
  COALESCE(n.nspname || '.' || c.relname, l.locktype || COALESCE(' ' || l.objid, '')) AS objeto,
  l.mode AS modo, l.granted AS concedida, count(*) AS quantas, a.state AS estado,
  EXTRACT(EPOCH FROM now() - a.xact_start)::float8 AS transacao, a.query AS consulta
FROM pg_locks l
JOIN pg_stat_activity a ON a.pid = l.pid
LEFT JOIN pg_class c ON c.oid = l.relation
LEFT JOIN pg_namespace n ON n.oid = c.relnamespace
WHERE l.pid <> pg_backend_pid()
  AND (l.locktype IN ('relation', 'tuple', 'advisory') OR NOT l.granted)
  AND COALESCE(n.nspname, '') NOT IN ('pg_catalog', 'information_schema', 'pg_toast')
  AND COALESCE(c.relkind, 'r') NOT IN ('i', 'I')
GROUP BY 1, 2, 3, 4, 5, 7, 8, 9
ORDER BY concedida, transacao DESC NULLS LAST
LIMIT 500`,
    mysql: `SELECT t.PROCESSLIST_ID AS id, t.PROCESSLIST_USER AS usuario,
  CONCAT(l.OBJECT_SCHEMA, '.', l.OBJECT_NAME, IF(l.INDEX_NAME IS NULL, '', CONCAT(' · ', l.INDEX_NAME))) AS objeto,
  CONCAT(l.LOCK_TYPE, ' ', l.LOCK_MODE) AS modo, l.LOCK_STATUS = 'GRANTED' AS concedida, COUNT(*) AS quantas,
  t.PROCESSLIST_COMMAND AS estado,
  (SELECT TIMESTAMPDIFF(SECOND, x.trx_started, NOW()) FROM information_schema.INNODB_TRX x WHERE x.trx_mysql_thread_id = t.PROCESSLIST_ID) AS transacao,
  t.PROCESSLIST_INFO AS consulta
FROM performance_schema.data_locks l
JOIN performance_schema.threads t ON t.THREAD_ID = l.THREAD_ID
WHERE t.PROCESSLIST_ID IS NULL OR t.PROCESSLIST_ID <> CONNECTION_ID()
GROUP BY t.PROCESSLIST_ID, t.PROCESSLIST_USER, l.OBJECT_SCHEMA, l.OBJECT_NAME, l.INDEX_NAME, l.LOCK_TYPE, l.LOCK_MODE, l.LOCK_STATUS, t.PROCESSLIST_COMMAND, t.PROCESSLIST_INFO
UNION ALL
SELECT t.PROCESSLIST_ID, t.PROCESSLIST_USER, CONCAT(m.OBJECT_SCHEMA, '.', m.OBJECT_NAME), CONCAT('${tr('metadados ', 'metadata ')}', m.LOCK_TYPE),
  m.LOCK_STATUS = 'GRANTED', 1, t.PROCESSLIST_COMMAND, NULL, t.PROCESSLIST_INFO
FROM performance_schema.metadata_locks m
JOIN performance_schema.threads t ON t.THREAD_ID = m.OWNER_THREAD_ID
WHERE m.OBJECT_TYPE = 'TABLE' AND m.OBJECT_SCHEMA NOT IN ('performance_schema', 'mysql', 'information_schema', 'sys')
  AND t.PROCESSLIST_ID <> CONNECTION_ID()
LIMIT 500`,
    clickhouse: `SELECT database, table, mutation_id, command, toString(create_time) AS created,
  dateDiff('second', create_time, now()) AS secs, parts_to_do, latest_fail_reason
FROM system.mutations WHERE NOT is_done ORDER BY create_time`,
  };

  interface Wait {
    wId: string;
    wUser: string;
    wQuery: string;
    wSecs: number | null;
    bId: string;
    bUser: string;
    bState: string;
    bQuery: string;
    bXact: number | null;
    object: string;
    mode: string;
  }
  interface Held {
    id: string;
    user: string;
    object: string;
    mode: string;
    granted: boolean;
    count: number;
    state: string;
    xact: number | null;
    query: string;
  }
  interface Mutation {
    db: string;
    table: string;
    id: string;
    command: string;
    created: string;
    secs: number | null;
    parts: number;
    fail: string;
  }

  let waits = $state<Wait[]>([]);
  let held = $state<Held[]>([]);
  let mutations = $state<Mutation[]>([]);
  let loaded = $state(false);
  let loading = $state(false);
  let error = $state<string | null>(null);
  let heldError = $state<string | null>(null);
  let auto = $state(true);
  let lastRead = $state<Date | null>(null);
  let filter = $state('');

  const s = (v: unknown) => (v == null ? '' : String(v));
  const n = (v: unknown) => (v == null || v === '' ? null : Number(v));
  function pick(rs: ResultSet, names: string[]) {
    const ix = names.map((x) => rs.columns.findIndex((c) => c.name.toLowerCase() === x));
    return rs.rows.map((r) => ix.map((i) => (i < 0 ? null : r[i])));
  }
  function friendly(msg: string) {
    if (dialect === 'mysql' && /PROCESS|performance_schema|denied/i.test(msg)) {
      return tr('Esta conta não pode ver as travas. O MySQL pede o privilégio PROCESS e leitura no performance_schema.', "This account can't see the locks. MySQL requires the PROCESS privilege and read access to performance_schema.");
    }
    return msg;
  }

  async function run(sql: string) {
    const r = await rpc('query', { id: tab.connId, session: tab.id, sql, mode: 'exact', limit: 2000 });
    const rs = r.results[0];
    if (!rs) throw new Error(tr('Sem resposta do servidor.', 'No response from the server.'));
    if (rs.error) throw new Error(rs.error.message);
    return rs;
  }

  async function load() {
    if (loading || dialect === 'sqlite') return;
    loading = true;
    try {
      await app.ensureConnected(tab.connId);
      if (dialect === 'clickhouse') {
        const rs = await run(HELD.clickhouse);
        mutations = pick(rs, ['database', 'table', 'mutation_id', 'command', 'created', 'secs', 'parts_to_do', 'latest_fail_reason']).map((r) => ({
          db: s(r[0]),
          table: s(r[1]),
          id: s(r[2]),
          command: s(r[3]).trim(),
          created: s(r[4]),
          secs: n(r[5]),
          parts: Number(r[6] ?? 0),
          fail: s(r[7]),
        }));
        error = null;
      } else {
        try {
          const rs = await run(WAITS[dialect]);
          waits = pick(rs, ['w_id', 'w_user', 'w_query', 'w_secs', 'b_id', 'b_user', 'b_state', 'b_query', 'b_xact', 'object', 'mode']).map((r) => ({
            wId: s(r[0]),
            wUser: s(r[1]),
            wQuery: s(r[2]).trim(),
            wSecs: n(r[3]),
            bId: s(r[4]),
            bUser: s(r[5]),
            bState: s(r[6]),
            bQuery: s(r[7]).trim(),
            bXact: n(r[8]),
            object: s(r[9]),
            mode: s(r[10]),
          }));
          error = null;
        } catch (e) {
          error = friendly(String((e as Error).message ?? e));
        }
        try {
          const rs = await run(HELD[dialect]);
          held = pick(rs, ['id', 'usuario', 'objeto', 'modo', 'concedida', 'quantas', 'estado', 'transacao', 'consulta']).map((r) => ({
            id: s(r[0]),
            user: s(r[1]),
            object: s(r[2]),
            mode: s(r[3]),
            granted: r[4] === true || r[4] === 1 || r[4] === '1' || r[4] === 't',
            count: Number(r[5] ?? 1),
            state: s(r[6]),
            xact: n(r[7]),
            query: s(r[8]).trim(),
          }));
          heldError = null;
        } catch (e) {
          heldError = friendly(String((e as Error).message ?? e));
        }
      }
      lastRead = new Date();
      loaded = true;
    } catch (e) {
      error = friendly(String((e as Error).message ?? e));
    } finally {
      loading = false;
    }
  }

  $effect(() => {
    if (app.activeTabId !== tab.id) return;
    void load();
    if (!auto) return;
    const t = setInterval(() => void load(), 3000);
    return () => clearInterval(t);
  });

  /** The blockers, each with everyone waiting on it: one card per blocker. */
  const chains = $derived.by(() => {
    const by = new Map<string, { blocker: Wait; waiting: Wait[] }>();
    for (const w of waits) {
      const g = by.get(w.bId) ?? { blocker: w, waiting: [] };
      g.waiting.push(w);
      by.set(w.bId, g);
    }
    // A blocker that itself waits is not the root; put roots first.
    const waitingIds = new Set(waits.map((w) => w.wId));
    return [...by.values()].sort((a, b) => Number(waitingIds.has(a.blocker.bId)) - Number(waitingIds.has(b.blocker.bId)) || b.waiting.length - a.waiting.length);
  });
  const waitingIds = $derived(new Set(waits.map((w) => w.wId)));

  const heldShown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return held.filter((h) => !q || [h.id, h.user, h.object, h.mode, h.query].some((v) => v.toLowerCase().includes(q)));
  });

  function duration(secs: number | null) {
    if (secs == null || !isFinite(secs)) return '';
    if (secs < 60) return `${Math.max(0, secs).toFixed(secs < 10 ? 1 : 0)} s`;
    const m = Math.floor(secs / 60);
    if (m < 60) return `${m} min ${Math.floor(secs % 60)} s`;
    const h = Math.floor(m / 60);
    return h < 48 ? `${h} h ${m % 60} min` : tr(`${Math.floor(h / 24)} dias`, `${Math.floor(h / 24)} days`);
  }

  function act(title: string, body: string, sql: string, label: string, done: string) {
    app.confirm({
      title,
      body,
      sql,
      buttons: [
        {
          label,
          tone: 'danger',
          action: async () => {
            try {
              await run(sql);
              app.notify(done, 'ok');
              await load();
            } catch (e) {
              app.notify(String((e as Error).message ?? e), 'error');
            }
          },
        },
      ],
    });
  }
  function endBlocker(w: Wait) {
    const sql = dialect === 'postgres' ? `SELECT pg_terminate_backend(${Number(w.bId)})` : `KILL ${Number(w.bId)}`;
    act(
      tr('Encerrar a sessão que trava?', 'End the blocking session?'),
      tr(`A sessão ${w.bId}${w.bUser ? ` (${w.bUser})` : ''} cai e a transação dela é desfeita. Quem está esperando segue em frente.`, `Session ${w.bId}${w.bUser ? ` (${w.bUser})` : ''} is dropped and its transaction is undone. Whoever is waiting moves on.`),
      sql,
      tr('Encerrar sessão', 'End session'),
      tr(`Sessão ${w.bId} encerrada.`, `Session ${w.bId} ended.`),
    );
  }
  function cancelWaiter(w: Wait) {
    const sql = dialect === 'postgres' ? `SELECT pg_cancel_backend(${Number(w.wId)})` : `KILL QUERY ${Number(w.wId)}`;
    act(
      tr('Cancelar a consulta que espera?', 'Cancel the waiting query?'),
      tr(`A consulta da sessão ${w.wId} para com erro e larga a fila. A conexão continua aberta.`, `The query in session ${w.wId} stops with an error and leaves the queue. The connection stays open.`),
      sql,
      tr('Cancelar consulta', 'Cancel query'),
      tr(`Consulta da sessão ${w.wId} cancelada.`, `Query in session ${w.wId} canceled.`),
    );
  }
  function killMutation(m: Mutation) {
    const lit = (v: string) => `'${v.replace(/\\/g, '\\\\').replace(/'/g, "\\'")}'`;
    const sql = `KILL MUTATION WHERE database = ${lit(m.db)} AND table = ${lit(m.table)} AND mutation_id = ${lit(m.id)}`;
    act(
      tr('Parar esta alteração?', 'Stop this mutation?'),
      tr(`A alteração em ${m.db}.${m.table} para. As partes já reescritas ficam como estão; as que faltam (${m.parts}) não mudam.`, `The mutation on ${m.db}.${m.table} stops. The parts already rewritten stay as they are; the remaining ones (${m.parts}) don't change.`),
      sql,
      tr('Parar alteração', 'Stop mutation'),
      tr('Alteração parada.', 'Mutation stopped.'),
    );
  }
</script>

<div class="locks">
  {#if dialect === 'clickhouse'}
    <div class="bar">
      <p class="lead">{tr('O ClickHouse não trava linhas. O que fica na fila são as alterações (ALTER … UPDATE/DELETE), que reescrevem partes da tabela em segundo plano.', "ClickHouse doesn't lock rows. What gets queued are the mutations (ALTER … UPDATE/DELETE), which rewrite parts of the table in the background.")}</p>
      <span class="grow"></span>
      <label class="toggle"><input type="checkbox" bind:checked={auto} /><span>{tr('Atualizar sozinho', 'Refresh automatically')}</span></label>
      <button class="btn" onclick={load} disabled={loading}><Icon name="refresh" size={14} />{tr('Atualizar', 'Refresh')}</button>
    </div>
    <div class="scroll scroll-thin">
      {#if error}
        <div class="empty err"><Icon name="warn" size={16} /><p>{error}</p></div>
      {:else if !loaded}
        <div class="empty"><span class="spin"></span></div>
      {:else if mutations.length === 0}
        <div class="calm"><Icon name="check" size={18} /><p>{tr('Nenhuma alteração pendente.', 'No pending mutations.')}</p></div>
      {:else}
        <h3>{tr('Alterações pendentes', 'Pending mutations')} <span>{mutations.length}</span></h3>
        {#each mutations as m (m.db + m.table + m.id)}
          <div class="mut" class:failing={m.fail}>
            <div class="mhead">
              <b class="mono">{m.db}.{m.table}</b>
              <span class="muted">{tr('há', 'for')} {duration(m.secs)} {tr('· faltam', '· remaining')} {m.parts} {m.parts === 1 ? tr('parte', 'part') : tr('partes', 'parts')}</span>
              <span class="grow"></span>
              {#if canKill}<button class="btn sm danger" onclick={() => killMutation(m)}><Icon name="stop" size={13} />{tr('Parar', 'Stop')}</button>{/if}
            </div>
            <pre class="sql">{m.command}</pre>
            {#if m.fail}<p class="fail"><Icon name="warn" size={13} />{m.fail}</p>{/if}
          </div>
        {/each}
      {/if}
    </div>
  {:else}
    <div class="bar">
      <div class="state" class:bad={waits.length > 0} class:warn={!!error}>
        {#if !loaded}
          <span class="spin sm"></span><span>{tr('Lendo…', 'Reading…')}</span>
        {:else if error}
          <Icon name="warn" size={16} /><span>{tr('Não deu para ler as esperas', "Couldn't read the waits")}</span>
        {:else if waits.length === 0}
          <Icon name="check" size={16} /><span>{tr('Ninguém esperando por trava agora', 'Nobody is waiting for a lock right now')}</span>
        {:else}
          <Icon name="lock" size={16} /><span>{waitingIds.size} {waitingIds.size === 1 ? tr('sessão esperando', 'session waiting') : tr('sessões esperando', 'sessions waiting')} {tr('por', 'for')} {chains.length} {chains.length === 1 ? tr('outra', 'other') : tr('outras', 'others')}</span>
        {/if}
      </div>
      <span class="grow"></span>
      <label class="toggle"><input type="checkbox" bind:checked={auto} /><span>{tr('Atualizar sozinho', 'Refresh automatically')}</span></label>
      <button class="btn" onclick={load} disabled={loading}><Icon name="refresh" size={14} />{tr('Atualizar', 'Refresh')}</button>
    </div>
    <div class="scroll scroll-thin">
      {#if error}
        <div class="notice err"><Icon name="warn" size={15} /><p>{error}</p></div>
      {/if}
      {#each chains as c (c.blocker.bId)}
        <article class="chain">
          <div class="blocker">
            <span class="tag">{tr('Travando', 'Blocking')}</span>
            <div class="sess">
              <b class="mono">{c.blocker.bId}</b>
              <span>{c.blocker.bUser || '—'}</span>
              {#if c.blocker.bState}<span class="pill" class:stuck={c.blocker.bState.startsWith('idle in') || c.blocker.bState === 'Sleep'}>{c.blocker.bState === 'idle in transaction' || c.blocker.bState === 'Sleep' ? tr('parada com transação aberta', 'idle with an open transaction') : c.blocker.bState}</span>{/if}
              {#if c.blocker.bXact != null}<span class="muted">{tr('transação há', 'transaction open for')} {duration(c.blocker.bXact)}</span>{/if}
            </div>
            <pre class="q mono">{c.blocker.bQuery || tr('Sem consulta registrada.', 'No query recorded.')}</pre>
            <div class="acts">
              {#if c.blocker.bQuery}<button class="btn sm ghost" onclick={() => app.newSqlTab(tab.connId, c.blocker.bQuery)}>{tr('Abrir no editor', 'Open in editor')}</button>{/if}
              {#if canKill}<button class="btn sm danger" onclick={() => endBlocker(c.blocker)}><Icon name="close" size={13} />{tr('Encerrar sessão', 'End session')}</button>{/if}
            </div>
          </div>
          <div class="arrow" aria-hidden="true"><span></span></div>
          <ul class="waiting">
            {#each c.waiting as w (w.wId)}
              <li>
                <div class="sess">
                  <b class="mono">{w.wId}</b>
                  <span>{w.wUser || '—'}</span>
                  <span class="wait">{tr('esperando há', 'waiting for')} {duration(w.wSecs)}</span>
                </div>
                <div class="on">
                  {#if w.object}<span class="mono obj">{w.object}</span>{/if}
                  {#if w.mode}<span class="mode">{w.mode}</span>{/if}
                </div>
                <pre class="q mono">{w.wQuery || '—'}</pre>
                {#if canKill}<button class="btn sm ghost" onclick={() => cancelWaiter(w)}><Icon name="stop" size={13} />{tr('Cancelar esta consulta', 'Cancel this query')}</button>{/if}
              </li>
            {/each}
          </ul>
        </article>
      {/each}

      {#if !(error && heldError === error)}
      <h3>
        {tr('Travas seguradas', 'Locks held')} <span>{held.length}{held.length === 500 ? '+' : ''}</span>
        <input class="input sm" placeholder={tr('Filtrar por tabela, usuário…', 'Filter by table, user…')} bind:value={filter} aria-label={tr('Filtrar travas', 'Filter locks')} />
      </h3>
      {#if heldError}
        <div class="notice err"><Icon name="warn" size={15} /><p>{heldError}</p></div>
      {:else if loaded && heldShown.length === 0}
        <p class="muted pad">{held.length ? tr('Nada com esse filtro.', 'Nothing with this filter.') : tr('Nenhuma outra conexão segura travas em tabelas agora.', 'No other connection holds table locks right now.')}</p>
      {:else if heldShown.length}
        <div class="table">
          <div class="th">
            <span>{tr('Sessão', 'Session')}</span><span>{tr('Objeto', 'Object')}</span><span>{tr('Modo', 'Mode')}</span><span class="r">{tr('Transação', 'Transaction')}</span><span>{tr('Consulta', 'Query')}</span>
          </div>
          {#each heldShown as h, i (i)}
            <div class="tr" class:pending={!h.granted}>
              <span class="mono">{h.id || '—'}<small>{h.user}</small></span>
              <span class="mono obj">{h.object}{#if h.count > 1}<small>{h.count} {tr('travas', 'locks')}</small>{/if}</span>
              <span>{h.mode}{#if !h.granted}<small class="wt">{tr('esperando', 'waiting')}</small>{/if}</span>
              <span class="r mono">{duration(h.xact)}</span>
              <span class="mono q1">{h.query || '—'}</span>
            </div>
          {/each}
        </div>
      {/if}
      {/if}
    </div>
  {/if}
  <footer>
    {#if lastRead}<span>{tr('Lido às', 'Read at')} {lastRead.toLocaleTimeString(locale)}</span>{/if}
    {#if auto}<span class="live"><i></i>{tr('atualizando a cada 3 s', 'refreshing every 3 s')}</span>{/if}
    <span class="grow"></span>
    {#if !canKill}<span>{tr('Conexão somente leitura: cancelar e encerrar estão desligados.', 'Read-only connection: canceling and ending are turned off.')}</span>{/if}
  </footer>
</div>

<style>
  .locks {
    display: flex;
    flex-direction: column;
    min-height: 0;
    height: 100%;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 16px;
    border-bottom: 1px solid var(--line);
  }
  .lead {
    margin: 0;
    font-size: 12.5px;
    color: var(--muted);
    max-width: 720px;
  }
  .state {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--green);
  }
  .state.warn {
    color: var(--yellow);
  }
  .state.bad {
    color: var(--red);
    font-weight: 600;
  }
  .grow {
    flex: 1;
  }
  .toggle {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 16px 20px 20px;
  }
  .chain {
    display: grid;
    grid-template-columns: minmax(260px, 1fr) 36px minmax(300px, 1.4fr);
    align-items: stretch;
    margin-bottom: 14px;
    animation: rise 0.18s ease-out;
  }
  .blocker,
  .waiting li {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 11px 13px;
    display: flex;
    flex-direction: column;
    gap: 7px;
    min-width: 0;
  }
  .blocker {
    border-color: color-mix(in srgb, var(--red) 50%, var(--line));
    box-shadow: inset 3px 0 0 var(--red);
  }
  .tag {
    align-self: flex-start;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--red);
    font-weight: 600;
  }
  .sess {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 4px 10px;
    font-size: 13px;
  }
  .pill {
    font-size: 11.5px;
    padding: 1px 7px;
    border-radius: 99px;
    background: var(--panel-3);
    color: var(--muted);
  }
  .pill.stuck {
    background: color-mix(in srgb, var(--yellow) 18%, transparent);
    color: var(--yellow);
  }
  .muted {
    color: var(--muted);
    font-size: 12px;
  }
  .wait {
    color: var(--yellow);
    font-size: 12px;
  }
  .q {
    margin: 0;
    font-size: 12px;
    color: var(--ink-2);
    white-space: pre-wrap;
    max-height: 88px;
    overflow: auto;
    background: var(--panel-2);
    border-radius: 6px;
    padding: 6px 8px;
  }
  .acts {
    display: flex;
    gap: 6px;
    justify-content: flex-end;
    margin-top: auto;
  }
  .waiting {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .waiting li .btn {
    align-self: flex-end;
  }
  .on {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 12px;
  }
  .obj {
    color: var(--ink);
  }
  .mode {
    color: var(--muted);
  }
  .arrow {
    position: relative;
  }
  .arrow span {
    position: absolute;
    left: 6px;
    right: 6px;
    top: 50%;
    border-top: 1.5px dashed color-mix(in srgb, var(--red) 60%, transparent);
  }
  .arrow span::before {
    content: '';
    position: absolute;
    left: -2px;
    top: -5px;
    border: 4.5px solid transparent;
    border-right: 6px solid color-mix(in srgb, var(--red) 70%, transparent);
    border-left: 0;
  }
  h3 {
    display: flex;
    align-items: baseline;
    gap: 9px;
    margin: 10px 0 10px;
    font: 600 13.5px var(--display);
  }
  h3 span {
    font-weight: 400;
    color: var(--muted);
    font-size: 12px;
  }
  h3 .input {
    margin-left: auto;
    width: 220px;
  }
  .table {
    border: 1px solid var(--line);
    border-radius: 10px;
    overflow: hidden;
    --cols: 110px minmax(160px, 1.2fr) minmax(130px, 0.9fr) 90px minmax(160px, 2fr);
  }
  .th,
  .tr {
    display: grid;
    grid-template-columns: var(--cols);
    gap: 12px;
    padding: 7px 14px;
    font-size: 12.5px;
    align-items: start;
  }
  .th {
    background: var(--panel);
    color: var(--muted);
    font-size: 11.5px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    border-bottom: 1px solid var(--line);
  }
  .tr + .tr {
    border-top: 1px solid var(--line-soft);
  }
  .tr:hover {
    background: var(--row-hover);
  }
  .tr.pending {
    background: color-mix(in srgb, var(--yellow) 7%, transparent);
  }
  .tr small {
    display: block;
    color: var(--muted);
    font-size: 11.5px;
    font-family: inherit;
  }
  .tr small.wt {
    color: var(--yellow);
  }
  .tr > span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .q1 {
    white-space: nowrap;
    color: var(--muted);
  }
  .r {
    text-align: right;
  }
  .mut {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 10px;
    padding: 11px 13px;
    margin-bottom: 10px;
  }
  .mut.failing {
    border-color: color-mix(in srgb, var(--red) 50%, var(--line));
  }
  .mhead {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-bottom: 8px;
    font-size: 13px;
  }
  .mut pre {
    margin: 0;
  }
  .fail {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    color: var(--red);
    font-size: 12.5px;
    margin: 8px 0 0;
  }
  .notice {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--panel);
    border: 1px solid var(--line);
    font-size: 13px;
    margin-bottom: 14px;
  }
  .notice p {
    margin: 0;
  }
  .notice.err {
    color: var(--red);
    border-color: color-mix(in srgb, var(--red) 40%, var(--line));
  }
  .calm {
    display: flex;
    gap: 9px;
    align-items: center;
    justify-content: center;
    color: var(--green);
    min-height: 200px;
  }
  .empty {
    display: grid;
    place-items: center;
    min-height: 200px;
    color: var(--muted);
  }
  .empty.err {
    display: flex;
    gap: 8px;
    justify-content: center;
    align-items: center;
    color: var(--red);
  }
  .pad {
    margin: 4px 2px;
  }
  .btn.danger:hover:not(:disabled) {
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
  @media (max-width: 900px) {
    .chain {
      grid-template-columns: 1fr;
    }
    .arrow {
      height: 18px;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .live i,
    .chain {
      animation: none;
    }
  }
</style>
