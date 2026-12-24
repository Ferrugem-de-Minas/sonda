<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { connections } from '../../state/connections.svelte';
  import type { SessionsTab } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import { rpc } from '../../api';
  import type { ServerStats } from '../../api/generated/ServerStats';
  import type { Metric } from '../../api/generated/Metric';
  import Icon from '../../components/Icon.svelte';
  import AdminCharts from './AdminCharts.svelte';
  import { engineOf, hasCharts } from '../../lib/sql/serverSql';

  let { tab }: { tab: SessionsTab } = $props();

  const KEEP = 60;
  const EVERY = 2000;
  /** Sizes and settings hardly change, and adding up the sizes makes a big server work. */
  const WHOLE_EVERY = 60_000;

  interface Sample {
    t: number;
    v: Record<string, number>;
  }
  let stats = $state<ServerStats | null>(null);
  let samples = $state<Sample[]>([]);
  let error = $state<string | null>(null);
  let busy = false;
  let wholeAt = -Infinity;
  let paused = $state(false);
  let settingFilter = $state('');

  async function load() {
    if (busy) return;
    busy = true;
    try {
      await connections.ensureConnected(tab.connId);
      const live = !!stats && performance.now() - wholeAt < WHOLE_EVERY;
      const s = await rpc('serverStats', { id: tab.connId, live });
      if (!live) wholeAt = performance.now();
      stats = live && stats ? { ...s, sizes: stats.sizes, settings: stats.settings } : s;
      error = null;
      const v: Record<string, number> = {};
      for (const m of s.metrics) v[m.key] = m.value;
      samples = [...samples.slice(-(KEEP - 1)), { t: performance.now(), v }];
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      busy = false;
    }
  }

  // Reads now, then every 2 s (sizes and settings, once a minute) while this tab and section are on screen.
  $effect(() => {
    if (workspace.activeTabId !== tab.id || paused) return;
    void load();
    const t = setInterval(() => void load(), EVERY);
    return () => clearInterval(t);
  });

  /** Per-second rates between consecutive samples, oldest first. */
  function rates(key: string): number[] {
    const out: number[] = [];
    for (let i = 1; i < samples.length; i++) {
      const a = samples[i - 1];
      const b = samples[i];
      const dt = (b.t - a.t) / 1000;
      const d = (b.v[key] ?? 0) - (a.v[key] ?? 0);
      // A counter that went down means the server restarted or the stats were reset.
      out.push(dt > 0 && d >= 0 ? d / dt : 0);
    }
    return out;
  }
  const values = (key: string) => samples.map((s) => s.v[key] ?? 0);
  const metric = (key: string) => stats?.metrics.find((m) => m.key === key);

  const nf = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 });
  const nf0 = new Intl.NumberFormat(locale, { maximumFractionDigits: 0 });
  function bytes(n: number) {
    const u = ['B', 'KB', 'MB', 'GB', 'TB'];
    let i = 0;
    while (Math.abs(n) >= 1024 && i < u.length - 1) {
      n /= 1024;
      i++;
    }
    return `${i === 0 ? nf0.format(n) : nf.format(n)} ${u[i]}`;
  }
  function count(n: number) {
    if (Math.abs(n) >= 1e9) return `${nf.format(n / 1e9)} bi`;
    if (Math.abs(n) >= 1e6) return `${nf.format(n / 1e6)} mi`;
    if (Math.abs(n) >= 1e4) return tr(`${nf.format(n / 1e3)} mil`, `${nf.format(n / 1e3)}K`);
    return n < 10 && n % 1 ? nf.format(n) : nf0.format(n);
  }
  const show = (m: Metric, n: number) => (m.unit === 'bytes' ? bytes(n) : m.unit === 'seconds' ? `${nf.format(n)} s` : count(n));
  function uptime(s: number) {
    const d = Math.floor(s / 86400);
    const h = Math.floor((s % 86400) / 3600);
    const m = Math.floor((s % 3600) / 60);
    if (d) return `${d} d ${h} h`;
    if (h) return `${h} h ${m} min`;
    return `${m} min`;
  }

  // The big numbers up top; everything else goes in the grid below.
  const HERO = ['connections', 'active', 'waiting_locks', 'memory', 'file_size'];
  const heroes = $derived((stats?.metrics ?? []).filter((m) => HERO.includes(m.key)));
  const rest = $derived((stats?.metrics ?? []).filter((m) => !HERO.includes(m.key) && m.key !== 'cache_miss'));

  // Share of reads served from memory, over the last interval when there is one.
  const cache = $derived.by(() => {
    const hit = metric('cache_hit');
    const miss = metric('cache_miss');
    if (!hit || !miss) return null;
    const h = rates('cache_hit');
    const m = rates('cache_miss');
    const lh = h.at(-1) ?? 0;
    const lm = m.at(-1) ?? 0;
    const recent = lh + lm > 0 ? lh / (lh + lm) : null;
    const total = hit.value + miss.value > 0 ? hit.value / (hit.value + miss.value) : null;
    const trend = h.map((x, i) => (x + m[i] > 0 ? (x / (x + m[i])) * 100 : 100));
    return { recent, total, trend };
  });

  function path(points: number[], w = 120, h = 34, floor0 = true) {
    if (points.length < 2) return { line: '', area: '' };
    const max = Math.max(...points, floor0 ? 0 : -Infinity);
    const min = floor0 ? 0 : Math.min(...points);
    const span = max - min || 1;
    const step = w / (KEEP - 1);
    const x0 = w - step * (points.length - 1);
    const xy = points.map((p, i) => [x0 + i * step, h - 2 - ((p - min) / span) * (h - 4)]);
    const line = xy.map(([x, y], i) => `${i ? 'L' : 'M'}${x.toFixed(1)} ${y.toFixed(1)}`).join('');
    return { line, area: `${line}L${xy.at(-1)![0].toFixed(1)} ${h}L${xy[0][0].toFixed(1)} ${h}Z` };
  }

  const maxSize = $derived(Math.max(1, ...(stats?.sizes ?? []).map((s) => s.bytes)));
  const settings = $derived.by(() => {
    const q = settingFilter.trim().toLowerCase();
    return (stats?.settings ?? []).filter(([k, v]) => !q || k.toLowerCase().includes(q) || v.toLowerCase().includes(q));
  });
  const conns = $derived(metric('connections'));
  const lastRead = $derived(samples.length ? new Date() : null);
</script>

<div class="panel scroll-thin">
  {#if error && !stats}
    <div class="empty err"><Icon name="warn" size={16} /><p>{error}</p></div>
  {:else if !stats}
    <div class="empty"><span class="spin"></span></div>
  {:else}
    <section class="heroes">
      {#each heroes as m (m.key)}
        {@const pts = values(m.key)}
        {@const p = path(pts)}
        {@const alarm = m.key === 'waiting_locks' && m.value > 0}
        <div class="hero" class:alarm>
          <span class="lbl" title={m.label}>{m.label}</span>
          <span class="big mono">
            {show(m, m.value)}{#if m.key === 'connections' && stats.maxConnections}<small> {tr('de', 'of')} {nf0.format(stats.maxConnections)}</small>{/if}
          </span>
          {#if m.key === 'connections' && stats.maxConnections}
            <span class="meter"><i style:width="{Math.min(100, (m.value / stats.maxConnections) * 100)}%"></i></span>
          {:else}
            <svg viewBox="0 0 120 34" preserveAspectRatio="none" aria-hidden="true"><path class="a" d={p.area} /><path class="l" d={p.line} /></svg>
          {/if}
          {#if alarm}
            <button class="btn sm" onclick={() => (tab.view = 'travas')}>{tr('Ver quem espera', 'See who is waiting')}</button>
          {/if}
        </div>
      {/each}
      {#if cache}
        {@const p = path(cache.trend, 120, 34, false)}
        <div class="hero" class:warnish={(cache.recent ?? cache.total ?? 1) < 0.9}>
          <span class="lbl">{tr('Leituras do cache', 'Cache reads')}</span>
          <span class="big mono">{cache.recent != null ? nf.format(cache.recent * 100) : cache.total != null ? nf.format(cache.total * 100) : '—'}<small>%</small></span>
          <svg viewBox="0 0 120 34" preserveAspectRatio="none" aria-hidden="true"><path class="a" d={p.area} /><path class="l" d={p.line} /></svg>
          {#if cache.total != null}<span class="sub">{nf.format(cache.total * 100)}{tr('% desde que o servidor ligou', '% since the server started')}</span>{/if}
        </div>
      {/if}
      {#if stats.uptimeSecs != null}
        <div class="hero">
          <span class="lbl">{tr('No ar há', 'Up for')}</span>
          <span class="big">{uptime(stats.uptimeSecs)}</span>
          <span class="sub ver" title={stats.version}>{stats.version}</span>
        </div>
      {:else}
        <div class="hero">
          <span class="lbl">{tr('Versão', 'Version')}</span>
          <span class="big ver2">{stats.version}</span>
        </div>
      {/if}
    </section>

    {#if rest.length}
      <h3>{tr('Ritmo', 'Throughput')} <span>{tr('por segundo, nas últimas leituras', 'per second, over the last readings')}</span></h3>
      <section class="grid">
        {#each rest as m (m.key)}
          {@const pts = m.counter ? rates(m.key) : values(m.key)}
          {@const p = path(pts)}
          {@const now = m.counter ? (pts.at(-1) ?? null) : m.value}
          <div class="card" class:quiet={m.counter && !pts.some((x) => x > 0)}>
            <div class="top">
              <span class="lbl" title={m.label}>{m.label}</span>
              <span class="val mono">{now == null ? '…' : show(m, now)}{#if m.counter && now != null}<small>/s</small>{/if}</span>
            </div>
            <svg viewBox="0 0 120 34" preserveAspectRatio="none" aria-hidden="true"><path class="a" d={p.area} /><path class="l" d={p.line} /></svg>
            {#if m.counter}<span class="sub">{show(m, m.value)} {tr('no total', 'in total')}</span>{/if}
          </div>
        {/each}
      </section>
    {/if}

    <div class="cols">
      {#if stats.sizes.length}
        <section class="box">
          <h3>{tr('Espaço', 'Space')} <span>{stats.sizes.length} {stats.sizes.length === 1 ? tr('item', 'item') : tr('itens', 'items')}</span></h3>
          <ul class="sizes">
            {#each stats.sizes as s (s.name)}
              <li>
                <span class="nm mono" title={s.name}>{s.name}</span>
                <span class="bar"><i style:width="{Math.max(1.5, (s.bytes / maxSize) * 100)}%"></i></span>
                <span class="mono sz">{bytes(s.bytes)}</span>
              </li>
            {/each}
          </ul>
        </section>
      {/if}
      {#if stats.settings.length}
        <section class="box">
          <h3>
            {tr('Configuração', 'Configuration')}
            <input class="input sm" placeholder={tr('Filtrar…', 'Filter…')} bind:value={settingFilter} aria-label={tr('Filtrar configurações', 'Filter settings')} />
          </h3>
          <dl class="settings">
            {#each settings as [k, v] (k)}
              <dt class="mono">{k}</dt>
              <dd class="mono">{v}</dd>
            {:else}
              <p class="none">{tr('Nada com esse filtro.', 'Nothing with this filter.')}</p>
            {/each}
          </dl>
        </section>
      {/if}
    </div>

    {#if hasCharts(engineOf(connections.get(tab.connId)))}<AdminCharts {tab} />{/if}

    {#if stats.notes.length}
      <ul class="notes">
        {#each stats.notes as n (n)}<li><Icon name="info" size={14} />{n}</li>{/each}
      </ul>
    {/if}
  {/if}
</div>
<footer>
  {#if lastRead}<span>{tr('Lido às', 'Read at')} {lastRead.toLocaleTimeString(locale)}</span>{/if}
  {#if error && stats}<span class="errline"><Icon name="warn" size={13} />{error}</span>{/if}
  <span class="grow"></span>
  {#if !paused}<span class="live"><i></i>{tr('lendo a cada 2 s', 'reading every 2 s')}</span>{/if}
  <button class="btn sm ghost" onclick={() => (paused = !paused)}>{paused ? tr('Retomar', 'Resume') : tr('Pausar', 'Pause')}</button>
</footer>

<style>
  .panel {
    overflow: auto;
    padding: 18px 20px 24px;
  }
  .heroes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 12px;
  }
  .hero,
  .card,
  .box {
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 10px;
  }
  .hero {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 14px 15px 12px;
    min-width: 0;
    position: relative;
  }
  .hero.alarm {
    border-color: color-mix(in srgb, var(--red) 55%, var(--line));
    background: color-mix(in srgb, var(--red) 7%, var(--panel));
  }
  .hero.alarm .big {
    color: var(--red);
  }
  .hero.warnish .big {
    color: var(--yellow);
  }
  .lbl {
    font-size: 12px;
    color: var(--muted);
  }
  .big {
    font: 600 26px/1.1 var(--display);
    letter-spacing: -0.01em;
  }
  .big small {
    font-size: 14px;
    font-weight: 500;
    color: var(--muted);
  }
  .ver2 {
    font-size: 15px;
    line-height: 1.35;
  }
  .sub {
    font-size: 11.5px;
    color: var(--muted);
  }
  .ver {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  svg {
    width: 100%;
    height: 34px;
    display: block;
    overflow: visible;
  }
  path.l {
    fill: none;
    stroke: var(--accent);
    stroke-width: 1.6;
    vector-effect: non-scaling-stroke;
    stroke-linejoin: round;
  }
  path.a {
    fill: color-mix(in srgb, var(--accent) 14%, transparent);
  }
  .alarm path.l {
    stroke: var(--red);
  }
  .meter {
    height: 6px;
    border-radius: 3px;
    background: var(--panel-3);
    overflow: hidden;
    margin: 14px 0;
  }
  .meter i {
    display: block;
    height: 100%;
    background: var(--teal);
    border-radius: 3px;
    transition: width 0.4s ease;
  }
  h3 {
    display: flex;
    align-items: baseline;
    gap: 10px;
    margin: 26px 0 10px;
    font: 600 13.5px var(--display);
  }
  h3 span {
    font: 400 12px var(--body, inherit);
    color: var(--muted);
  }
  h3 .input {
    margin-left: auto;
    width: 170px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 10px;
  }
  .card {
    padding: 11px 13px 10px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .card.quiet path.l {
    stroke: var(--faint);
  }
  .card.quiet path.a {
    fill: transparent;
  }
  .top {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    gap: 8px;
  }
  .top .lbl {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .val {
    font-size: 15px;
    font-weight: 600;
    white-space: nowrap;
  }
  .val small {
    font-size: 11px;
    color: var(--muted);
    font-weight: 400;
  }
  .cols {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(340px, 1fr));
    gap: 14px;
    margin-top: 12px;
    align-items: start;
  }
  .box {
    padding: 2px 16px 14px;
    min-width: 0;
  }
  .box h3 {
    margin: 12px 0 10px;
  }
  .sizes {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 7px;
    max-height: 320px;
    overflow: auto;
  }
  .sizes li {
    display: grid;
    grid-template-columns: minmax(90px, 170px) 1fr 80px;
    gap: 10px;
    align-items: center;
    font-size: 12.5px;
  }
  .nm {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bar {
    height: 8px;
    background: var(--panel-3);
    border-radius: 4px;
    overflow: hidden;
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--accent);
    border-radius: 4px;
    opacity: 0.85;
  }
  .sz {
    text-align: right;
    color: var(--muted);
  }
  .settings {
    display: grid;
    grid-template-columns: minmax(140px, auto) 1fr;
    gap: 5px 16px;
    margin: 0;
    font-size: 12.5px;
    max-height: 320px;
    overflow: auto;
  }
  dt {
    color: var(--muted);
  }
  dd {
    margin: 0;
    word-break: break-word;
  }
  .none {
    grid-column: 1 / -1;
    color: var(--muted);
    margin: 4px 0;
  }
  .notes {
    list-style: none;
    padding: 0;
    margin: 18px 0 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .notes li {
    display: flex;
    gap: 7px;
    align-items: center;
  }
  .empty {
    display: grid;
    place-items: center;
    color: var(--muted);
    min-height: 240px;
  }
  .empty.err {
    display: flex;
    justify-content: center;
    align-items: center;
    gap: 8px;
    color: var(--red);
  }
  footer {
    flex: 0 0 auto !important;
    display: flex;
    gap: 14px;
    align-items: center;
    padding: 5px 12px 5px 16px;
    border-top: 1px solid var(--line);
    font-size: 12px;
    color: var(--muted);
  }
  .errline {
    display: inline-flex;
    gap: 5px;
    align-items: center;
    color: var(--red);
  }
  .grow {
    flex: 1;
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
  @media (prefers-reduced-motion: reduce) {
    .live i {
      animation: none;
    }
    .meter i {
      transition: none;
    }
  }
</style>
