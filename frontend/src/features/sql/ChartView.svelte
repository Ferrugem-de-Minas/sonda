<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { ui } from '../../state/ui.svelte';
  import type { Cell, ColumnInfo } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import { build, guess, MAX_SERIES, ticks, type ChartKind, type ChartSpec, type Summary } from '../../lib/chartData';

  let { columns, rows, truncated = false, title = '', spec = $bindable(null), bare = false }: { columns: ColumnInfo[]; rows: Cell[][]; truncated?: boolean; title?: string; spec?: ChartSpec | null; bare?: boolean } = $props();

  const KINDS: [ChartKind, string][] = [
    ['column', tr('Colunas', 'Columns')],
    ['bar', tr('Barras', 'Bars')],
    ['line', tr('Linha', 'Line')],
    ['area', tr('Área', 'Area')],
    ['scatter', tr('Dispersão', 'Scatter')],
  ];
  const SUMS: [Summary, string][] = [
    ['none', tr('Cada linha', 'Each row')],
    ['sum', tr('Soma', 'Sum')],
    ['avg', tr('Média', 'Average')],
    ['count', tr('Contagem', 'Count')],
    ['min', tr('Mínimo', 'Minimum')],
    ['max', tr('Máximo', 'Maximum')],
  ];
  // A saved choice only serves while the columns it names are there.
  const fits = (s: ChartSpec | null) => !!s && s.x < columns.length && s.ys.length > 0 && s.ys.every((y) => columns[y]?.kind === 'number');
  const use = $derived<ChartSpec | null>(fits(spec) ? spec : guess(columns, rows));
  const set = (part: Partial<ChartSpec>) => use && (spec = { ...use, ...part });
  const numeric = $derived(columns.map((c, i) => ({ c, i })).filter((x) => x.c.kind === 'number'));
  const data = $derived(use ? build(columns, rows, use) : null);

  let w = $state(700);
  let h = $state(360);
  let svg: SVGSVGElement | undefined = $state();
  let hover = $state<number | null>(null);

  const compact = $derived(new Intl.NumberFormat(locale, { notation: 'compact', maximumFractionDigits: 1 }));
  const full = (n: number | null) => (n === null ? '—' : n.toLocaleString(locale, { maximumFractionDigits: 4 }));
  const tick = (n: number) => (Math.abs(n) >= 10_000 ? compact.format(n) : n.toLocaleString(locale, { maximumFractionDigits: 6 }));
  const clip = (s: string, n: number) => (s.length > n ? s.slice(0, n - 1) + '…' : s);

  const flat = $derived(use?.kind === 'bar');
  const area = $derived.by(() => {
    if (!data || !use) return null;
    const vals = data.series.flatMap((s) => s.values).filter((v): v is number => v !== null);
    const line = use.kind === 'line' || use.kind === 'scatter';
    const lo = vals.reduce((a, b) => Math.min(a, b), line && vals.length ? Infinity : 0);
    const hi = vals.reduce((a, b) => Math.max(a, b), line && vals.length ? -Infinity : 0);
    const vt = ticks(lo, hi, flat ? Math.max(2, Math.floor(w / 130)) : 5);
    const left = flat ? Math.min(w * 0.32, 14 + Math.max(...data.labels.map((l) => Math.min(l.length, 26)), 1) * 6.6) : 16 + Math.max(...vt.map((t) => tick(t).length)) * 6.8;
    const box = { l: left, r: w - (flat ? 56 : 18), t: 14, b: h - 30 };
    const [v0, v1] = [vt[0], vt[vt.length - 1]];
    const v = (n: number) => (flat ? box.l + ((n - v0) / (v1 - v0)) * (box.r - box.l) : box.b - ((n - v0) / (v1 - v0)) * (box.b - box.t));
    const n = data.labels.length;
    const span = flat ? box.b - box.t : box.r - box.l;
    const band = span / Math.max(1, n);
    let xt: number[] = [];
    let at = (i: number) => (flat ? box.t : box.l) + band * (i + 0.5);
    if (data.xs) {
      xt = ticks(data.xs.reduce((a, b) => Math.min(a, b), Infinity), data.xs.reduce((a, b) => Math.max(a, b), -Infinity), Math.max(2, Math.floor(w / 130)));
      const [a, b] = [xt[0], xt[xt.length - 1]];
      const xs = data.xs;
      at = (i) => box.l + ((xs[i] - a) / (b - a)) * span;
    } else if (!flat && (use.kind === 'line' || use.kind === 'area') && n > 1) at = (i) => box.l + (span * i) / (n - 1);
    const xAt = (t: number) => box.l + ((t - xt[0]) / (xt[xt.length - 1] - xt[0])) * span;
    return { vt, xt, xAt, box, v, at, band, zero: v(Math.min(v1, Math.max(v0, 0))) };
  });
  /** Which labels fit along the axis without touching. */
  const shown = $derived.by(() => {
    if (!data || !area || data.xs) return [];
    const n = data.labels.length;
    const room = flat ? 15 : Math.min(130, Math.max(...data.labels.map((l) => Math.min(l.length, 16))) * 6.8 + 14);
    const first = use!.kind === 'line' || use!.kind === 'area' ? 1.4 : 1;
    const step = Math.max(1, Math.ceil((n * room * first) / (flat ? area.box.b - area.box.t : area.box.r - area.box.l)));
    return data.labels.map((_, i) => i).filter((i) => i % step === 0);
  });

  /** A bar with rounded corners only at the end of the value. */
  function bar(i: number, k: number, value: number): string {
    const a = area!;
    const m = data!.series.length;
    const thick = Math.max(1, Math.min(24, (a.band * 0.78 - 2 * (m - 1)) / m));
    const start = a.at(i) - (thick * m + 2 * (m - 1)) / 2 + k * (thick + 2);
    const end = a.v(value);
    const len = Math.abs(end - a.zero);
    const r = Math.min(4, thick / 2, len);
    const s = Math.sign(end - a.zero) || 1;
    if (flat) return `M${a.zero},${start}H${end - s * r}Q${end},${start} ${end},${start + r}V${start + thick - r}Q${end},${start + thick} ${end - s * r},${start + thick}H${a.zero}Z`;
    return `M${start},${a.zero}V${end - s * r}Q${start},${end} ${start + r},${end}H${start + thick - r}Q${start + thick},${end} ${start + thick},${end - s * r}V${a.zero}Z`;
  }
  function path(values: (number | null)[]): string {
    let d = '';
    let up = true;
    values.forEach((v, i) => {
      if (v === null) up = true;
      else {
        d += `${up ? 'M' : 'L'}${area!.at(i).toFixed(1)},${area!.v(v).toFixed(1)}`;
        up = false;
      }
    });
    return d;
  }
  /** The runs without gaps, each closed down to the baseline. */
  function fill(values: (number | null)[]): string {
    let d = '';
    let run: number[] = [];
    const close = () => {
      if (run.length > 1) d += `M${area!.at(run[0])},${area!.zero}` + run.map((i) => `L${area!.at(i).toFixed(1)},${area!.v(values[i]!).toFixed(1)}`).join('') + `L${area!.at(run[run.length - 1])},${area!.zero}Z`;
      run = [];
    };
    values.forEach((v, i) => (v === null ? close() : run.push(i)));
    close();
    return d;
  }

  function move(e: PointerEvent) {
    if (!svg || !area || !data) return;
    const r = svg.getBoundingClientRect();
    const p = flat ? e.clientY - r.top : e.clientX - r.left;
    let best = -1;
    let far = Infinity;
    for (let i = 0; i < data.labels.length; i++) {
      let dist = Math.abs(area.at(i) - p);
      if (data.xs) {
        const dy = Math.min(...data.series.map((s) => (s.values[i] === null ? Infinity : Math.abs(area.v(s.values[i]!) - (e.clientY - r.top)))));
        dist = Math.hypot(dist, dy);
      }
      if (dist < far) [far, best] = [dist, i];
    }
    hover = best >= 0 && (!data.xs || far < 40) ? best : null;
  }
  function key(e: KeyboardEvent) {
    if (!data?.labels.length) return;
    const d = e.key === 'ArrowRight' || e.key === 'ArrowDown' ? 1 : e.key === 'ArrowLeft' || e.key === 'ArrowUp' ? -1 : 0;
    if (!d) return;
    e.preventDefault();
    hover = ((hover ?? (d > 0 ? -1 : 0)) + d + data.labels.length) % data.labels.length;
  }
  $effect(() => {
    void data;
    hover = null;
  });

  function toggle(i: number) {
    if (!use) return;
    const ys = use.ys.includes(i) ? use.ys.filter((y) => y !== i) : [...use.ys, i].sort((a, b) => a - b);
    if (ys.length && ys.length <= MAX_SERIES) set({ ys });
  }

  async function picture() {
    if (!svg) return;
    const copy = svg.cloneNode(true) as SVGSVGElement;
    const from = [svg, ...svg.querySelectorAll('*')];
    [copy, ...copy.querySelectorAll('*')].forEach((el, i) => {
      const css = getComputedStyle(from[i]);
      for (const p of ['fill', 'stroke', 'stroke-width', 'opacity', 'font', 'text-anchor', 'dominant-baseline']) (el as SVGElement).style.setProperty(p, css.getPropertyValue(p));
    });
    copy.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
    const names = data && data.series.length > 1 ? data.series : [];
    const css = getComputedStyle(svg);
    const img = new Image();
    img.src = 'data:image/svg+xml;charset=utf-8,' + encodeURIComponent(new XMLSerializer().serializeToString(copy));
    try {
      await img.decode();
      const c = document.createElement('canvas');
      const top = names.length ? 28 : 0;
      c.width = w * 2;
      c.height = (h + top) * 2;
      const g = c.getContext('2d')!;
      g.scale(2, 2);
      g.fillStyle = css.getPropertyValue('--panel');
      g.fillRect(0, 0, w, h + top);
      g.font = '12px sans-serif';
      let x = 16;
      for (const s of names) {
        g.fillStyle = css.getPropertyValue(`--s${s.slot + 1}`);
        g.fillRect(x, 10, 10, 10);
        g.fillStyle = css.getPropertyValue('--ink');
        g.fillText(s.name, x + 15, 19);
        x += g.measureText(s.name).width + 34;
      }
      g.drawImage(img, 0, top, w, h);
      const blob = await new Promise<Blob | null>((ok) => c.toBlob(ok, 'image/png'));
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': blob! })]);
      ui.notify(tr('Gráfico copiado como imagem.', 'Chart copied as an image.'), 'ok');
    } catch {
      ui.notify(tr('Não consegui copiar a imagem.', "Couldn't copy the image."), 'error');
    }
  }
</script>

<div class="chart">
  {#if !use || !data}
    <p class="none">{tr('Este resultado não tem coluna numérica para desenhar.', 'This result has no numeric column to draw.')}</p>
  {:else}
    {#if !bare}
      <div class="bar">
        <div class="seg" role="group" aria-label={tr('Tipo de gráfico', 'Chart type')}>
          {#each KINDS as [k, label] (k)}<button class:on={use.kind === k} disabled={k === 'scatter' && columns[use.x]?.kind !== 'number' && numeric.length < 2} onclick={() => set(k === 'scatter' && columns[use.x]?.kind !== 'number' ? { kind: k, x: numeric.find((n) => !use.ys.includes(n.i))?.i ?? numeric[0].i } : { kind: k })}>{label}</button>{/each}
        </div>
        <label>{tr('Eixo', 'Axis')}
          <select class="input sm" value={use.x} onchange={(e) => set({ x: Number(e.currentTarget.value) })}>
            {#each columns as c, i (i)}{#if c.kind !== 'binary' && (use.kind !== 'scatter' || c.kind === 'number')}<option value={i}>{c.name}</option>{/if}{/each}
          </select>
        </label>
        {#if use.kind !== 'scatter'}
          <label>{tr('Valor', 'Value')}
            <select class="input sm" value={use.summary} onchange={(e) => set({ summary: e.currentTarget.value as Summary })}>{#each SUMS as [id, label] (id)}<option value={id}>{label}</option>{/each}</select>
          </label>
        {/if}
        <div class="ys">
          {#if use.summary !== 'count' || use.kind === 'scatter'}
            {#each numeric as { c, i }, n (i)}
              <button class="y" class:on={use.ys.includes(i)} aria-pressed={use.ys.includes(i)} onclick={() => toggle(i)}><i style:background="var(--s{(n % MAX_SERIES) + 1})"></i>{c.name}</button>
            {/each}
          {/if}
        </div>
        <button class="btn sm ghost" onclick={picture}><Icon name="copy" size={13} />{tr('Copiar imagem', 'Copy image')}</button>
      </div>
    {:else if data.series.length > 1}
      <div class="legend">{#each data.series as s (s.name)}<span><i style:background="var(--s{s.slot + 1})"></i>{s.name}</span>{/each}</div>
    {/if}
    <div class="plot" bind:clientWidth={w} bind:clientHeight={h}>
      {#if area}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
        <svg bind:this={svg} width={w} height={h} role="img" tabindex="0" aria-label={title || tr(`Gráfico de ${data.series.map((s) => s.name).join(', ')} por ${columns[use.x].name}`, `Chart of ${data.series.map((s) => s.name).join(', ')} by ${columns[use.x].name}`)} onpointermove={move} onpointerleave={() => (hover = null)} onkeydown={key} onblur={() => (hover = null)}>
          {#each area.vt as t (t)}
            {#if flat}
              <line class="gl" x1={area.v(t)} x2={area.v(t)} y1={area.box.t} y2={area.box.b} /><text class="ax" x={area.v(t)} y={h - 10} text-anchor="middle">{tick(t)}</text>
            {:else}
              <line class="gl" x1={area.box.l} x2={area.box.r} y1={area.v(t)} y2={area.v(t)} /><text class="ax" x={area.box.l - 8} y={area.v(t) + 4} text-anchor="end">{tick(t)}</text>
            {/if}
          {/each}
          {#each area.xt as t (t)}<text class="ax" x={area.xAt(t)} y={h - 10} text-anchor="middle">{tick(t)}</text>{/each}
          {#each shown as i (i)}
            {#if flat}<text class="ax" x={area.box.l - 8} y={area.at(i) + 4} text-anchor="end">{clip(data.labels[i], 26)}</text>
            {:else}<text class="ax" x={area.at(i)} y={h - 10} text-anchor={(use.kind === 'line' || use.kind === 'area') && i === 0 && data.labels.length > 1 ? 'start' : 'middle'}>{clip(data.labels[i], 16)}</text>{/if}
          {/each}
          {#if hover !== null && !flat && use.kind !== 'column' && use.kind !== 'scatter'}<line class="cross" x1={area.at(hover)} x2={area.at(hover)} y1={area.box.t} y2={area.box.b} />{/if}
          {#each data.series as s, k (k)}
            {@const color = `var(--s${s.slot + 1})`}
            {#if use.kind === 'line' || use.kind === 'area'}
              {#if use.kind === 'area'}<path d={fill(s.values)} style:fill={color} opacity="0.1" />{/if}
              <path d={path(s.values)} fill="none" style:stroke={color} stroke-width="2" stroke-linejoin="round" stroke-linecap="round" />
              {#each s.values as v, i (i)}{#if v !== null && (i === hover || (s.values[i - 1] ?? null) === null && (s.values[i + 1] ?? null) === null)}<circle class="dot" cx={area.at(i)} cy={area.v(v)} r="4.5" style:fill={color} />{/if}{/each}
            {:else if use.kind === 'scatter'}
              {#each s.values as v, i (i)}{#if v !== null}<circle class:dot={s.values.length <= 200 || i === hover} cx={area.at(i)} cy={area.v(v)} r={i === hover ? 6 : s.values.length <= 200 ? 4 : 2.5} opacity={s.values.length <= 200 ? 1 : 0.6} style:fill={color} />{/if}{/each}
            {:else}
              {#each s.values as v, i (i)}{#if v}<path d={bar(i, k, v)} style:fill={color} opacity={hover === null || hover === i ? 1 : 0.55} />{/if}{/each}
              {#if flat && data.series.length === 1 && area.band >= 14}{#each s.values as v, i (i)}{#if v !== null && v >= 0}<text class="val" x={area.v(v) + 6} y={area.at(i) + 4}>{tick(v)}</text>{/if}{/each}{/if}
            {/if}
          {/each}
        </svg>
        {#if hover !== null}
          {@const px = flat ? area.v(data.series[0].values[hover] ?? 0) : area.at(hover)}
          <div class="tip" style:left="{Math.min(Math.max(8, px > w / 2 ? px - 222 : px + 14), w - 216)}px" style:top="{flat ? Math.min(area.at(hover) + 12, h - 40 - 20 * data.series.length) : area.box.t + 4}px">
            <b>{data.labels[hover]}</b>
            {#each data.series as s, k (k)}<span><i style:background="var(--s{s.slot + 1})"></i>{s.name === 'count' ? tr('linhas', 'rows') : s.name}<em>{full(s.values[hover])}</em></span>{/each}
          </div>
        {/if}
      {/if}
    </div>
    {#if data.dropped || truncated}
      <p class="note">
        {#if data.dropped}{tr(`${data.dropped.toLocaleString(locale)} itens ficaram de fora para o gráfico caber.`, `${data.dropped.toLocaleString(locale)} items were left out so the chart fits.`)}{/if}
        {#if truncated}{tr('Só as linhas já carregadas entram.', 'Only the rows already loaded are included.')}{/if}
      </p>
    {/if}
  {/if}
</div>

<style>
  .chart {
    --s1: #338ced;
    --s2: #e76624;
    --s3: #00a888;
    --s4: #d28e05;
    --s5: #e24d8b;
    --s6: #0aac23;
    --s7: #9887ef;
    --s8: #eb6263;
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--panel);
  }
  :global(:root[data-theme='light']) .chart {
    --s1: #257de0;
    --s2: #f47230;
    --s3: #00b894;
    --s4: #f2a600;
    --s5: #ee7fac;
    --s6: #008a17;
    --s7: #6a4ce2;
    --s8: #ec4647;
  }
  .bar,
  .legend {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 12px;
    padding: 8px 14px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .bar {
    border-bottom: 1px solid var(--line-soft);
  }
  .bar label {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .seg {
    display: flex;
    border: 1px solid var(--line);
    border-radius: 7px;
    overflow: hidden;
  }
  .seg button {
    all: unset;
    padding: 4px 10px;
    cursor: pointer;
  }
  .seg button[disabled] {
    opacity: 0.4;
    cursor: default;
  }
  .seg .on {
    background: var(--accent-soft);
    color: var(--ink);
  }
  .seg button:focus-visible,
  .y:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .ys {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .y {
    all: unset;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 9px;
    border-radius: 6px;
    cursor: pointer;
    color: var(--muted);
  }
  .y.on {
    background: var(--panel-3);
    color: var(--ink);
  }
  .y:not(.on) i {
    opacity: 0.35;
  }
  i {
    width: 9px;
    height: 9px;
    border-radius: 3px;
    flex: none;
  }
  .legend span {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .plot {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  svg {
    position: absolute;
    inset: 0;
    outline: none;
  }
  svg:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .gl {
    stroke: var(--line-soft);
    stroke-width: 1;
  }
  .cross {
    stroke: var(--faint);
    stroke-width: 1;
  }
  .ax,
  .val {
    font: 11px var(--font);
    fill: var(--muted);
  }
  .val {
    fill: var(--ink-2);
  }
  .dot {
    stroke: var(--panel);
    stroke-width: 2;
  }
  .tip {
    position: absolute;
    width: 208px;
    padding: 9px 11px;
    border-radius: 8px;
    border: 1px solid var(--line);
    background: var(--panel-3);
    box-shadow: var(--shadow);
    font-size: 12px;
    pointer-events: none;
  }
  .tip b {
    display: block;
    margin-bottom: 4px;
    overflow-wrap: anywhere;
  }
  .tip span {
    display: flex;
    align-items: center;
    gap: 7px;
    color: var(--ink-2);
    line-height: 1.6;
  }
  .tip em {
    margin-left: auto;
    font: 12px var(--mono);
    color: var(--ink);
  }
  .note,
  .none {
    margin: 0;
    padding: 6px 14px 9px;
    font-size: 12px;
    color: var(--muted);
  }
  .none {
    padding: 28px;
    text-align: center;
    font-size: 13px;
  }
</style>
