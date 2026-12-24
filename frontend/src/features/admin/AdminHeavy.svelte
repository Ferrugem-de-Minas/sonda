<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { app, type SessionsTab } from '../../state/app.svelte';
  import { rpc } from '../../api';
  import { engineOf, hasHeavy } from './serverSql';
  import { fullText, heavyProblem, readHeavy, type Heavy, type HeavyQuery, type HeavySort } from './heavy';
  import Icon from '../../components/Icon.svelte';

  let { tab }: { tab: SessionsTab } = $props();

  const conn = $derived(app.conn(tab.connId));
  const engine = $derived(engineOf(conn));

  let sort = $state<HeavySort>('total_ms');
  let hours = $state(24);
  let data = $state<Heavy | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let lastRead = $state<Date | null>(null);
  let filter = $state('');
  let opened = $state<string | null>(null);
  let turn = 0;

  const SORTS: [HeavySort, string, string][] = [
    ['total_ms', tr('Tempo total', 'Total time'), tr('O que mais ocupou o servidor, somando todas as vezes', 'What kept the server busiest, adding up every run')],
    ['media_ms', tr('Média', 'Average'), tr('O que demora mais cada vez que roda', 'What takes longest each time it runs')],
    ['vezes', tr('Execuções', 'Executions'), tr('O que roda mais vezes', 'What runs most often')],
    ['lidas', tr('Leitura', 'Reads'), tr('O que mais lê dados', 'What reads the most data')],
  ];
  const PERIODS: [number, string][] = [
    [1, tr('Última hora', 'Last hour')],
    [24, tr('Últimas 24 horas', 'Last 24 hours')],
    [168, tr('Últimos 7 dias', 'Last 7 days')],
    [720, tr('Últimos 30 dias', 'Last 30 days')],
  ];

  async function run(sql: string) {
    const r = await rpc('query', { id: tab.connId, session: tab.id, sql, mode: 'exact', limit: 200 });
    const rs = r.results[0];
    if (!rs) throw new Error(tr('Sem resposta do servidor.', 'No response from the server.'));
    if (rs.error) throw new Error(rs.error.message);
    return rs;
  }

  async function load(by: HeavySort, period: number) {
    if (!hasHeavy(engine)) return;
    const mine = ++turn;
    loading = true;
    try {
      await app.ensureConnected(tab.connId);
      const r = await readHeavy(run, engine, by, period);
      // A newer choice of order or period is already on its way.
      if (mine !== turn) return;
      data = r;
      error = null;
      lastRead = new Date();
    } catch (e) {
      if (mine === turn) error = heavyProblem(engine, String((e as Error).message ?? e));
    } finally {
      if (mine === turn) loading = false;
    }
  }
  $effect(() => void load(sort, hours));

  const list = $derived(data?.kind === 'list' ? data : null);
  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return (list?.queries ?? []).filter((h) => !q || [h.text, h.user, h.database].some((v) => v.toLowerCase().includes(q)));
  });
  const whole = $derived((list?.queries ?? []).reduce((a, q) => a + q.totalMs, 0));

  const compact = new Intl.NumberFormat(locale, { notation: 'compact', maximumFractionDigits: 1 });
  const count = (n: number | null) => (n == null ? '—' : n < 10_000 ? Math.round(n).toLocaleString(locale) : compact.format(n));
  const digits = (n: number, d: number) => n.toLocaleString(locale, { maximumFractionDigits: d });
  function time(ms: number | null) {
    if (ms == null) return '—';
    if (ms < 1000) return `${digits(ms, ms < 10 ? 2 : 0)} ms`;
    const s = ms / 1000;
    if (s < 60) return `${digits(s, 1)} s`;
    if (s < 3600) return `${Math.floor(s / 60)} min ${Math.floor(s % 60)} s`;
    return `${Math.floor(s / 3600)} h ${Math.floor((s % 3600) / 60)} min`;
  }
  const share = (q: HeavyQuery) => (whole > 0 ? (q.totalMs / whole) * 100 : 0);
  const readLabel = $derived(engine === 'mysql' || engine === 'clickhouse' ? tr('Linhas lidas', 'Rows read') : tr('Blocos lidos', 'Blocks read'));

  function whyNot(q: HeavyQuery) {
    if (q.plannable) return tr('Mostra como o banco executa, sem rodar a consulta', 'Shows how the database runs it, without running the query');
    if (engine === 'postgres' && q.database && q.database !== conn?.database) return tr(`Rodou no banco "${q.database}": conecte nele para ver o plano`, `It ran in the database "${q.database}": connect to it to see the plan`);
    if (engine === 'postgres' && /\$\d/.test(q.text)) return tr('Os valores não ficam guardados: abra no editor e troque $1, $2… por valores reais', "The values aren't kept: open it in the editor and replace $1, $2… with real values");
    return tr('O servidor não guarda o bastante deste comando para montar o plano', "The server doesn't keep enough of this command to build the plan");
  }

  async function send(q: HeavyQuery, plan: boolean) {
    try {
      const sql = await fullText(run, engine, q);
      app.newSqlTab(tab.connId, sql, engine === 'mysql' || engine === 'clickhouse' ? q.database || null : null);
      // The tab as the screen sees it, so that the plan shows up.
      const t = app.activeTab;
      if (plan && t?.kind === 'sql') await app.explain(t, sql, false);
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    }
  }

  function turnOn(sql: string) {
    app.confirm({
      title: tr('Começar a contar as consultas?', 'Start counting queries?'),
      body: tr('Cria a extensão pg_stat_statements neste banco. Ela já vem com o PostgreSQL e não muda nenhuma tabela.', 'Creates the pg_stat_statements extension in this database. It comes with PostgreSQL and changes no table.'),
      sql,
      buttons: [
        {
          label: tr('Criar extensão', 'Create extension'),
          tone: 'primary',
          action: async () => {
            try {
              await run(sql);
              await load(sort, hours);
            } catch (e) {
              app.notify(String((e as Error).message ?? e), 'error');
            }
          },
        },
      ],
    });
  }
</script>

{#snippet code(sql: string)}
  <div class="code">
    <pre class="mono">{sql}</pre>
    <button class="btn sm ghost" onclick={() => navigator.clipboard.writeText(sql).then(() => app.notify(tr('Copiado.', 'Copied.'), 'ok'))}><Icon name="copy" size={13} />{tr('Copiar', 'Copy')}</button>
  </div>
{/snippet}

<div class="heavy">
  <div class="bar">
    <div class="sorts" role="group" aria-label={tr('Ordenar por', 'Sort by')}>
      {#each SORTS as [id, label, hint] (id)}
        <button class:on={sort === id} aria-pressed={sort === id} title={hint} onclick={() => (sort = id)}>{label}</button>
      {/each}
    </div>
    {#if list?.byPeriod}
      <select class="input" bind:value={hours} aria-label={tr('Período', 'Period')}>
        {#each PERIODS as [h, label] (h)}<option value={h}>{label}</option>{/each}
      </select>
    {/if}
    <span class="grow"></span>
    <input class="input" placeholder={tr('Filtrar por texto, usuário…', 'Filter by text, user…')} bind:value={filter} aria-label={tr('Filtrar consultas', 'Filter queries')} />
    <button class="btn" onclick={() => load(sort, hours)} disabled={loading}><Icon name="refresh" size={14} />{tr('Atualizar', 'Refresh')}</button>
  </div>

  <div class="scroll scroll-thin" class:busy={loading && data}>
    {#if error}
      <div class="notice err"><Icon name="warn" size={15} /><p>{error}</p></div>
    {:else if !data}
      <div class="empty"><span class="spin"></span></div>
    {:else if data.kind === 'off'}
      <div class="off">
        <h3>{tr('O servidor ainda não conta as consultas', "The server isn't counting queries yet")}</h3>
        {#if data.why === 'create'}
          <p>{tr('Falta só criar a extensão pg_stat_statements neste banco.', 'All that is missing is the pg_stat_statements extension in this database.')}</p>
          {@render code(data.sql)}
          {#if !conn?.readOnly}<button class="btn primary" onclick={() => data?.kind === 'off' && turnOn(data.sql)}>{tr('Criar extensão', 'Create extension')}</button>{/if}
        {:else if data.why === 'config'}
          <p>{tr('No PostgreSQL quem conta é a extensão pg_stat_statements, que precisa ser carregada quando o servidor liga.', 'In PostgreSQL the counting is done by the pg_stat_statements extension, which must be loaded when the server starts.')}</p>
          <ol>
            <li>
              {#if data.sql}{tr('Rode com uma conta de administrador:', 'Run with an administrator account:')}{@render code(data.sql)}
              {:else}{tr('Peça a quem cuida do servidor para acrescentar pg_stat_statements em shared_preload_libraries, sem tirar o que já está lá. Em nuvens como RDS isso fica no grupo de parâmetros.', 'Ask whoever manages the server to add pg_stat_statements to shared_preload_libraries, keeping what is already there. In clouds such as RDS it is in the parameter group.')}{/if}
            </li>
            <li>{tr('Reinicie o PostgreSQL.', 'Restart PostgreSQL.')}</li>
            {#if data.after}<li>{tr('Crie a extensão neste banco:', 'Create the extension in this database:')}{@render code(data.after)}</li>{/if}
          </ol>
        {:else if data.why === 'missing'}
          <p>{tr('A extensão pg_stat_statements não está instalada no servidor. Ela vem no pacote postgresql-contrib.', "The pg_stat_statements extension isn't installed on the server. It comes in the postgresql-contrib package.")}</p>
        {:else if data.why === 'performance_schema'}
          <p>{tr('O performance_schema está desligado. Ligue no arquivo de configuração e reinicie o servidor:', 'performance_schema is off. Turn it on in the configuration file and restart the server:')}</p>
          {@render code(data.sql)}
        {:else}
          <p>{tr('A tabela system.query_log não existe: ou o registro está desligado na configuração, ou nenhuma consulta foi gravada ainda. O ClickHouse grava a cada poucos segundos.', "The system.query_log table doesn't exist: either the log is off in the configuration, or no query was written yet. ClickHouse writes every few seconds.")}</p>
        {/if}
      </div>
    {:else if shown.length === 0}
      <div class="empty"><p>{data.queries.length ? tr('Nada com esse filtro.', 'Nothing with this filter.') : tr('Nenhuma consulta contada neste período.', 'No queries counted in this period.')}</p></div>
    {:else}
      {#if data.hidden}
        <div class="notice"><Icon name="info" size={15} /><p>{tr('O texto das consultas de outros usuários está escondido. Para ver, peça: GRANT pg_read_all_stats TO sua_conta.', "The text of other users' queries is hidden. To see it, ask for: GRANT pg_read_all_stats TO your_account.")}</p></div>
      {/if}
      <div class="table">
        <div class="th">
          <span>{tr('Consulta', 'Query')}</span>
          <span class="r" class:by={sort === 'total_ms'}>{tr('Tempo total', 'Total time')}</span>
          <span class="r" class:by={sort === 'media_ms'}>{tr('Média', 'Average')}</span>
          <span class="r" class:by={sort === 'vezes'}>{tr('Execuções', 'Executions')}</span>
          <span class="r" class:by={sort === 'lidas'}>{readLabel}</span>
        </div>
        {#each shown as q, i (`${q.id}:${q.user}:${q.database}:${i}`)}
          {@const key = `${q.id}:${q.user}:${q.database}`}
          <div class="item" class:open={opened === key}>
            <button class="tr" aria-expanded={opened === key} onclick={() => (opened = opened === key ? null : key)}>
              <span class="q">
                <span class="mono text">{q.text.replace(/\s+/g, ' ')}</span>
                <span class="meta">
                  {[q.user, q.database].filter(Boolean).join(' · ')}
                  {#if q.noIndex}<b class="flag"><Icon name="warn" size={12} />{tr('sem índice', 'no index')}</b>{/if}
                  {#if q.errors}<b class="flag"><Icon name="warn" size={12} />{count(q.errors)} {q.errors === 1 ? tr('erro', 'error') : tr('erros', 'errors')}</b>{/if}
                </span>
              </span>
              <span class="r total" title={tr('Parte do tempo somado das consultas desta lista', 'Share of the time of all queries in this list')}>
                <b>{time(q.totalMs)}</b>
                <span class="meter"><i style:width="{share(q)}%"></i></span>
                <small>{digits(share(q), 1)}%</small>
              </span>
              <span class="r">{time(q.meanMs)}{#if q.maxMs != null}<small>{tr('máx.', 'max.')} {time(q.maxMs)}</small>{/if}</span>
              <span class="r">{count(q.calls)}</span>
              <span class="r">{count(q.read)}{#if q.read != null && q.calls > 1}<small>{count(q.read / q.calls)} {tr('por vez', 'each')}</small>{/if}</span>
            </button>
            {#if opened === key}
              <div class="more">
                <pre class="mono scroll-thin">{q.sample ?? q.text}</pre>
                <div class="facts">
                  {#if q.rows != null}<span>{tr('Linhas devolvidas ou mudadas', 'Rows returned or changed')}: <b>{count(q.rows)}</b></span>{/if}
                  {#if q.memory != null}<span>{tr('Pico de memória', 'Peak memory')}: <b>{digits(q.memory / 1048576, 1)} MB</b></span>{/if}
                  {#if q.last}<span>{tr('Última vez', 'Last run')}: <b>{q.last}</b> {tr('(hora do servidor)', '(server time)')}</span>{/if}
                  <span class="grow"></span>
                  <button class="btn sm" onclick={() => send(q, false)}>{tr('Abrir no editor', 'Open in editor')}</button>
                  <button class="btn sm primary" disabled={!q.plannable} title={whyNot(q)} onclick={() => send(q, true)}><Icon name="plan" size={13} />{tr('Ver plano', 'See plan')}</button>
                </div>
                {#if !q.plannable}<p class="why">{whyNot(q)}.</p>{/if}
              </div>
            {/if}
          </div>
        {/each}
      </div>
    {/if}
  </div>

  <footer>
    {#if lastRead}<span>{tr('Lido às', 'Read at')} {lastRead.toLocaleTimeString(locale)}</span>{/if}
    {#if list}
      <span>
        {#if list.store}{tr('Contado pelo Query Store do banco', "Counted by the database's Query Store")}
        {:else if list.byPeriod}{tr('Contado pelo system.query_log', 'Counted by system.query_log')}
        {:else if engine === 'postgres' || engine === 'mysql'}{tr('Contado desde a última vez que as estatísticas foram zeradas', 'Counted since the statistics were last reset')}
        {:else}{tr('Só o que ainda está na memória do servidor', "Only what is still in the server's memory")}{/if}
      </span>
      <span class="grow"></span>
      <span>{shown.length} {shown.length === 1 ? tr('consulta', 'query') : tr('consultas', 'queries')}</span>
    {/if}
  </footer>
</div>

<style>
  .heavy { display: flex; flex-direction: column; min-height: 0; height: 100%; }
  .bar { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; padding: 10px 16px; border-bottom: 1px solid var(--line); }
  .grow { flex: 1; }
  .bar input { width: 220px; }
  .sorts { display: inline-flex; border: 1px solid var(--line); border-radius: 7px; overflow: hidden; }
  .sorts button { height: 30px; padding: 0 12px; border: 0; background: none; color: var(--muted); font: inherit; font-size: 13px; cursor: pointer; transition: background 0.12s, color 0.12s; }
  .sorts button + button { border-left: 1px solid var(--line); }
  .sorts button:hover { background: var(--row-hover); color: var(--ink); }
  .sorts button.on { background: var(--accent-soft); color: var(--ink); font-weight: 600; }
  .sorts button:focus-visible, .tr:focus-visible { outline: 2px solid var(--accent); outline-offset: -2px; }
  .scroll { flex: 1; min-height: 0; overflow: auto; padding: 16px 20px 20px; transition: opacity 0.15s; }
  .scroll.busy { opacity: 0.6; }
  .table { border: 1px solid var(--line); border-radius: 10px; overflow: hidden; --cols: minmax(220px, 1fr) 130px 104px 92px 104px; }
  .th, .tr { display: grid; grid-template-columns: var(--cols); gap: 14px; padding: 9px 14px; width: 100%; text-align: left; }
  .th { background: var(--panel); color: var(--muted); font-size: 12px; border-bottom: 1px solid var(--line); }
  .th .by { color: var(--ink); font-weight: 600; }
  .item + .item { border-top: 1px solid var(--line-soft); }
  .item.open { background: var(--panel); }
  .tr { border: 0; background: none; color: var(--ink); font: inherit; font-size: 13px; cursor: pointer; align-items: start; }
  .tr:hover { background: var(--row-hover); }
  .r { text-align: right; font-variant-numeric: tabular-nums; min-width: 0; }
  .r small { display: block; color: var(--muted); font-size: 11.5px; }
  .q { min-width: 0; display: flex; flex-direction: column; gap: 3px; }
  .text { font-size: 12.5px; line-height: 1.45; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; }
  .meta { display: flex; flex-wrap: wrap; gap: 2px 10px; font-size: 11.5px; color: var(--muted); }
  .flag { display: inline-flex; align-items: center; gap: 4px; color: var(--yellow); font-weight: 500; }
  .meter { display: block; height: 4px; margin: 5px 0 3px; border-radius: 2px; background: var(--panel-3); overflow: hidden; }
  .meter i { display: block; height: 100%; border-radius: 2px; background: var(--accent); }
  .more { padding: 0 14px 12px; }
  .more pre { margin: 0 0 10px; padding: 10px 12px; max-height: 260px; overflow: auto; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 12.5px; line-height: 1.5; border-radius: 7px; background: var(--panel-2); color: var(--ink-2); user-select: text; }
  .facts { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 18px; font-size: 12.5px; color: var(--muted); }
  .facts b { color: var(--ink); font-weight: 600; }
  .why { margin: 8px 0 0; text-align: right; font-size: 12px; color: var(--muted); }
  .notice { display: flex; gap: 8px; align-items: flex-start; padding: 10px 12px; margin-bottom: 14px; border: 1px solid var(--line); border-radius: 8px; background: var(--panel); font-size: 13px; }
  .notice p { margin: 0; user-select: text; }
  .notice.err { color: var(--red); border-color: color-mix(in srgb, var(--red) 40%, var(--line)); }
  .empty { display: grid; place-items: center; min-height: 200px; color: var(--muted); }
  .off { max-width: 660px; margin: 24px auto; font-size: 13.5px; line-height: 1.55; color: var(--ink-2); }
  .off h3 { margin: 0 0 8px; font: 600 16px var(--display); color: var(--ink); }
  .off p { margin: 0 0 12px; }
  .off ol { margin: 0; padding-left: 20px; }
  .off li { margin-bottom: 12px; }
  .code { display: flex; align-items: flex-start; gap: 8px; margin: 8px 0 12px; padding: 8px 8px 8px 12px; border: 1px solid var(--line); border-radius: 8px; background: var(--panel); }
  .code pre { flex: 1; min-width: 0; margin: 4px 0; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 12.5px; color: var(--ink); user-select: text; }
  footer { display: flex; flex-wrap: wrap; gap: 4px 14px; align-items: center; padding: 7px 16px; border-top: 1px solid var(--line); font-size: 12px; color: var(--muted); }
</style>
