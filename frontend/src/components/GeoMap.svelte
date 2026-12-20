<script lang="ts">
  import { tr } from '../lib/i18n';
  import { boundsOf, looksGeographic, mercator, type Geo, type Pt } from '../lib/geo';
  import Icon from './Icon.svelte';

  let { items }: { items: { geo: Geo; current?: boolean; label?: string }[] } = $props();

  const geos = $derived(items.map((i) => i.geo));
  const geographic = $derived(looksGeographic(geos, boundsOf(geos)));
  const proj = (p: Pt): Pt => (geographic ? mercator(p) : [p[0], -p[1]]);
  // Shapes are drawn relative to an origin near the data, because SVG works in
  // single precision and a street-level view of Web Mercator would round away.
  // They are also scaled so that one unit is about one pixel at the fitted zoom.
  let ox = $state(0);
  let oy = $state(0);
  let sc = $state(1);
  const local = (p: Pt): Pt => {
    const [x, y] = proj(p);
    return [(x - ox) / sc, (y - oy) / sc];
  };

  // Projected shapes, drawn once per value.
  const shapes = $derived(
    items.map((it, i) => {
      let d = '';
      const pts: Pt[] = [];
      for (const part of it.geo.parts) {
        if (part.kind === 'point') {
          pts.push(local(part.rings[0][0]));
          continue;
        }
        for (const ring of part.rings) {
          if (!ring.length) continue;
          d += ring.map((p, k) => `${k ? 'L' : 'M'}${local(p).join(' ')}`).join('') + (part.kind === 'poly' ? 'Z' : '');
        }
      }
      const fill = it.geo.parts.some((p) => p.kind === 'poly');
      return { i, d, pts, fill, current: !!it.current, label: it.label ?? '' };
    }),
  );

  const box = $derived.by(() => {
    let x0 = Infinity,
      y0 = Infinity,
      x1 = -Infinity,
      y1 = -Infinity;
    for (const it of items)
      for (const part of it.geo.parts)
        for (const r of part.rings)
          for (const p of r) {
            const [x, y] = proj(p);
            if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
            x0 = Math.min(x0, x);
            x1 = Math.max(x1, x);
            y0 = Math.min(y0, y);
            y1 = Math.max(y1, y);
          }
    return x0 === Infinity ? null : { x0, y0, x1, y1 };
  });

  let W = $state(400);
  let H = $state(300);
  let cx = $state(0);
  let cy = $state(0);
  let k = $state(1); // map units per screen pixel
  let tiles = $state(typeof localStorage !== 'undefined' && localStorage.getItem('sonda.mapTiles') === '1');
  let hover = $state<string | null>(null);
  let svg: SVGSVGElement | undefined = $state();

  function fit() {
    const b = box;
    if (!b) return;
    let bw = b.x1 - b.x0;
    let bh = b.y1 - b.y0;
    const min = geographic ? 0.004 : Math.max(1e-6, Math.abs(b.x0) * 0.02, Math.abs(b.y0) * 0.02, 1);
    if (bw < min && bh < min) bw = bh = min;
    cx = (b.x0 + b.x1) / 2;
    cy = (b.y0 + b.y1) / 2;
    k = (Math.max(bw / Math.max(W, 50), bh / Math.max(H, 50)) * 1.18) || 1;
    ox = cx;
    oy = cy;
    sc = k;
  }

  let fitted = $state('');
  $effect(() => {
    // Refit when the values change, not when the user pans.
    const key = `${items.length}:${box?.x0}:${box?.y0}:${box?.x1}:${box?.y1}:${W > 60}`;
    if (key !== fitted) {
      fitted = key;
      fit();
    }
  });

  // The visible window in map units, and the same window relative to the origin.
  const vb = $derived({ x: cx - (W * k) / 2, y: cy - (H * k) / 2, w: W * k, h: H * k });
  const view = $derived({ x: (vb.x - ox) / sc, y: (vb.y - oy) / sc, w: vb.w / sc, h: vb.h / sc });

  function toMap(e: { clientX: number; clientY: number }): Pt {
    const r = svg!.getBoundingClientRect();
    return [vb.x + (e.clientX - r.left) * k, vb.y + (e.clientY - r.top) * k];
  }

  function zoomAt(f: number, at?: Pt) {
    const [mx, my] = at ?? [cx, cy];
    const nk = Math.min(Math.max(k * f, 1e-9), 1e9);
    cx = mx + (cx - mx) * (nk / k);
    cy = my + (cy - my) * (nk / k);
    k = nk;
  }

  function wheel(e: WheelEvent) {
    e.preventDefault();
    zoomAt(Math.exp(e.deltaY * 0.0015), toMap(e));
  }

  let drag = $state<{ x: number; y: number; cx: number; cy: number } | null>(null);
  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    drag = { x: e.clientX, y: e.clientY, cx, cy };
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  function move(e: PointerEvent) {
    if (drag) {
      cx = drag.cx - (e.clientX - drag.x) * k;
      cy = drag.cy - (e.clientY - drag.y) * k;
    }
    const [x, y] = toMap(e);
    if (geographic) {
      const lon = (x / 256) * 360 - 180;
      const lat = (Math.atan(Math.sinh(Math.PI * (1 - (2 * y) / 256))) * 180) / Math.PI;
      hover = `${lat.toFixed(5)}, ${lon.toFixed(5)}`;
    } else hover = `${fmt(x)}, ${fmt(-y)}`;
  }
  const fmt = (n: number) => (Math.abs(n) >= 1000 ? n.toFixed(1) : n.toPrecision(6).replace(/\.?0+$/, ''));

  function key(e: KeyboardEvent) {
    const step = 60 * k;
    if (e.key === '+' || e.key === '=') zoomAt(1 / 1.5);
    else if (e.key === '-') zoomAt(1.5);
    else if (e.key === 'ArrowLeft') cx -= step;
    else if (e.key === 'ArrowRight') cx += step;
    else if (e.key === 'ArrowUp') cy -= step;
    else if (e.key === 'ArrowDown') cy += step;
    else if (e.key === '0') fit();
    else return;
    e.preventDefault();
  }

  function toggleTiles() {
    tiles = !tiles;
    localStorage.setItem('sonda.mapTiles', tiles ? '1' : '0');
  }

  // Background tiles at the zoom that matches the screen.
  const tileList = $derived.by(() => {
    if (!geographic || !tiles) return [];
    const z = Math.max(0, Math.min(19, Math.round(Math.log2(1 / k))));
    const n = 2 ** z;
    const size = 256 / n;
    const tx0 = Math.max(0, Math.floor(vb.x / size));
    const tx1 = Math.min(n - 1, Math.floor((vb.x + vb.w) / size));
    const ty0 = Math.max(0, Math.floor(vb.y / size));
    const ty1 = Math.min(n - 1, Math.floor((vb.y + vb.h) / size));
    const out: { href: string; x: number; y: number; s: number }[] = [];
    if ((tx1 - tx0 + 1) * (ty1 - ty0 + 1) > 120) return out;
    for (let x = tx0; x <= tx1; x++) for (let y = ty0; y <= ty1; y++) out.push({ href: `https://tile.openstreetmap.org/${z}/${x}/${y}.png`, x: (x * size - ox) / sc, y: (y * size - oy) / sc, s: size / sc });
    return out;
  });

  const r = $derived((5 * k) / sc);
  const cell = $derived((40 * k) / sc);
</script>

<div class="map" bind:clientWidth={W} bind:clientHeight={H}>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <svg
    bind:this={svg}
    viewBox="{view.x} {view.y} {view.w} {view.h}"
    role="application"
    aria-label={tr('Mapa: arraste para mover, roda do mouse ou + e - para aproximar, 0 para ajustar', 'Map: drag to move, mouse wheel or + and - to zoom, 0 to fit')}
    tabindex="0"
    onwheel={wheel}
    onpointerdown={down}
    onpointermove={move}
    onpointerup={() => (drag = null)}
    onpointerleave={() => (hover = null)}
    onkeydown={key}
    class:grab={!!drag}
    class:tiled={tileList.length > 0}
  >
    {#if !tileList.length}
      <defs>
        <pattern id="mapgrid" width={cell} height={cell} patternUnits="userSpaceOnUse">
          <path d="M {cell} 0 L 0 0 0 {cell}" class="gridline" vector-effect="non-scaling-stroke" />
        </pattern>
      </defs>
      <rect x={view.x} y={view.y} width={view.w} height={view.h} fill="url(#mapgrid)" />
    {/if}
    {#each tileList as t (t.href)}
      <image href={t.href} x={t.x} y={t.y} width={t.s} height={t.s} preserveAspectRatio="none" />
    {/each}
    {#each shapes as s (s.i)}
      <g class:cur={s.current}>
        {#if s.d}<path d={s.d} class:fill={s.fill} vector-effect="non-scaling-stroke" fill-rule="evenodd"><title>{s.label}</title></path>{/if}
        {#each s.pts as p, j (j)}
          <circle cx={p[0]} cy={p[1]} {r} vector-effect="non-scaling-stroke"><title>{s.label}</title></circle>
        {/each}
      </g>
    {/each}
  </svg>
  <div class="tools">
    <button class="btn sm icon" aria-label={tr('Aproximar', 'Zoom in')} title={tr('Aproximar (+)', 'Zoom in (+)')} onclick={() => zoomAt(1 / 1.6)}><Icon name="plus" size={13} /></button>
    <button class="btn sm icon" aria-label={tr('Afastar', 'Zoom out')} title={tr('Afastar (-)', 'Zoom out (-)')} onclick={() => zoomAt(1.6)}><Icon name="minus" size={13} /></button>
    <button class="btn sm icon" aria-label={tr('Ajustar ao conteúdo', 'Fit to content')} title={tr('Ajustar (0)', 'Fit (0)')} onclick={fit}><Icon name="fit" size={13} /></button>
  </div>
  <div class="foot">
    {#if geographic}
      <label class="tg"><input type="checkbox" checked={tiles} onchange={toggleTiles} />{tr('Mapa de fundo', 'Background map')}</label>
      {#if tiles}<span class="attr">{tr('© colaboradores do OpenStreetMap', '© OpenStreetMap contributors')}</span>{/if}
    {:else}
      <span class="muted">{tr('coordenadas planas', 'planar coordinates')}</span>
    {/if}
    <span class="grow"></span>
    {#if hover}<span class="mono co">{hover}</span>{/if}
  </div>
</div>

<style>
  .map {
    position: relative;
    flex: 1;
    min-height: 220px;
    display: flex;
    flex-direction: column;
    background: color-mix(in srgb, var(--panel) 70%, var(--bg));
  }
  svg {
    flex: 1;
    width: 100%;
    min-height: 0;
    display: block;
    cursor: grab;
    outline: none;
    touch-action: none;
  }
  svg:focus-visible {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  svg.grab {
    cursor: grabbing;
  }
  .gridline {
    fill: none;
    stroke: var(--line-soft);
    stroke-width: 1;
  }
  path {
    fill: none;
    stroke: var(--teal);
    stroke-width: 2;
    stroke-linejoin: round;
    stroke-linecap: round;
  }
  path.fill {
    fill: color-mix(in srgb, var(--teal) 18%, transparent);
  }
  circle {
    fill: var(--teal);
    stroke: var(--panel);
    stroke-width: 1.5;
  }
  g.cur path {
    stroke: var(--accent);
    stroke-width: 2.5;
  }
  g.cur path.fill {
    fill: color-mix(in srgb, var(--accent) 26%, transparent);
  }
  g.cur circle {
    fill: var(--accent);
  }
  svg.tiled path {
    stroke: #1e5bd8;
  }
  svg.tiled path.fill {
    fill: rgba(30, 91, 216, 0.18);
  }
  svg.tiled circle {
    fill: #1e5bd8;
    stroke: #fff;
  }
  svg.tiled g.cur path {
    stroke: #d6336c;
  }
  svg.tiled g.cur path.fill {
    fill: rgba(214, 51, 108, 0.22);
  }
  svg.tiled g.cur circle {
    fill: #d6336c;
  }
  .tools {
    position: absolute;
    top: 8px;
    right: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .tools .btn {
    background: var(--panel-2);
    box-shadow: var(--shadow);
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 10px;
    border-top: 1px solid var(--line-soft);
    font-size: 11.5px;
    color: var(--muted);
    background: var(--panel-2);
  }
  .tg {
    display: flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
  }
  .tg input {
    accent-color: var(--accent);
  }
  .attr {
    font-size: 10.5px;
    color: var(--faint);
  }
  .grow {
    flex: 1;
  }
  .co {
    color: var(--ink-2);
    font-size: 11px;
  }
</style>
