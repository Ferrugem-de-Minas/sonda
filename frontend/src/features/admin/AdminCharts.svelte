<script lang="ts">
  import { onDestroy } from 'svelte';
  import { locale, tr } from '../../lib/i18n';
  import type { SessionsTab } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import { rpc } from '../../api';
  import { chartPoints, chartSql, chartUnit, readCharts, type ChartPoints, type MetricChart, type Unit } from '../../lib/sql/heavy';

  let { tab }: { tab: SessionsTab } = $props();

  // How many are read at once: a busy server shouldn't feel this screen.
  const TOGETHER = 3;
  const PERIODS: [number, string][] = [
    [900, tr('15 minutos', '15 minutes')],
    [3600, tr('1 hora', '1 hour')],
    [21600, tr('6 horas', '6 hours')],
    [86400, tr('24 horas', '24 hours')],
    [604800, tr('7 dias', '7 days')],
  ];
  // The server sends the names in English.
  const NAMES: Record<string, string> = {
    'Queries/second': tr('Consultas por segundo', 'Queries per second'),
    'CPU Usage (cores)': tr('Processador (núcleos)', 'CPU (cores)'),
    'Queries Running': tr('Consultas rodando', 'Queries running'),
    'Merges Running': tr('Junções de partes rodando', 'Merges running'),
    'Selected Bytes/second': tr('Dados lidos por segundo', 'Data read per second'),
    'IO Wait': tr('Espera do disco (s/s)', 'Disk wait (s/s)'),
    'CPU Wait': tr('Espera do processador (s/s)', 'CPU wait (s/s)'),
    'OS CPU Usage (Userspace)': tr('Processador: programas', 'CPU: programs'),
    'OS CPU Usage (Kernel)': tr('Processador: sistema', 'CPU: system'),
    'Read From Disk': tr('Lido do disco', 'Read from disk'),
    'Read From Filesystem': tr('Lido dos arquivos, com cache', 'Read from files, with cache'),
    'Memory (tracked)': tr('Memória', 'Memory'),
    'Load Average (15 minutes)': tr('Carga média (15 min)', 'Load average (15 min)'),
    'Selected Rows/second': tr('Linhas lidas por segundo', 'Rows read per second'),
    'Inserted Rows/second': tr('Linhas gravadas por segundo', 'Rows inserted per second'),
    'Total MergeTree Parts': tr('Partes das tabelas', 'Table parts'),
    'Max Parts For Partition': tr('Máximo de partes numa partição', 'Most parts in a partition'),
    'Concurrent network connections': tr('Conexões abertas', 'Open connections'),
  };

  interface Drawn extends MetricChart {
    points: ChartPoints | null;
    error: string | null;
  }
  let seconds = $state(3600);
  let charts = $state<Drawn[]>([]);
  let error = $state<string | null>(null);
  let loading = $state(false);
  /** The moment under the pointer, marked in every chart. */
  let at = $state<number | null>(null);
  let turn = 0;

  const lane = (i: number) => `${tab.id}:charts${i}`;
  async function run(sql: string, i = 0) {
    const rs = (await rpc('query', { id: tab.connId, session: lane(i), sql, mode: 'exact', limit: 5000 })).results[0];
    if (!rs) throw new Error(tr('Sem resposta do servidor.', 'No response from the server.'));
    if (rs.error) throw new Error(rs.error.message);
    return rs;
  }
  onDestroy(() => {
    turn++;
    for (let i = 0; i < TOGETHER; i++) void rpc('closeSession', { id: tab.connId, session: lane(i) }).catch(() => {});
  });

  async function load(period: number) {
    const mine = ++turn;
    loading = true;
    try {
      const list = await readCharts((sql) => run(sql));
      if (mine !== turn) return;
      const next: Drawn[] = list.map((c) => ({ ...c, points: null, error: null }));
      const queue = [...next.keys()];
      await Promise.all(
        Array.from({ length: TOGETHER }, async (_, i) => {
          for (let k = queue.shift(); k !== undefined && mine === turn; k = queue.shift()) {
            await run(chartSql(next[k], period), i).then((rs) => (next[k!].points = chartPoints(rs)), (e) => (next[k!].error = String((e as Error).message ?? e)));
          }
        }),
      );
      if (mine !== turn) return;
      charts = next;
      error = null;
    } catch (e) {
      if (mine === turn) error = String((e as Error).message ?? e);
    } finally {
      if (mine === turn) loading = false;
    }
  }
  $effect(() => {
    if (workspace.activeTabId !== tab.id) return;
    const period = seconds;
    void load(period);
    const t = setInterval(() => void load(period), Math.max(15, period / 120) * 1000);
    return () => clearInterval(t);
  });

  const W = 260;
  const H = 64;
  const top = (p: ChartPoints) => Math.max(1e-9, p.series.flatMap((s) => s.values).reduce((a, b) => Math.max(a, b), 0));
  const x = (p: ChartPoints, i: number) => (p.t.length < 2 ? W : (i / (p.t.length - 1)) * W);
  const line = (p: ChartPoints, v: number[]) => v.map((n, i) => `${i ? 'L' : 'M'}${x(p, i).toFixed(1)} ${(H - 2 - (n / top(p)) * (H - 6)).toFixed(1)}`).join('');
  /** The reading closest to a moment. */
  function near(p: ChartPoints, t: number | null) {
    if (t === null) return p.t.length - 1;
    let best = 0;
    for (let i = 1; i < p.t.length; i++) if (Math.abs(p.t[i] - t) < Math.abs(p.t[best] - t)) best = i;
    return best;
  }
  function move(e: PointerEvent, p: ChartPoints) {
    const box = (e.currentTarget as Element).getBoundingClientRect();
    at = p.t[Math.round(Math.min(1, Math.max(0, (e.clientX - box.left) / box.width)) * (p.t.length - 1))];
  }
  const compact = new Intl.NumberFormat(locale, { notation: 'compact', maximumFractionDigits: 1 });
  function show(n: number, unit: Unit) {
    if (unit === 'share') return `${(n * 100).toLocaleString(locale, { maximumFractionDigits: 1 })}%`;
    if (unit === 'number') return n >= 10_000 ? compact.format(n) : n.toLocaleString(locale, { maximumFractionDigits: n < 10 ? 2 : 0 });
    const names = ['B', 'KB', 'MB', 'GB', 'TB'];
    let i = 0;
    while (n >= 1024 && i < names.length - 1) [n, i] = [n / 1024, i + 1];
    return `${n.toLocaleString(locale, { maximumFractionDigits: n < 10 ? 1 : 0 })} ${names[i]}`;
  }
  const clock = (t: number) => new Date(t * 1000).toLocaleString(locale, seconds > 86400 ? { day: '2-digit', month: '2-digit', hour: '2-digit', minute: '2-digit' } : { hour: '2-digit', minute: '2-digit', ...(seconds < 3600 ? { second: '2-digit' as const } : {}) });
</script>

<section>
  <h3>
    {tr('Histórico do servidor', 'Server history')}
    <span>{at === null ? tr('os mesmos gráficos do painel do ClickHouse', "the same charts as ClickHouse's own dashboard") : clock(at)}</span>
    {#if loading}<i class="spin sm"></i>{/if}
    <select class="input" bind:value={seconds} aria-label={tr('Período', 'Period')}>
      {#each PERIODS as [s, label] (s)}<option value={s}>{label}</option>{/each}
    </select>
  </h3>
  {#if error}
    <p class="none">{tr('Não deu para ler o histórico:', "Couldn't read the history:")} {error}</p>
  {:else if charts.length}
    <div class="grid">
      {#each charts as c (c.title)}
        {@const p = c.points}
        {@const unit = chartUnit(c.title)}
        <figure>
          <figcaption>
            <span title={c.title}>{NAMES[c.title] ?? c.title}</span>
            {#if p?.t.length && p.series.length === 1}<b>{show(p.series[0].values[near(p, at)], unit)}</b>{/if}
          </figcaption>
          {#if c.error}
            <p class="none" title={c.error}>{c.error}</p>
          {:else if !p?.t.length}
            <p class="none">{tr('Sem leituras neste período.', 'No readings in this period.')}</p>
          {:else}
            <div class="plot" role="img" aria-label={`${NAMES[c.title] ?? c.title}: ${p.series.map((s) => `${p.series.length > 1 ? s.name + ' ' : ''}${show(s.values[s.values.length - 1], unit)}`).join(', ')}`} onpointermove={(e) => move(e, p)} onpointerleave={() => (at = null)}>
              <svg viewBox="0 0 {W} {H}" preserveAspectRatio="none" aria-hidden="true">
                {#each p.series as s, i (s.name)}
                  {#if p.series.length === 1}<path class="a" d="{line(p, s.values)}L{W} {H}L0 {H}Z" />{/if}
                  <path class="l s{i % 3}" d={line(p, s.values)} />
                {/each}
                {#if at !== null}<line x1={x(p, near(p, at))} x2={x(p, near(p, at))} y1="0" y2={H} />{/if}
              </svg>
            </div>
            <div class="ends"><span>{clock(p.t[0])}</span><span>{tr('pico', 'peak')} {show(top(p) <= 1e-9 ? 0 : top(p), unit)}</span></div>
            {#if p.series.length > 1}
              <ul>
                {#each p.series as s, i (s.name)}<li><i class="s{i % 3}"></i>{s.name.replace(/ Connections$/, '')} <b>{show(s.values[near(p, at)], unit)}</b></li>{/each}
              </ul>
            {/if}
          {/if}
        </figure>
      {/each}
    </div>
  {:else if !loading}
    <p class="none">{tr('Este servidor não descreve gráficos (vêm a partir da versão 23.11).', "This server doesn't describe any charts (they come with version 23.11 and later).")}</p>
  {/if}
</section>

<style>
  h3 { display: flex; align-items: center; gap: 10px; margin: 26px 0 10px; font: 600 13.5px var(--display); }
  h3 span { font: 400 12px var(--font); color: var(--muted); }
  h3 select { margin-left: auto; font-family: var(--font); }
  .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(230px, 1fr)); gap: 10px; }
  figure { margin: 0; padding: 11px 13px 9px; min-width: 0; background: var(--panel); border: 1px solid var(--line); border-radius: 10px; }
  figcaption { display: flex; justify-content: space-between; align-items: baseline; gap: 8px; margin-bottom: 6px; }
  figcaption span { font-size: 12px; color: var(--muted); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  figcaption b { font-size: 15px; white-space: nowrap; font-variant-numeric: tabular-nums; }
  .plot { cursor: crosshair; }
  svg { display: block; width: 100%; height: 64px; border-bottom: 1px solid var(--line); }
  path, line { vector-effect: non-scaling-stroke; }
  .l { fill: none; stroke-width: 1.8; stroke-linejoin: round; stroke: var(--c); }
  .a { fill: color-mix(in srgb, var(--accent) 14%, transparent); }
  line { stroke: var(--muted); stroke-width: 1; }
  .s0 { --c: var(--accent); }
  .s1 { --c: var(--teal); }
  .s2 { --c: var(--yellow); }
  .ends { display: flex; justify-content: space-between; margin-top: 4px; font-size: 11px; color: var(--muted); }
  ul { display: flex; flex-wrap: wrap; gap: 3px 12px; margin: 6px 0 0; padding: 0; list-style: none; font-size: 11.5px; color: var(--ink-2); }
  li i { display: inline-block; width: 9px; height: 3px; margin-right: 5px; vertical-align: middle; border-radius: 2px; background: var(--c); }
  .none { margin: 6px 0; font-size: 12px; color: var(--muted); max-height: 76px; overflow: hidden; }
</style>
