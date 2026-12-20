<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { onMount, untrack } from 'svelte';
  import { app, type ErTab } from '../../state/app.svelte';
  import { saveMadeFile } from '../../api';
  import { layout, type Positions } from './erLayout';
  import type { ErTable } from '../../api/generated/ErTable';
  import type { ErLink } from '../../api/generated/ErLink';
  import type { TableDesign } from '../../api/generated/TableDesign';
  import type { ForeignKeyDesign } from '../../api/generated/ForeignKeyDesign';
  import { rpc } from '../../api';
  import Icon from '../../components/Icon.svelte';

  let { tab }: { tab: ErTab } = $props();

  const conn = $derived(app.conn(tab.connId));
  const model = $derived(tab.model);
  const posKey = $derived(`sonda.er.pos|${tab.connId}|${tab.schema}`);

  // ------------------------------------------------------------ settings

  type ColMode = 'all' | 'keys' | 'none';
  let colMode = $state<ColMode>((localStorage.getItem('sonda.er.cols') as ColMode) || 'all');
  $effect(() => localStorage.setItem('sonda.er.cols', colMode));

  // ------------------------------------------------------------ measuring

  const HEAD = 36;
  const ROW = 22;
  const PAD = 12;
  let fonts = { head: '600 13px sans-serif', mono: '12px monospace' };
  const ctx = typeof document !== 'undefined' ? document.createElement('canvas').getContext('2d') : null;
  function textW(s: string, font: string) {
    if (!ctx) return s.length * 7;
    ctx.font = font;
    return ctx.measureText(s).width;
  }
  function clip(s: string, max: number, font: string) {
    if (textW(s, font) <= max) return s;
    let t = s;
    while (t.length > 1 && textW(t + '…', font) > max) t = t.slice(0, -1);
    return t + '…';
  }

  interface Shape {
    t: ErTable;
    cols: ErTable['columns'];
    w: number;
    h: number;
    types: string[];
    count: string;
  }
  let fontTick = $state(0);
  const shapes = $derived.by(() => {
    void fontTick;
    const m = new Map<string, Shape>();
    for (const t of model?.tables ?? []) {
      const cols = colMode === 'all' ? t.columns : colMode === 'keys' ? t.columns.filter((c) => c.primaryKey || c.foreignKey) : [];
      const count = t.rowEstimate != null && t.rowEstimate >= 0 ? compact(t.rowEstimate) : '';
      const headW = 22 + textW(t.name, fonts.head) + (count ? 14 + textW(count, fonts.mono) : 0);
      const rowsW = Math.max(0, ...cols.map((c) => 20 + textW(c.name, fonts.mono) + 18 + Math.min(150, textW(c.dataType, fonts.mono))));
      const w = Math.round(Math.min(400, Math.max(180, headW, rowsW) + PAD * 2));
      const nameRoom = (c: (typeof cols)[number]) => w - PAD * 2 - 20 - 18 - textW(c.name, fonts.mono);
      m.set(t.name, {
        t,
        cols,
        w,
        h: HEAD + (cols.length ? cols.length * ROW + 10 : 0),
        types: cols.map((c) => clip(c.dataType, Math.max(30, nameRoom(c)), fonts.mono)),
        count,
      });
    }
    return m;
  });

  function compact(n: number) {
    if (n < 1000) return String(n);
    if (n < 1e6) return tr(`${(n / 1e3).toFixed(n < 1e4 ? 1 : 0).replace('.0', '')} mil`, `${(n / 1e3).toFixed(n < 1e4 ? 1 : 0).replace('.0', '')}K`);
    if (n < 1e9) return `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0).replace('.0', '')} mi`;
    return `${(n / 1e9).toFixed(1).replace('.0', '')} bi`;
  }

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

  function bounds() {
    let x1 = Infinity, y1 = Infinity, x2 = -Infinity, y2 = -Infinity;
    for (const [n, s] of shapes) {
      const p = pos[n];
      if (!p) continue;
      x1 = Math.min(x1, p.x);
      y1 = Math.min(y1, p.y);
      x2 = Math.max(x2, p.x + s.w);
      y2 = Math.max(y2, p.y + s.h);
    }
    return x1 === Infinity ? null : { x1, y1, x2, y2 };
  }

  // ------------------------------------------------------------ edges

  interface Drawn {
    l: ErLink;
    d: string;
    /** The curve's points: start, two controls, end. */
    c: [number, number, number, number, number, number, number, number];
    a: { x: number; y: number; dir: number };
    b: { x: number; y: number; dir: number };
    mid: { x: number; y: number };
  }
  function rowY(name: string, column: string | undefined) {
    const s = shapes.get(name)!;
    const p = pos[name];
    const i = column ? s.cols.findIndex((c) => c.name === column) : -1;
    return i < 0 ? p.y + HEAD / 2 : p.y + HEAD + 5 + i * ROW + ROW / 2;
  }
  const edges = $derived.by(() => {
    const out: Drawn[] = [];
    for (const l of model?.links ?? []) {
      const s = shapes.get(l.from);
      const t = shapes.get(l.to);
      const ps = pos[l.from];
      const pt = pos[l.to];
      if (!s || !t || !ps || !pt) continue;
      const sy = rowY(l.from, l.fromColumns[0]);
      const ty = rowY(l.to, l.toColumns[0]);
      let sx: number, tx: number, ds: number, dt: number;
      if (l.from === l.to) {
        sx = tx = ps.x + s.w;
        ds = dt = 1;
        const c = 46;
        out.push({ l, d: `M${sx},${sy} C${sx + c},${sy} ${tx + c},${ty} ${tx},${ty}`, c: [sx, sy, sx + c, sy, tx + c, ty, tx, ty], a: { x: sx, y: sy, dir: 1 }, b: { x: tx, y: ty, dir: 1 }, mid: { x: sx + c * 0.75, y: (sy + ty) / 2 } });
        continue;
      }
      if (pt.x >= ps.x + s.w + 24) [sx, tx, ds, dt] = [ps.x + s.w, pt.x, 1, -1];
      else if (pt.x + t.w + 24 <= ps.x) [sx, tx, ds, dt] = [ps.x, pt.x + t.w, -1, 1];
      else [sx, tx, ds, dt] = ps.x + s.w / 2 < pt.x + t.w / 2 ? [ps.x, pt.x, -1, -1] : [ps.x + s.w, pt.x + t.w, 1, 1];
      const c = Math.max(46, Math.abs(tx - sx) / 2.2);
      out.push({
        l,
        d: `M${sx},${sy} C${sx + ds * c},${sy} ${tx + dt * c},${ty} ${tx},${ty}`,
        c: [sx, sy, sx + ds * c, sy, tx + dt * c, ty, tx, ty],
        a: { x: sx, y: sy, dir: ds },
        b: { x: tx, y: ty, dir: dt },
        mid: { x: (sx + tx) / 2 + (ds === dt ? ds * c * 0.75 : 0), y: (sy + ty) / 2 },
      });
    }
    return out;
  });

  /** Crow's foot (many), or a bar (one), at the end that points out of `p`. */
  function endMark(p: { x: number; y: number; dir: number }, many: boolean, optional: boolean) {
    const d = p.dir;
    const parts: string[] = [];
    if (many) parts.push(`M${p.x + d * 12},${p.y} L${p.x},${p.y - 6} M${p.x + d * 12},${p.y} L${p.x},${p.y} M${p.x + d * 12},${p.y} L${p.x},${p.y + 6}`);
    else parts.push(`M${p.x + d * 7},${p.y - 6} L${p.x + d * 7},${p.y + 6}`);
    if (!optional) parts.push(`M${p.x + d * 17},${p.y - 6} L${p.x + d * 17},${p.y + 6}`);
    return parts.join(' ');
  }

  // ------------------------------------------------------------ view

  let host: HTMLDivElement;
  let size = $state({ w: 800, h: 600 });
  let view = $state({ x: 40, y: 40, k: 1 });

  // Pointer and wheel events can come several times a frame; the view
  // changes once per frame, with the latest value.
  let nextView: { x: number; y: number; k: number } | null = null;
  let viewFrame = 0;
  /** The view as it will be on the next frame. */
  const cur = () => nextView ?? view;
  /**
   * The zoom the drawing's level of detail follows: it changes once the view
   * rests, so zooming doesn't swap the drawing in the middle of a gesture.
   */
  let restK = $state(1);
  let animating = $state(false);
  $effect(() => {
    const k = view.k;
    if (!moving && !animating) untrack(() => (restK = k));
  });

  /** Panning or zooming right now: boxes and lines skip hover work. */
  let moving = $state(false);
  let movingTimer: ReturnType<typeof setTimeout> | undefined;
  function setView(v: { x: number; y: number; k: number }) {
    nextView = v;
    moving = true;
    clearTimeout(movingTimer);
    movingTimer = setTimeout(() => (moving = false), 180);
    if (!viewFrame)
      viewFrame = requestAnimationFrame(() => {
        viewFrame = 0;
        if (nextView) view = nextView;
        nextView = null;
      });
  }
  const reduced = typeof matchMedia !== 'undefined' && matchMedia('(prefers-reduced-motion: reduce)').matches;

  let anim = 0;
  function goTo(target: { x: number; y: number; k: number }, animate: boolean) {
    cancelAnimationFrame(anim);
    nextView = null;
    if (!animate || reduced) {
      view = target;
      return;
    }
    const from = { ...view };
    const t0 = performance.now();
    animating = true;
    const step = (now: number) => {
      const t = Math.min(1, (now - t0) / 260);
      const e = 1 - Math.pow(1 - t, 3);
      view = { x: from.x + (target.x - from.x) * e, y: from.y + (target.y - from.y) * e, k: from.k + (target.k - from.k) * e };
      if (t < 1) anim = requestAnimationFrame(step);
      else animating = false;
    };
    anim = requestAnimationFrame(step);
  }

  function fit(animate = true) {
    const b = bounds();
    if (!b) return;
    const k = Math.min(1.2, Math.max(0.15, Math.min((size.w - 80) / (b.x2 - b.x1), (size.h - 80) / (b.y2 - b.y1))));
    goTo({ k, x: (size.w - (b.x2 - b.x1) * k) / 2 - b.x1 * k, y: (size.h - (b.y2 - b.y1) * k) / 2 - b.y1 * k }, animate);
  }

  function zoomAt(factor: number, cx = size.w / 2, cy = size.h / 2) {
    const v = cur();
    const k = Math.min(2.5, Math.max(0.1, v.k * factor));
    const f = k / v.k;
    setView({ k, x: cx - (cx - v.x) * f, y: cy - (cy - v.y) * f });
  }

  function centerOn(name: string) {
    const p = pos[name];
    const s = shapes.get(name);
    if (!p || !s) return;
    const k = Math.max(view.k, 0.9);
    goTo({ k, x: size.w / 2 - (p.x + s.w / 2) * k, y: size.h / 2 - (p.y + s.h / 2) * k }, true);
  }

  onMount(() => {
    const css = getComputedStyle(document.documentElement);
    const display = css.getPropertyValue('--display').trim() || 'sans-serif';
    const mono = css.getPropertyValue('--mono').trim() || 'monospace';
    fonts = { head: `600 13px ${display}`, mono: `12px ${mono}` };
    document.fonts?.ready.then(() => fontTick++);
    fontTick++;
    const ro = new ResizeObserver(([e]) => (size = { w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(host);
    return () => {
      ro.disconnect();
      cancelAnimationFrame(anim);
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
      gesture = { kind: 'pinch', d: Math.hypot(a.x - b.x, a.y - b.y), k: view.k, cx: (a.x + b.x) / 2, cy: (a.y + b.y) / 2, vx: view.x, vy: view.y };
      return;
    }
    const p = local(e);
    if (name) {
      const at = pos[name];
      gesture = { kind: 'move', name, x: p.x, y: p.y, px: at.x, py: at.y, moved: false };
    } else {
      gesture = { kind: 'pan', x: p.x, y: p.y, vx: view.x, vy: view.y };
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
      const k = Math.min(2.5, Math.max(0.1, (g.k * Math.hypot(a.x - b.x, a.y - b.y)) / Math.max(1, g.d)));
      const f = k / g.k;
      setView({ k, x: g.cx - (g.cx - g.vx) * f, y: g.cy - (g.cy - g.vy) * f });
    } else if (g.kind === 'pan') {
      setView({ ...cur(), x: g.vx + p.x - g.x, y: g.vy + p.y - g.y });
    } else if (g.kind === 'link' && linkDrag) {
      const w = world(p);
      linkDrag.x = w.x;
      linkDrag.y = w.y;
      const t = hitColumn(w.x, w.y);
      linkDrag.target = t && !(t.table === linkDrag.from && t.col === linkDrag.col) ? t : null;
    } else if (g.kind === 'move') {
      const dx = (p.x - g.x) / view.k;
      const dy = (p.y - g.y) / view.k;
      if (!g.moved && Math.hypot(dx, dy) * view.k < 3) return;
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
      if (d?.target) void startFk(d.from, d.col, d.target.table, d.target.col);
      return;
    }
    if (g?.kind === 'move') {
      if (g.moved) savePositions();
      else selected = g.name;
    }
  }

  // ------------------------------------------------------------ editing keys with the mouse

  /** Keys can be drawn where the database has them and the connection may change it. */
  const editable = $derived(!!conn && !conn.readOnly && conn.driver !== 'clickhouse');

  /** A key being drawn: from a column's handle to the pointer. */
  let linkDrag = $state<{ from: string; col: string; x0: number; y0: number; x: number; y: number; target: { table: string; col: string } | null } | null>(null);

  function world(p: { x: number; y: number }) {
    return { x: (p.x - view.x) / view.k, y: (p.y - view.y) / view.k };
  }

  /** The column under a point of the diagram; the header means the primary key. */
  function hitColumn(wx: number, wy: number): { table: string; col: string } | null {
    for (const [name, s] of shapes) {
      const p = pos[name];
      if (!p || wx < p.x || wx > p.x + s.w || wy < p.y || wy > p.y + s.h) continue;
      if (!['table', 'partitioned'].includes(s.t.kind)) return null;
      if (wy < p.y + HEAD + 5) {
        const pk = s.t.columns.find((c) => c.primaryKey) ?? s.t.columns.find((c) => c.unique);
        return pk ? { table: name, col: pk.name } : null;
      }
      const i = Math.floor((wy - p.y - HEAD - 5) / ROW);
      const c = s.cols[Math.min(Math.max(i, 0), s.cols.length - 1)];
      return c ? { table: name, col: c.name } : null;
    }
    return null;
  }

  function startLink(e: PointerEvent, table: string, col: string) {
    if (e.button !== 0) return;
    e.stopPropagation();
    host.focus({ preventScroll: true });
    host.setPointerCapture?.(e.pointerId);
    pointers.set(e.pointerId, local(e));
    const s = shapes.get(table)!;
    const x0 = pos[table].x + s.w;
    const y0 = rowY(table, col);
    linkDrag = { from: table, col, x0, y0, x: x0, y: y0, target: null };
    gesture = { kind: 'link' };
    hover = null;
  }

  /** A new or removed key waiting for the person's yes, with its SQL. */
  let fkDraft = $state<{
    mode: 'add' | 'drop';
    table: string;
    fk: ForeignKeyDesign;
    design: TableDesign;
    statements: string[] | null;
    note: string | null;
    error: string | null;
    busy: boolean;
  } | null>(null);

  function keyName(table: string, col: string) {
    return `fk_${table}_${col}`.replace(/[^\p{L}\p{N}_]+/gu, '_').slice(0, 60);
  }

  async function planFk() {
    const d = fkDraft;
    if (!d) return;
    d.busy = true;
    d.error = null;
    try {
      const r = await rpc('designTable', { id: tab.connId, design: $state.snapshot(d.design) as TableDesign, dryRun: true });
      d.statements = r.statements;
      d.note = r.note ?? null;
      if (r.error) d.error = r.error.message;
    } catch (e) {
      d.error = String((e as Error).message ?? e);
    } finally {
      d.busy = false;
    }
  }

  async function startFk(from: string, col: string, to: string, toCol: string) {
    try {
      const design = await rpc('tableDesign', { id: tab.connId, schema: tab.schema, name: from });
      const fk: ForeignKeyDesign = { original: null, name: keyName(from, col), columns: [col], refSchema: tab.schema, refTable: to, refColumns: [toCol], onDelete: null, onUpdate: null };
      design.foreignKeys.push(fk);
      fkDraft = { mode: 'add', table: from, fk, design, statements: null, note: null, error: null, busy: false };
      await planFk();
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async function startDrop(l: ErLink) {
    edgeHover = null;
    if (!editable) return;
    try {
      const design = await rpc('tableDesign', { id: tab.connId, schema: tab.schema, name: l.from });
      const fk = design.foreignKeys.find((f) => f.original === l.name || f.name === l.name);
      if (!fk) throw new Error(tr(`Não achei a chave ${l.name} em ${l.from}.`, `Couldn't find the key ${l.name} in ${l.from}.`));
      design.foreignKeys = design.foreignKeys.filter((f) => f !== fk);
      fkDraft = { mode: 'drop', table: l.from, fk, design, statements: null, note: null, error: null, busy: false };
      await planFk();
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    }
  }

  // The name and ON DELETE live in the design: change them there and plan again.
  function setFk(patch: Partial<ForeignKeyDesign>) {
    const d = fkDraft;
    if (!d || d.mode !== 'add') return;
    const live = d.design.foreignKeys[d.design.foreignKeys.length - 1];
    Object.assign(live, patch);
    Object.assign(d.fk, patch);
    void planFk();
  }

  async function applyFk() {
    const d = fkDraft;
    if (!d) return;
    d.busy = true;
    d.error = null;
    try {
      const r = await rpc('designTable', { id: tab.connId, design: $state.snapshot(d.design) as TableDesign, dryRun: false });
      if (r.error || !r.saved) {
        d.error = r.error?.message ?? tr('Nada foi salvo.', 'Nothing was saved.');
        return;
      }
      app.notify(d.mode === 'add' ? tr(`Chave ${d.fk.name} criada`, `Key ${d.fk.name} created`) : tr(`Chave ${d.fk.name} excluída`, `Key ${d.fk.name} deleted`), 'ok');
      fkDraft = null;
      void app.loadDiagram(tab);
    } catch (e) {
      d.error = String((e as Error).message ?? e);
    } finally {
      if (fkDraft) fkDraft.busy = false;
    }
  }

  function wheel(e: WheelEvent) {
    e.preventDefault();
    const p = local(e);
    if (e.ctrlKey || e.metaKey) zoomAt(Math.exp(-e.deltaY * 0.01), p.x, p.y);
    else {
      const v = cur();
      setView({ ...v, x: v.x - e.deltaX, y: v.y - e.deltaY });
    }
  }

  function key(e: KeyboardEvent) {
    if ((e.target as HTMLElement).closest('input, select, button')) return;
    const step = e.shiftKey ? 160 : 60;
    if (e.key === '+' || e.key === '=') zoomAt(1.2);
    else if (e.key === '-') zoomAt(1 / 1.2);
    else if (e.key === '0' || e.key === 'f') fit();
    else if (e.key === 'ArrowLeft') setView({ ...cur(), x: cur().x + step });
    else if (e.key === 'ArrowRight') setView({ ...cur(), x: cur().x - step });
    else if (e.key === 'ArrowUp') setView({ ...cur(), y: cur().y + step });
    else if (e.key === 'ArrowDown') setView({ ...cur(), y: cur().y - step });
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
    if (t) app.openTable(tab.connId, tab.schema, name, t.kind);
  }

  function edgeLabel(l: ErLink) {
    return `${l.from}.${l.fromColumns.join(', ')} → ${l.to}.${l.toColumns.join(', ')}`;
  }

  // ------------------------------------------------------------ minimap

  const MM = { w: 176, h: 118 };
  const mini = $derived.by(() => {
    void view;
    const b = bounds();
    if (!b) return null;
    const pad = 40;
    const W = b.x2 - b.x1 + pad * 2;
    const H = b.y2 - b.y1 + pad * 2;
    const s = Math.min(MM.w / W, MM.h / H);
    const ox = (MM.w - W * s) / 2 - (b.x1 - pad) * s;
    const oy = (MM.h - H * s) / 2 - (b.y1 - pad) * s;
    return { s, ox, oy };
  });
  function miniJump(e: PointerEvent) {
    if (!mini || (e.type === 'pointermove' && e.buttons !== 1)) return;
    (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    const r = (e.currentTarget as Element).getBoundingClientRect();
    const wx = (e.clientX - r.left - mini.ox) / mini.s;
    const wy = (e.clientY - r.top - mini.oy) / mini.s;
    const v = cur();
    setView({ ...v, x: size.w / 2 - wx * v.k, y: size.h / 2 - wy * v.k });
  }

  // ------------------------------------------------------------ export

  let svgEl: SVGSVGElement;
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
  let region = $state<{ x1: number; y1: number; x2: number; y2: number } | null>(null);
  $effect(() => {
    const v = view;
    const { w, h } = size;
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

  /** Boxes to draw: all of them when exporting, else those in the region. */
  const drawn = $derived.by(() => {
    const r = region;
    const all = [...shapes.values()];
    if (exporting || !r || all.length <= 40) return all;
    const keep = gesture?.kind === 'move' ? gesture.name : null;
    return all.filter((s) => {
      const p = pos[s.t.name];
      if (!p) return false;
      if (s.t.name === keep || s.t.name === selected) return true;
      return p.x < r.x2 && p.x + s.w > r.x1 && p.y < r.y2 && p.y + s.h > r.y1;
    });
  });

  /**
   * Lines to draw. A line that reaches past the drawn region is cut to the
   * part inside it: painting a long curve costs its whole length, even off
   * screen, and a few long ones were most of the cost of a frame.
   */
  const drawnEdges = $derived.by(() => {
    const r = region;
    if (exporting || !r || shapes.size <= 40) return edges;
    const k = untrack(() => view.k);
    const out: Drawn[] = [];
    for (const e of edges) {
      const [x0, y0, x1, y1, x2, y2, x3, y3] = e.c;
      const bx1 = Math.min(x0, x1, x2, x3);
      const bx2 = Math.max(x0, x1, x2, x3);
      const by1 = Math.min(y0, y1, y2, y3);
      const by2 = Math.max(y0, y1, y2, y3);
      if (bx1 >= r.x2 || bx2 <= r.x1 || by1 >= r.y2 || by2 <= r.y1) continue;
      if (bx1 >= r.x1 && bx2 <= r.x2 && by1 >= r.y1 && by2 <= r.y2) {
        out.push(e);
        continue;
      }
      out.push({ ...e, d: clippedCurve(e.c, r, k) });
    }
    return out;
  });

  /** The parts of a cubic curve inside `r`, as straight runs fine enough to look curved. */
  function clippedCurve(c: Drawn['c'], r: { x1: number; y1: number; x2: number; y2: number }, k: number) {
    const [x0, y0, x1, y1, x2, y2, x3, y3] = c;
    const len = Math.hypot(x1 - x0, y1 - y0) + Math.hypot(x2 - x1, y2 - y1) + Math.hypot(x3 - x2, y3 - y2);
    // About 8 screen pixels per step at up to twice this zoom (the region is
    // rebuilt before the zoom grows more than that).
    const n = Math.max(8, Math.min(300, Math.ceil((len * k * 2.5) / 8)));
    const inside = (x: number, y: number) => x >= r.x1 && x <= r.x2 && y >= r.y1 && y <= r.y2;
    let d = '';
    let open = false;
    let px = x0;
    let py = y0;
    for (let i = 1; i <= n; i++) {
      const t = i / n;
      const u = 1 - t;
      const x = u * u * u * x0 + 3 * u * u * t * x1 + 3 * u * t * t * x2 + t * t * t * x3;
      const y = u * u * u * y0 + 3 * u * u * t * y1 + 3 * u * t * t * y2 + t * t * t * y3;
      if (inside(px, py) || inside(x, y)) {
        if (!open) d += `M${px.toFixed(1)},${py.toFixed(1)}`;
        d += `L${x.toFixed(1)},${y.toFixed(1)}`;
        open = true;
      } else open = false;
      px = x;
      py = y;
    }
    return d || 'M0,0';
  }

  const STYLE_PROPS = ['fill', 'stroke', 'stroke-width', 'stroke-dasharray', 'opacity', 'font-family', 'font-size', 'font-weight', 'text-anchor', 'dominant-baseline', 'paint-order'];

  function standalone(): { svg: string; w: number; h: number } | null {
    const b = bounds();
    if (!b) return null;
    const pad = 32;
    const w = Math.ceil(b.x2 - b.x1 + pad * 2);
    const h = Math.ceil(b.y2 - b.y1 + pad * 2);
    const clone = worldEl.cloneNode(true) as SVGGElement;
    const src = [worldEl, ...worldEl.querySelectorAll('*')];
    const dst = [clone, ...clone.querySelectorAll('*')];
    src.forEach((el, i) => {
      const cs = getComputedStyle(el);
      const out = dst[i] as SVGElement;
      out.removeAttribute('class');
      out.style.cssText = STYLE_PROPS.map((p) => `${p}:${cs.getPropertyValue(p)}`).join(';');
    });
    clone.querySelectorAll('.hit, [data-noexport]').forEach((n) => n.remove());
    clone.setAttribute('transform', `translate(${pad - b.x1} ${pad - b.y1})`);
    const bg = getComputedStyle(host).getPropertyValue('--bg').trim() || '#ffffff';
    const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><rect width="100%" height="100%" fill="${bg}"/>${new XMLSerializer().serializeToString(clone)}</svg>`;
    return { svg, w, h };
  }

  async function exportAs(kind: 'svg' | 'png') {
    hover = null;
    selected = null;
    edgeHover = null;
    exporting = true;
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
    try {
      const made = standalone();
      if (!made) return;
      const base = `diagrama-${tab.schema}`;
      let where: string | null;
      if (kind === 'svg') where = await saveMadeFile({ text: made.svg }, `${base}.svg`, 'SVG');
      else {
        const img = new Image();
        img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(made.svg)}`;
        await img.decode();
        const scale = Math.min(2, 16000 / Math.max(made.w, made.h));
        const canvas = document.createElement('canvas');
        canvas.width = Math.round(made.w * scale);
        canvas.height = Math.round(made.h * scale);
        canvas.getContext('2d')!.drawImage(img, 0, 0, canvas.width, canvas.height);
        where = await saveMadeFile({ dataUrl: canvas.toDataURL('image/png') }, `${base}.png`, 'PNG');
      }
      if (where) app.notify(tr(`Diagrama salvo em ${where}`, `Diagram saved to ${where}`), 'ok');
    } catch (e) {
      app.notify(tr(`Não consegui salvar o diagrama: ${(e as Error).message ?? e}`, `Couldn't save the diagram: ${(e as Error).message ?? e}`), 'error');
    } finally {
      exporting = false;
    }
  }

  const KIND_ICON: Record<string, string> = { table: 'table', partitioned: 'partitioned', foreign: 'foreign', view: 'view', matview: 'matview', dictionary: 'dictionary' };
  const notes = $derived.by(() => {
    const m = model;
    if (!m) return [];
    const n: string[] = [];
    if (conn?.driver === 'clickhouse') n.push(tr('O ClickHouse não tem chaves estrangeiras: o diagrama mostra só as tabelas.', 'ClickHouse has no foreign keys: the diagram shows only the tables.'));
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
            void app.loadDiagram(tab);
          }}
        /> Views
      </label>
      <button class="btn sm ghost" title={tr('Organizar de novo', 'Arrange again')} onclick={relayout} disabled={!model}><Icon name="wand" size={14} />{tr('Organizar', 'Arrange')}</button>
      <button class="btn sm ghost icon" title={tr('Recarregar', 'Reload')} aria-label={tr('Recarregar', 'Reload')} onclick={() => app.loadDiagram(tab)}><Icon name="refresh" size={14} /></button>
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
    class:moving
    class:big={shapes.size > 60}
    style:background-size="{24 * view.k}px {24 * view.k}px"
    style:background-position="{view.x}px {view.y}px"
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

    <svg bind:this={svgEl} class="svg" width={size.w} height={size.h}>
      <g bind:this={worldEl} transform="translate({view.x} {view.y}) scale({view.k})">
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
                  void startDrop(e.l);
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
              onpointerenter={() => !gesture && !moving && (hover = s.t.name)}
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
        <button class="btn icon sm ghost" aria-label={tr('Diminuir', 'Zoom out')} onclick={() => zoomAt(1 / 1.2)}>−</button>
        <button class="pct" title={tr('Ajustar à tela (0)', 'Fit to screen (0)')} onclick={() => fit()}>{Math.round(view.k * 100)}%</button>
        <button class="btn icon sm ghost" aria-label={tr('Aumentar', 'Zoom in')} onclick={() => zoomAt(1.2)}>+</button>
        <span class="vsep"></span>
        <button class="btn icon sm ghost" title={tr('Ajustar à tela', 'Fit to screen')} aria-label={tr('Ajustar à tela', 'Fit to screen')} onclick={() => fit()}><Icon name="fit" size={14} /></button>
      </div>
      {#if mini && shapes.size > 1}
        <svg
          class="mini"
          width={MM.w}
          height={MM.h}
          role="presentation"
          onpointerdown={(e) => {
            e.stopPropagation();
            miniJump(e);
          }}
          onpointermove={miniJump}
        >
          {#each [...shapes.values()] as s (s.t.name)}
            {@const p = pos[s.t.name]}
            {#if p}<rect class:sel={selected === s.t.name} x={mini.ox + p.x * mini.s} y={mini.oy + p.y * mini.s} width={Math.max(2, s.w * mini.s)} height={Math.max(2, s.h * mini.s)} rx="1.5" />{/if}
          {/each}
          <rect class="port" x={mini.ox + (-view.x / view.k) * mini.s} y={mini.oy + (-view.y / view.k) * mini.s} width={(size.w / view.k) * mini.s} height={(size.h / view.k) * mini.s} rx="2" />
        </svg>
      {/if}
      {#if fkDraft}
        {@const d = fkDraft}
        <div class="fkpanel" onpointerdown={(e) => e.stopPropagation()} role="dialog" aria-label={d.mode === 'add' ? tr('Nova chave estrangeira', 'New foreign key') : tr('Excluir chave estrangeira', 'Delete foreign key')} tabindex="-1">
          <header>
            <span class="fkic" class:drop={d.mode === 'drop'}><Icon name={d.mode === 'add' ? 'link' : 'trash'} size={15} /></span>
            <div>
              <strong>{d.mode === 'add' ? tr('Nova chave estrangeira', 'New foreign key') : tr('Excluir chave estrangeira', 'Delete foreign key')}</strong>
              <span class="mono path">{d.table}.{d.fk.columns.join(', ')} → {d.fk.refTable}.{d.fk.refColumns.join(', ')}</span>
            </div>
          </header>
          {#if d.mode === 'add'}
            <div class="fkrow">
              <label>{tr('Nome', 'Name')}<input class="input sm mono" value={d.fk.name} onchange={(e) => setFk({ name: (e.target as HTMLInputElement).value })} /></label>
              <label>{tr('Ao excluir a linha referenciada', 'When the referenced row is deleted')}
                <select class="input sm" value={d.fk.onDelete ?? ''} onchange={(e) => setFk({ onDelete: (e.target as HTMLSelectElement).value || null })}>
                  <option value="">{tr('Impedir (padrão)', 'Prevent it (default)')}</option>
                  <option value="CASCADE">{tr('Excluir junto (CASCADE)', 'Delete together (CASCADE)')}</option>
                  <option value="SET NULL">{tr('Deixar vazio (SET NULL)', 'Set to empty (SET NULL)')}</option>
                  <option value="RESTRICT">{tr('Recusar (RESTRICT)', 'Refuse (RESTRICT)')}</option>
                </select>
              </label>
            </div>
          {/if}
          {#if d.statements}
            <pre class="fksql scroll-thin">{d.statements.join(';\n\n')};</pre>
          {:else if d.busy}
            <p class="fkwait"><span class="spin"></span>{tr('Montando o SQL…', 'Building the SQL…')}</p>
          {/if}
          {#if d.note}<p class="fknote"><Icon name="info" size={12} />{d.note}</p>{/if}
          {#if d.error}<p class="fkerr"><Icon name="warn" size={13} />{d.error}</p>{/if}
          <footer>
            <button class="btn sm ghost" onclick={() => (fkDraft = null)} disabled={d.busy}>{tr('Cancelar', 'Cancel')}</button>
            <button class="btn sm {d.mode === 'add' ? 'primary' : 'danger'}" onclick={applyFk} disabled={d.busy || !d.statements?.length}>
              {#if d.busy}<span class="spin"></span>{/if}{d.mode === 'add' ? tr('Criar chave', 'Create key') : tr('Excluir chave', 'Delete key')}
            </button>
          </footer>
        </div>
      {:else if selected && shapes.get(selected)}
        <div class="selbar" onpointerdown={(e) => e.stopPropagation()} role="toolbar" aria-label={tr('Tabela escolhida', 'Chosen table')} tabindex="-1">
          <span class="mono">{selected}</span>
          <button class="btn sm ghost" onclick={() => selected && openData(selected)}><Icon name="table" size={13} />{tr('Abrir dados', 'Open data')}</button>
          {#if ['table', 'partitioned'].includes(shapes.get(selected)?.t.kind ?? '')}
            <button class="btn sm ghost" onclick={() => selected && app.openDesign(tab.connId, tab.schema, selected)}><Icon name="edit" size={13} />{tr('Estrutura', 'Structure')}</button>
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
  .mini {
    position: absolute;
    right: 14px;
    bottom: 14px;
    border-radius: 10px;
    background: var(--panel);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    cursor: pointer;
  }
  .mini rect {
    fill: var(--line);
  }
  .mini rect.sel {
    fill: var(--accent);
  }
  .mini .port {
    fill: color-mix(in srgb, var(--accent) 10%, transparent);
    stroke: var(--accent);
    stroke-width: 1.2;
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
  .fkpanel {
    position: absolute;
    left: 50%;
    bottom: 14px;
    transform: translateX(-50%);
    width: min(560px, calc(100% - 28px));
    padding: 14px 16px 12px;
    border-radius: 12px;
    background: var(--panel);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    font-size: 13px;
    color: var(--ink);
    cursor: default;
    animation: rise 0.16s ease-out;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translate(-50%, 8px);
    }
  }
  .fkpanel header {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-bottom: 12px;
  }
  .fkpanel header div {
    display: grid;
    gap: 2px;
    min-width: 0;
  }
  .fkic {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent);
    flex: none;
  }
  .fkic.drop {
    background: color-mix(in srgb, var(--red) 14%, transparent);
    color: var(--red);
  }
  .path {
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .fkrow {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    margin-bottom: 10px;
  }
  .fkrow label {
    display: grid;
    gap: 5px;
    font-size: 12px;
    color: var(--muted);
  }
  .fksql {
    margin: 0;
    max-height: 140px;
    overflow: auto;
    padding: 9px 11px;
    border-radius: 8px;
    background: var(--bg);
    border: 1px solid var(--line-soft);
    font: 12px/1.5 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
  }
  .fkwait,
  .fknote,
  .fkerr {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    margin: 8px 0 0;
    font-size: 12px;
    color: var(--muted);
  }
  .fkerr {
    color: var(--red);
  }
  .fkpanel footer {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    margin-top: 12px;
  }
  @media (prefers-reduced-motion: reduce) {
    .fkpanel {
      animation: none;
    }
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
