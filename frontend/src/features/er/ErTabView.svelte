<script lang="ts">
  import { traits } from '../../lib/traits';
  import { tr } from '../../lib/i18n';
  import { onMount, untrack } from 'svelte';
  import { connections } from '../../state/connections.svelte';
  import { loader } from '../../state/loader.svelte';
  import type { ErTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { Camera, zoomLimit } from './camera.svelte';
  import { layout, type Positions } from './erLayout';
  import { boundsOf, boxesIn, clip, columnAt, edgesIn, edgesOf, endMark, HEAD, PAD, ROW, rowY, shapesOf, type ColMode, type Drawn, type Rect } from './geometry';
  import { KeyDraft } from './keyDraft.svelte';
  import KeyPanel from './KeyPanel.svelte';
  import MiniMap from './MiniMap.svelte';
  import { savePicture } from './picture';
  import type { ErLink } from '../../api/generated/ErLink';
  import Icon from '../../components/Icon.svelte';

  let { tab }: { tab: ErTab } = $props();

  const conn = $derived(connections.get(tab.connId));
  const model = $derived(tab.model);
  const posKey = $derived(`sonda.er.pos|${tab.connId}|${tab.schema}`);

  // ------------------------------------------------------------ settings

  let colMode = $state<ColMode>((localStorage.getItem('sonda.er.cols') as ColMode) || 'all');
  $effect(() => localStorage.setItem('sonda.er.cols', colMode));

  // ------------------------------------------------------------ measuring

  let fonts = { head: '600 13px sans-serif', mono: '12px monospace' };
  let fontTick = $state(0);
  const shapes = $derived((void fontTick, shapesOf(model?.tables ?? [], colMode, fonts)));

  // ------------------------------------------------------------ positions

  let pos = $state<Positions>({});
  let manual = $state(false);

  function autoLayout() {
    const boxes = [...shapes.values()].map((s) => ({ id: s.t.name, w: s.w, h: s.h }));
    pos = layout(boxes, (model?.links ?? []).map((l) => ({ from: l.from, to: l.to })));
  }

  let lastShapeKey = '';
  $effect(() => {
    // New model or new box sizes: keep moved boxes, place the rest.
    const key = [...shapes.values()].map((s) => `${s.t.name}:${s.h}`).join('|');
    if (!model || key === lastShapeKey) return;
    const first = !lastShapeKey;
    lastShapeKey = key;
    if (first) {
      const saved = localStorage.getItem(posKey);
      if (saved) {
        try {
          pos = JSON.parse(saved);
          manual = true;
        } catch {
          /* ignore */
        }
      }
    }
    if (!manual) autoLayout();
    else {
      const missing = [...shapes.keys()].filter((n) => !pos[n]);
      if (missing.length) {
        const auto = layout(
          [...shapes.values()].map((s) => ({ id: s.t.name, w: s.w, h: s.h })),
          model.links.map((l) => ({ from: l.from, to: l.to })),
        );
        const b = bounds();
        for (const n of missing) pos[n] = { x: auto[n].x, y: auto[n].y + (b ? b.y2 + 120 : 0) };
      }
    }
    if (first) requestAnimationFrame(() => fit(false));
  });

  function savePositions() {
    manual = true;
    localStorage.setItem(posKey, JSON.stringify(pos));
  }
  function relayout() {
    localStorage.removeItem(posKey);
    manual = false;
    autoLayout();
    requestAnimationFrame(() => fit(true));
  }

  const bounds = () => boundsOf(shapes, pos);

  // ------------------------------------------------------------ edges

  const edges = $derived(edgesOf(model?.links ?? [], shapes, pos));

  // ------------------------------------------------------------ view

  let host: HTMLDivElement;
  const camera = new Camera();
  /**
   * The zoom the drawing's level of detail follows: it changes once the view
   * rests, so zooming doesn't swap the drawing in the middle of a gesture.
   */
  let restK = $state(1);
  $effect(() => {
    const k = camera.view.k;
    if (!camera.moving && !camera.animating) untrack(() => (restK = k));
  });

  const fit = (animate = true) => {
    const b = bounds();
    if (b) camera.fit(b, animate);
  };

  function centerOn(name: string) {
    const p = pos[name];
    const s = shapes.get(name);
    if (!p || !s) return;
    camera.center(p.x + s.w / 2, p.y + s.h / 2, Math.max(camera.view.k, 0.9));
  }

  onMount(() => {
    const css = getComputedStyle(document.documentElement);
    const display = css.getPropertyValue('--display').trim() || 'sans-serif';
    const mono = css.getPropertyValue('--mono').trim() || 'monospace';
    fonts = { head: `600 13px ${display}`, mono: `12px ${mono}` };
    document.fonts?.ready.then(() => fontTick++);
    fontTick++;
    const ro = new ResizeObserver(([e]) => (camera.size = { w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(host);
    return () => {
      ro.disconnect();
      camera.stop();
    };
  });

  // ------------------------------------------------------------ pointer

  let hover = $state<string | null>(null);
  let selected = $state<string | null>(null);
  let edgeHover = $state<{ e: Drawn; x: number; y: number } | null>(null);
  const pointers = new Map<number, { x: number; y: number }>();
  let gesture:
    | { kind: 'pan'; x: number; y: number; vx: number; vy: number }
    | { kind: 'move'; name: string; x: number; y: number; px: number; py: number; moved: boolean }
    | { kind: 'pinch'; d: number; k: number; cx: number; cy: number; vx: number; vy: number }
    | { kind: 'link' }
    | null = null;
  let grabbing = $state(false);
  /** The table being dragged. */
  const held = () => (gesture?.kind === 'move' ? gesture.name : null);

  function local(e: PointerEvent | WheelEvent | MouseEvent) {
    const r = host.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }

  function down(e: PointerEvent, name: string | null) {
    if (e.button !== 0) return;
    e.stopPropagation();
    host.focus({ preventScroll: true });
    (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    pointers.set(e.pointerId, local(e));
    if (pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      gesture = { kind: 'pinch', d: Math.hypot(a.x - b.x, a.y - b.y), k: camera.view.k, cx: (a.x + b.x) / 2, cy: (a.y + b.y) / 2, vx: camera.view.x, vy: camera.view.y };
      return;
    }
    const p = local(e);
    if (name) {
      const at = pos[name];
      gesture = { kind: 'move', name, x: p.x, y: p.y, px: at.x, py: at.y, moved: false };
    } else {
      gesture = { kind: 'pan', x: p.x, y: p.y, vx: camera.view.x, vy: camera.view.y };
      selected = null;
    }
    grabbing = true;
  }

  function move(e: PointerEvent) {
    if (!pointers.has(e.pointerId)) return;
    const p = local(e);
    pointers.set(e.pointerId, p);
    const g = gesture;
    if (!g) return;
    if (g.kind === 'pinch' && pointers.size === 2) {
      const [a, b] = [...pointers.values()];
      const k = zoomLimit((g.k * Math.hypot(a.x - b.x, a.y - b.y)) / Math.max(1, g.d));
      const f = k / g.k;
      camera.set({ k, x: g.cx - (g.cx - g.vx) * f, y: g.cy - (g.cy - g.vy) * f });
    } else if (g.kind === 'pan') {
      camera.set({ ...camera.current, x: g.vx + p.x - g.x, y: g.vy + p.y - g.y });
    } else if (g.kind === 'link' && linkDrag) {
      const w = camera.world(p);
      linkDrag.x = w.x;
      linkDrag.y = w.y;
      const t = columnAt(shapes, pos, w.x, w.y);
      linkDrag.target = t && !(t.table === linkDrag.from && t.col === linkDrag.col) ? t : null;
    } else if (g.kind === 'move') {
      const dx = (p.x - g.x) / camera.view.k;
      const dy = (p.y - g.y) / camera.view.k;
      if (!g.moved && Math.hypot(dx, dy) * camera.view.k < 3) return;
      g.moved = true;
      pos[g.name] = { x: Math.round(g.px + dx), y: Math.round(g.py + dy) };
    }
  }

  function up(e: PointerEvent) {
    pointers.delete(e.pointerId);
    const g = gesture;
    if (pointers.size > 0) return;
    gesture = null;
    grabbing = false;
    if (g?.kind === 'link') {
      const d = linkDrag;
      linkDrag = null;
      if (d?.target) void keys.add(d.from, d.col, d.target.table, d.target.col);
      return;
    }
    if (g?.kind === 'move') {
      if (g.moved) savePositions();
      else selected = g.name;
    }
  }

  // ------------------------------------------------------------ editing keys with the mouse

  /** Keys can be drawn where the database has them and the connection may change it. */
  const editable = $derived(!!conn && !conn.readOnly && traits(conn.driver).relations);

  /** A key being drawn: from a column's handle to the pointer. */
  let linkDrag = $state<{ from: string; col: string; x0: number; y0: number; x: number; y: number; target: { table: string; col: string } | null } | null>(null);



  function startLink(e: PointerEvent, table: string, col: string) {
    if (e.button !== 0) return;
    e.stopPropagation();
    host.focus({ preventScroll: true });
    host.setPointerCapture?.(e.pointerId);
    pointers.set(e.pointerId, local(e));
    const s = shapes.get(table)!;
    const x0 = pos[table].x + s.w;
    const y0 = rowY(shapes, pos, table, col);
    linkDrag = { from: table, col, x0, y0, x: x0, y: y0, target: null };
    gesture = { kind: 'link' };
    hover = null;
  }

  const keys = new KeyDraft(() => tab);

  function wheel(e: WheelEvent) {
    e.preventDefault();
    const p = local(e);
    if (e.ctrlKey || e.metaKey) camera.zoom(Math.exp(-e.deltaY * 0.01), p.x, p.y);
    else {
      const v = camera.current;
      camera.set({ ...v, x: v.x - e.deltaX, y: v.y - e.deltaY });
    }
  }

  function key(e: KeyboardEvent) {
    if ((e.target as HTMLElement).closest('input, select, button')) return;
    const step = e.shiftKey ? 160 : 60;
    if (e.key === '+' || e.key === '=') camera.zoom(1.2);
    else if (e.key === '-') camera.zoom(1 / 1.2);
    else if (e.key === '0' || e.key === 'f') fit();
    else if (e.key === 'ArrowLeft') camera.set({ ...camera.current, x: camera.current.x + step });
    else if (e.key === 'ArrowRight') camera.set({ ...camera.current, x: camera.current.x - step });
    else if (e.key === 'ArrowUp') camera.set({ ...camera.current, y: camera.current.y + step });
    else if (e.key === 'ArrowDown') camera.set({ ...camera.current, y: camera.current.y - step });
    else if (e.key === 'Enter' && selected) openData(selected);
    else if (e.key === 'Escape') selected = null;
    else return;
    e.preventDefault();
  }

  // ------------------------------------------------------------ focus

  let query = $state('');
  const matches = $derived(query.trim() ? [...shapes.keys()].filter((n) => n.toLowerCase().includes(query.trim().toLowerCase())) : []);
  function findNext() {
    if (!matches.length) return;
    const i = selected ? (matches.indexOf(selected) + 1) % matches.length : 0;
    selected = matches[i];
    centerOn(matches[i]);
  }

  const focusName = $derived(hover ?? selected);
  const related = $derived.by(() => {
    if (!focusName) return null;
    const set = new Set([focusName]);
    for (const l of model?.links ?? []) {
      if (l.from === focusName) set.add(l.to);
      if (l.to === focusName) set.add(l.from);
    }
    return set;
  });
  const isLit = (l: ErLink) => !!focusName && (l.from === focusName || l.to === focusName);

  function openData(name: string) {
    const t = shapes.get(name)?.t;
    if (t) workspace.openTable(tab.connId, tab.schema, name, t.kind);
  }

  function edgeLabel(l: ErLink) {
    return `${l.from}.${l.fromColumns.join(', ')} → ${l.to}.${l.toColumns.join(', ')}`;
  }

  // ------------------------------------------------------------ minimap

  // ------------------------------------------------------------ export

  let worldEl: SVGGElement;
  let exporting = $state(false);

  // ------------------------------------------------------------ drawing only what shows

  /** Column rows are drawn only when they can be read. */
  const DETAIL_K = 0.5;
  const detail = $derived(exporting || restK >= DETAIL_K);
  /** Big table names when zoomed out, in a few steps (so they don't redraw every frame). */
  const farNames = new Map<string, string>();
  /** A table name cut to fit its box at the big zoomed-out size. */
  function farName(name: string, w: number, px: number) {
    const key = `${name}|${w}|${px}`;
    let t = farNames.get(key);
    if (t === undefined) {
      t = clip(name, w - 14, fonts.head.replace('13px', `${px}px`));
      farNames.set(key, t);
    }
    return t;
  }
  const nameSize = $derived(restK >= DETAIL_K ? 13 : restK >= 0.33 ? 22 : restK >= 0.2 ? 34 : 50);

  /**
   * The part of the diagram drawn: what shows, plus a little around it.
   * It changes only when the view leaves it, so panning a little redraws nothing.
   */
  let region = $state<Rect | null>(null);
  $effect(() => {
    const v = camera.view;
    const { w, h } = camera.size;
    const vx1 = -v.x / v.k;
    const vy1 = -v.y / v.k;
    const vx2 = (w - v.x) / v.k;
    const vy2 = (h - v.y) / v.k;
    const r = untrack(() => region);
    if (r && vx1 >= r.x1 && vy1 >= r.y1 && vx2 <= r.x2 && vy2 <= r.y2 && (r.x2 - r.x1) < (vx2 - vx1) * 2.5) return;
    // A little room around the screen: the region is rebuilt in the same
    // frame the view leaves it, so it needn't be big, and a smaller one
    // means less to paint.
    const m = (Math.max(w, h) * 0.35) / v.k;
    region = { x1: vx1 - m, y1: vy1 - m, x2: vx2 + m, y2: vy2 + m };
  });

  // All of them when exporting or when they are few.
  const drawn = $derived(exporting || !region || shapes.size <= 40 ? [...shapes.values()] : boxesIn(shapes, pos, region, [held(), selected]));
  const drawnEdges = $derived(exporting || !region || shapes.size <= 40 ? edges : edgesIn(edges, region, untrack(() => camera.view.k)));

  async function exportAs(kind: 'svg' | 'png') {
    hover = null;
    selected = null;
    edgeHover = null;
    exporting = true;
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    try {
      const b = bounds();
      const where = b && (await savePicture(worldEl, b, kind, `diagrama-${tab.schema}`));
      if (where) ui.notify(tr(`Diagrama salvo em ${where}`, `Diagram saved to ${where}`), 'ok');
    } catch (e) {
      ui.notify(tr(`Não consegui salvar o diagrama: ${(e as Error).message ?? e}`, `Couldn't save the diagram: ${(e as Error).message ?? e}`), 'error');
    } finally {
      exporting = false;
    }
  }

  const KIND_ICON: Record<string, string> = { table: 'table', partitioned: 'partitioned', foreign: 'foreign', view: 'view', matview: 'matview', dictionary: 'dictionary' };
  const notes = $derived.by(() => {
    const m = model;
    if (!m) return [];
    const n: string[] = [];
    if (conn && !traits(conn.driver).relations) n.push(tr('O ClickHouse não tem chaves estrangeiras: o diagrama mostra só as tabelas.', 'ClickHouse has no foreign keys: the diagram shows only the tables.'));
    if (m.skipped) n.push(tr(`${m.skipped} tabelas ficaram de fora (o limite é ${m.tables.length + m.failed.length}).`, `${m.skipped} tables were left out (the limit is ${m.tables.length + m.failed.length}).`));
    if (m.outside) n.push(tr(`${m.outside} ${m.outside === 1 ? 'chave aponta' : 'chaves apontam'} para outro esquema.`, `${m.outside} ${m.outside === 1 ? 'key points' : 'keys point'} to another schema.`));
    if (m.failed.length) n.push(tr(`Não consegui ler ${m.failed.map((f) => f[0]).join(', ')}.`, `Couldn't read ${m.failed.map((f) => f[0]).join(', ')}.`));
    return n;
  });
</script>

<div class="er">
  <header class="head">
    <div class="title">
      <span class="kindicon"><Icon name="diagram" size={18} /></span>
      <div>
        <h2><span class="schema">{tr('Diagrama de', 'Diagram of')}</span> {tab.schema}</h2>
        <p>
          {#if model}{model.tables.length} {model.tables.length === 1 ? tr('tabela', 'table') : tr('tabelas', 'tables')} · {model.links.length} {model.links.length === 1 ? tr('ligação', 'link') : tr('ligações', 'links')}{/if}
          {#if conn}· <span class="connname" style:--c={conn.color ?? 'var(--faint)'}>{conn.name}</span>{/if}
        </p>
      </div>
    </div>
    <div class="tools">
      <div class="find">
        <Icon name="search" size={13} />
        <input
          class="input"
          bind:value={query}
          placeholder={tr('Achar tabela', 'Find table')}
          spellcheck="false"
          aria-label={tr('Achar tabela no diagrama', 'Find table in the diagram')}
          onkeydown={(e) => e.key === 'Enter' && findNext()}
        />
        {#if query}<span class="hits">{matches.length}</span>{/if}
      </div>
      <div class="seg" role="radiogroup" aria-label={tr('Colunas mostradas', 'Columns shown')}>
        {#each [['all', tr('Todas', 'All')], ['keys', tr('Chaves', 'Keys')], ['none', tr('Nenhuma', 'None')]] as [id, label] (id)}
          <button role="radio" aria-checked={colMode === id} class:on={colMode === id} onclick={() => (colMode = id as ColMode)}>{label}</button>
        {/each}
      </div>
      <label class="ck">
        <input
          type="checkbox"
          checked={tab.views}
          onchange={(e) => {
            tab.views = (e.target as HTMLInputElement).checked;
            void loader.loadDiagram(tab);
          }}
        /> Views
      </label>
      <button class="btn sm ghost" title={tr('Organizar de novo', 'Arrange again')} onclick={relayout} disabled={!model}><Icon name="wand" size={14} />{tr('Organizar', 'Arrange')}</button>
      <button class="btn sm ghost icon" title={tr('Recarregar', 'Reload')} aria-label={tr('Recarregar', 'Reload')} onclick={() => loader.loadDiagram(tab)}><Icon name="refresh" size={14} /></button>
      <div class="split">
        <button class="btn sm" onclick={() => exportAs('png')} disabled={!model?.tables.length || exporting}><Icon name="download" size={14} />PNG</button>
        <button class="btn sm" onclick={() => exportAs('svg')} disabled={!model?.tables.length || exporting}>SVG</button>
      </div>
    </div>
  </header>

  {#if notes.length}
    <div class="notes">
      <Icon name="info" size={13} />
      <span>{notes.join(' ')}</span>
    </div>
  {/if}

  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="canvas"
    class:grabbing
    class:moving={camera.moving}
    class:big={shapes.size > 60}
    style:background-size="{24 * camera.view.k}px {24 * camera.view.k}px"
    style:background-position="{camera.view.x}px {camera.view.y}px"
    bind:this={host}
    tabindex="0"
    role="application"
    aria-label={tr('Diagrama de tabelas. Arraste para mover, Ctrl e roda para zoom, setas para andar.', 'Table diagram. Drag to move, Ctrl and wheel to zoom, arrow keys to pan.')}
    onpointerdown={(e) => down(e, null)}
    onpointermove={move}
    onpointerup={up}
    onpointercancel={up}
    onwheel={wheel}
    onkeydown={key}
  >
    {#if tab.loading && !model}
      <div class="state"><span class="spin"></span>{tr('Lendo as tabelas…', 'Reading the tables…')}</div>
    {:else if tab.error}
      <div class="state err"><Icon name="warn" size={16} />{tab.error}</div>
    {:else if model && !model.tables.length}
      <div class="state">{tr('Este esquema não tem tabelas.', 'This schema has no tables.')}</div>
    {/if}

    <svg class="svg" width={camera.size.w} height={camera.size.h}>
      <g bind:this={worldEl} transform="translate({camera.view.x} {camera.view.y}) scale({camera.view.k})">
        <g class="edges">
          {#each drawnEdges as e (e.l.name + e.l.from)}
            {@const lit = isLit(e.l)}
            <g class="edge" class:lit class:dim={!!focusName && !lit} class:optional={e.l.optional}>
              <path class="line" d={e.d} />
              <path class="mark" d={endMark(e.a, !e.l.oneToOne, e.l.optional)} />
              <path class="mark" d={endMark(e.b, false, false)} />
              {#if detail}<path
                class="hit"
                d={e.d}
                role="presentation"
                onpointerenter={(ev) => (edgeHover = { e, ...local(ev) })}
                onpointermove={(ev) => (edgeHover = { e, ...local(ev) })}
                onpointerleave={() => (edgeHover = null)}
                oncontextmenu={(ev) => {
                  ev.preventDefault();
                  edgeHover = null;
                  if (editable) void keys.drop(e.l);
                }}
              />{/if}
            </g>
          {/each}
        </g>
        {#if linkDrag}
          {@const c = Math.max(40, Math.abs(linkDrag.x - linkDrag.x0) / 2.2)}
          <path class="linking" class:ok={!!linkDrag.target} d="M{linkDrag.x0},{linkDrag.y0} C{linkDrag.x0 + c},{linkDrag.y0} {linkDrag.x - (linkDrag.x > linkDrag.x0 ? c : -c)},{linkDrag.y} {linkDrag.x},{linkDrag.y}" />
          <circle class="linkend" cx={linkDrag.x} cy={linkDrag.y} r="4" />
        {/if}
        {#each drawn as s (s.t.name)}
          {@const p = pos[s.t.name]}
          {#if p}
            <g
              class="box"
              class:dim={!!related && !related.has(s.t.name)}
              class:sel={selected === s.t.name}
              class:match={matches.includes(s.t.name)}
              class:viewkind={s.t.kind === 'view' || s.t.kind === 'matview'}
              transform="translate({p.x} {p.y})"
              role="button"
              tabindex="-1"
              aria-label={tr(`Tabela ${s.t.name}`, `Table ${s.t.name}`)}
              onpointerdown={(e) => down(e, s.t.name)}
              onpointerenter={() => !gesture && !camera.moving && (hover = s.t.name)}
              onpointerleave={() => (hover = null)}
              ondblclick={() => openData(s.t.name)}
            >
              {#if detail}<rect class="shadow" x="0" y="3" width={s.w} height={s.h} rx="9" data-noexport />{/if}
              <rect class="body" width={s.w} height={s.h} rx="9" />
              <path class="headbg" d="M0,9 a9,9 0 0 1 9,-9 h{s.w - 18} a9,9 0 0 1 9,9 v{HEAD - 9} h-{s.w} z" />
              {#if s.cols.length}<line class="sep" x1="0" x2={s.w} y1={HEAD} y2={HEAD} />{/if}
              <g class="kind" transform="translate({PAD - 1} {HEAD / 2 - 7}) scale(0.58)">
                <Icon name={KIND_ICON[s.t.kind] ?? 'table'} size={24} />
              </g>
              {#if detail}
              <text class="tname" x={PAD + 19} y={HEAD / 2}>{s.t.name}</text>
              {#if s.count}<text class="count" x={s.w - PAD} y={HEAD / 2}>{s.count}</text>{/if}
              {#each s.cols as c, i (c.name)}
                {@const y = HEAD + 5 + i * ROW + ROW / 2}
                {#if c.primaryKey}
                  <g class="pk" transform="translate({PAD - 1} {y - 6}) scale(0.5)"><Icon name="key" size={24} /></g>
                {:else if c.foreignKey}
                  <g class="fk" transform="translate({PAD - 1} {y - 6}) scale(0.5)"><Icon name="link" size={24} /></g>
                {:else if !c.nullable}
                  <circle class="req" cx={PAD + 5} cy={y} r="2.4" />
                {/if}
                {#if linkDrag?.target?.table === s.t.name && linkDrag.target.col === c.name}
                  <rect class="target" x="3" y={y - ROW / 2} width={s.w - 6} height={ROW} rx="5" />
                {:else if linkDrag?.from === s.t.name && linkDrag.col === c.name}
                  <rect class="source" x="3" y={y - ROW / 2} width={s.w - 6} height={ROW} rx="5" />
                {/if}
                <text class="cname" class:pkname={c.primaryKey} x={PAD + 19} y={y}>{c.name}</text>
                <text class="ctype" x={s.w - PAD} y={y}>{s.types[i]}</text>
                {#if editable && !linkDrag && hover === s.t.name && ['table', 'partitioned'].includes(s.t.kind)}
                  <!-- svelte-ignore a11y_no_static_element_interactions -->
                  <g class="handle" transform="translate({s.w} {y})" onpointerdown={(e) => startLink(e, s.t.name, c.name)} data-noexport>
                    <title>{tr('Arraste até a coluna que', 'Drag to the column that')} {c.name} {tr('referencia para criar uma chave estrangeira', 'references to create a foreign key')}</title>
                    <circle r="9" class="hitring" />
                    <circle r="4.5" class="knob" />
                  </g>
                {/if}
              {/each}
              {:else}
                <text class="tname far" x={s.w / 2} y={s.h / 2} style:font-size="{nameSize}px">{farName(s.t.name, s.w, nameSize)}</text>
              {/if}
            </g>
          {/if}
        {/each}
      </g>
    </svg>

    {#if edgeHover}
      <div class="tip" style:left="{edgeHover.x + 14}px" style:top="{edgeHover.y + 12}px">
        <strong class="mono">{edgeLabel(edgeHover.e.l)}</strong>
        <span>{edgeHover.e.l.name} · {edgeHover.e.l.oneToOne ? tr('um para um', 'one to one') : tr('muitos para um', 'many to one')}{edgeHover.e.l.optional ? tr(', pode ficar vazia', ', can be empty') : ''}</span>
        {#if editable}<span class="hint2">{tr('Botão direito para excluir a chave', 'Right-click to delete the key')}</span>{/if}
      </div>
    {/if}

    {#if model?.tables.length}
      <div class="zoom" onpointerdown={(e) => e.stopPropagation()} role="toolbar" aria-label="Zoom" tabindex="-1">
        <button class="btn icon sm ghost" aria-label={tr('Diminuir', 'Zoom out')} onclick={() => camera.zoom(1 / 1.2)}>−</button>
        <button class="pct" title={tr('Ajustar à tela (0)', 'Fit to screen (0)')} onclick={() => fit()}>{Math.round(camera.view.k * 100)}%</button>
        <button class="btn icon sm ghost" aria-label={tr('Aumentar', 'Zoom in')} onclick={() => camera.zoom(1.2)}>+</button>
        <span class="vsep"></span>
        <button class="btn icon sm ghost" title={tr('Ajustar à tela', 'Fit to screen')} aria-label={tr('Ajustar à tela', 'Fit to screen')} onclick={() => fit()}><Icon name="fit" size={14} /></button>
      </div>
      {#if shapes.size > 1}<MiniMap {shapes} {pos} {camera} {selected} />{/if}
      {#if keys.draft}
        <KeyPanel {keys} />
      {:else if selected && shapes.get(selected)}
        <div class="selbar" onpointerdown={(e) => e.stopPropagation()} role="toolbar" aria-label={tr('Tabela escolhida', 'Chosen table')} tabindex="-1">
          <span class="mono">{selected}</span>
          <button class="btn sm ghost" onclick={() => selected && openData(selected)}><Icon name="table" size={13} />{tr('Abrir dados', 'Open data')}</button>
          {#if ['table', 'partitioned'].includes(shapes.get(selected)?.t.kind ?? '')}
            <button class="btn sm ghost" onclick={() => selected && workspace.openDesign(tab.connId, tab.schema, selected)}><Icon name="edit" size={13} />{tr('Estrutura', 'Structure')}</button>
          {/if}
        </div>
      {/if}
    {/if}
  </div>
</div>

<style>
  .er {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 14px 18px 10px;
    border-bottom: 1px solid var(--line);
    flex-wrap: wrap;
  }
  .title {
    display: flex;
    gap: 12px;
    align-items: center;
    min-width: 0;
  }
  .kindicon {
    width: 36px;
    height: 36px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h2 {
    margin: 0;
    font: 600 18px/1.2 var(--display);
    letter-spacing: -0.01em;
    white-space: nowrap;
  }
  .schema {
    color: var(--faint);
    font-weight: 500;
  }
  .head p {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--muted);
    white-space: nowrap;
  }
  .connname::before {
    content: '';
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--c);
    margin-right: 5px;
    vertical-align: 1px;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .find {
    position: relative;
    display: flex;
    align-items: center;
  }
  .find :global(svg) {
    position: absolute;
    left: 9px;
    color: var(--faint);
    pointer-events: none;
  }
  .find .input {
    width: 170px;
    height: 30px;
    padding-left: 28px;
    padding-right: 28px;
  }
  .hits {
    position: absolute;
    right: 8px;
    font-size: 11px;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
  }
  .seg {
    display: flex;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--panel-2);
  }
  .seg button {
    all: unset;
    padding: 4px 9px;
    border-radius: 6px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
  }
  .seg button:hover {
    color: var(--ink);
  }
  .seg button.on {
    background: var(--panel-3);
    color: var(--ink);
    box-shadow: 0 1px 2px rgb(0 0 0 / 0.15);
  }
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .ck {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12.5px;
    color: var(--ink-2);
    cursor: pointer;
  }
  .split {
    display: flex;
  }
  .split .btn:first-child {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }
  .split .btn:last-child {
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
    border-left: 0;
  }
  .notes {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 18px;
    font-size: 12.5px;
    color: var(--ink-2);
    background: var(--panel-2);
    border-bottom: 1px solid var(--line-soft);
  }
  .notes :global(svg) {
    color: var(--teal);
    flex: none;
  }
  .canvas {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    background: var(--bg);
    cursor: grab;
    touch-action: none;
    outline: none;
    user-select: none;
  }
  .canvas.grabbing {
    cursor: grabbing;
  }
  .canvas:focus-visible {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .svg {
    display: block;
  }
  .canvas {
    background-image: radial-gradient(circle at 1px 1px, var(--line) 1px, transparent 1.4px);
  }
  .canvas.moving .box,
  .canvas.moving .edge {
    pointer-events: none;
  }
  .canvas.big .box,
  .canvas.big .edge {
    transition: none;
  }
  .tname.far {
    text-anchor: middle;
    font-weight: 600;
  }
  .state {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    color: var(--muted);
    font-size: 13.5px;
    pointer-events: none;
  }
  .state.err {
    color: var(--red);
  }

  /* boxes */
  .box {
    cursor: pointer;
    transition: opacity 0.15s;
  }
  .canvas.grabbing .box {
    cursor: grabbing;
  }
  .box.dim {
    opacity: 0.32;
  }
  .shadow {
    fill: rgb(0 0 0 / 0.18);
  }
  .body {
    fill: var(--panel);
    stroke: var(--line);
    stroke-width: 1;
  }
  .headbg {
    fill: var(--panel-2);
  }
  .viewkind .headbg {
    fill: color-mix(in srgb, var(--teal) 14%, var(--panel-2));
  }
  .box:hover .body {
    stroke: color-mix(in srgb, var(--accent) 60%, var(--line));
  }
  .box.sel .body {
    stroke: var(--accent);
    stroke-width: 2;
  }
  .box.match .body {
    stroke: var(--yellow);
    stroke-width: 2;
  }
  .sep {
    stroke: var(--line-soft);
  }
  .kind {
    color: var(--accent);
  }
  .viewkind .kind {
    color: var(--teal);
  }
  .tname {
    font: 600 13px var(--display);
    fill: var(--ink);
    dominant-baseline: central;
  }
  .count {
    font: 11px var(--mono);
    fill: var(--faint);
    text-anchor: end;
    dominant-baseline: central;
  }
  .cname {
    font: 12px var(--mono);
    fill: var(--ink-2);
    dominant-baseline: central;
  }
  .cname.pkname {
    fill: var(--ink);
    font-weight: 600;
  }
  .ctype {
    font: 12px var(--mono);
    fill: var(--faint);
    text-anchor: end;
    dominant-baseline: central;
  }
  .pk {
    color: var(--yellow);
  }
  .fk {
    color: var(--teal);
  }
  .req {
    fill: var(--faint);
  }

  /* edges */
  .edge {
    transition: opacity 0.15s;
  }
  .edge .line {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.4;
  }
  /* Dashed lines are slow to paint by the hundred; a lighter line says the
     same, and the end marks already show that the key may be empty. */
  .edge.optional .line {
    stroke-opacity: 0.55;
  }
  .edge .mark {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.4;
  }
  .edge.lit .line,
  .edge.lit .mark {
    stroke: var(--accent);
    stroke-width: 2;
  }
  .edge.dim {
    opacity: 0.18;
  }
  .hit {
    fill: none;
    stroke: #000;
    stroke-width: 12;
    cursor: help;
    /* Never painted, still under the pointer. */
    visibility: hidden;
    pointer-events: stroke;
  }
  .edge:hover .line,
  .edge:hover .mark {
    stroke: var(--accent);
  }

  .tip {
    position: absolute;
    z-index: 3;
    display: grid;
    gap: 2px;
    max-width: 420px;
    padding: 7px 10px;
    border-radius: 8px;
    background: var(--panel-3);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    font-size: 12px;
    color: var(--muted);
    pointer-events: none;
  }
  .tip strong {
    color: var(--ink);
    font-weight: 500;
  }

  .zoom {
    position: absolute;
    left: 14px;
    bottom: 14px;
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 3px;
    border-radius: 10px;
    background: var(--panel);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    cursor: default;
  }
  .zoom .btn {
    font-size: 16px;
    line-height: 1;
  }
  .pct {
    all: unset;
    min-width: 46px;
    text-align: center;
    font: 12px var(--mono);
    color: var(--ink-2);
    cursor: pointer;
    padding: 4px 2px;
    border-radius: 6px;
  }
  .pct:hover {
    background: var(--row-hover);
  }
  .pct:focus-visible {
    outline: 2px solid var(--accent);
  }
  .vsep {
    width: 1px;
    height: 18px;
    background: var(--line);
    margin: 0 2px;
  }
  .selbar {
    position: absolute;
    left: 50%;
    bottom: 14px;
    transform: translateX(-50%);
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 4px 4px 4px 12px;
    border-radius: 10px;
    background: var(--panel);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    font-size: 13px;
    color: var(--ink);
    cursor: default;
  }
  .handle {
    cursor: crosshair;
  }
  .handle .hitring {
    fill: transparent;
  }
  .handle .knob {
    fill: var(--panel);
    stroke: var(--accent);
    stroke-width: 1.6;
    transition: r 0.12s;
  }
  .handle:hover .knob {
    fill: var(--accent);
    r: 5.5;
  }
  .linking {
    fill: none;
    stroke: var(--muted);
    stroke-width: 1.6;
    stroke-dasharray: 5 4;
    pointer-events: none;
  }
  .linking.ok {
    stroke: var(--accent);
    stroke-dasharray: none;
  }
  .linkend {
    fill: var(--accent);
    pointer-events: none;
  }
  .target {
    fill: color-mix(in srgb, var(--accent) 24%, transparent);
    stroke: var(--accent);
    stroke-width: 1;
  }
  .source {
    fill: color-mix(in srgb, var(--accent) 12%, transparent);
  }
  .hint2 {
    color: var(--faint);
    font-size: 11px;
  }
  @media (prefers-reduced-motion: reduce) {
    .handle .knob {
      transition: none;
    }
  }
  .selbar .mono {
    margin-right: 6px;
  }
  .spin {
    width: 14px;
    height: 14px;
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
  @media (prefers-reduced-motion: reduce) {
    .box,
    .edge {
      transition: none;
    }
    .spin {
      animation-duration: 2s;
    }
  }
</style>
