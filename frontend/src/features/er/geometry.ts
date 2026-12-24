/** The drawing of a diagram, apart from the screen: how big each table is, where each line goes and what is under a point. */
import type { ErLink } from '../../api/generated/ErLink';
import type { ErTable } from '../../api/generated/ErTable';
import { tr } from '../../lib/i18n';
import type { Positions } from './erLayout';

export const HEAD = 36;
export const ROW = 22;
export const PAD = 12;

export type ColMode = 'all' | 'keys' | 'none';
export interface Fonts {
  head: string;
  mono: string;
}
export interface Rect {
  x1: number;
  y1: number;
  x2: number;
  y2: number;
}
export interface Shape {
  t: ErTable;
  cols: ErTable['columns'];
  w: number;
  h: number;
  types: string[];
  count: string;
}
export type Shapes = Map<string, Shape>;
/** A link, drawn. */
export interface Drawn {
  l: ErLink;
  d: string;
  /** The curve's points: start, two controls, end. */
  c: [number, number, number, number, number, number, number, number];
  a: { x: number; y: number; dir: number };
  b: { x: number; y: number; dir: number };
  mid: { x: number; y: number };
}

const ctx = typeof document !== 'undefined' ? document.createElement('canvas').getContext('2d') : null;
function textW(s: string, font: string) {
  if (!ctx) return s.length * 7;
  ctx.font = font;
  return ctx.measureText(s).width;
}
/** The text cut to fit. */
export function clip(s: string, max: number, font: string) {
  if (textW(s, font) <= max) return s;
  let t = s;
  while (t.length > 1 && textW(t + '…', font) > max) t = t.slice(0, -1);
  return t + '…';
}


export function shapesOf(tables: ErTable[], colMode: ColMode, fonts: Fonts): Shapes {
  const m = new Map<string, Shape>();
  for (const t of tables) {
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
}

function compact(n: number) {
  if (n < 1000) return String(n);
  if (n < 1e6) return tr(`${(n / 1e3).toFixed(n < 1e4 ? 1 : 0).replace('.0', '')} mil`, `${(n / 1e3).toFixed(n < 1e4 ? 1 : 0).replace('.0', '')}K`);
  if (n < 1e9) return `${(n / 1e6).toFixed(n < 1e7 ? 1 : 0).replace('.0', '')} mi`;
  return `${(n / 1e9).toFixed(1).replace('.0', '')} bi`;
}

/** The corner of everything; null with nothing placed. */
export function boundsOf(shapes: Shapes, pos: Positions): Rect | null {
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

/** The height of a column of a table; of its name, without one. */
export function rowY(shapes: Shapes, pos: Positions, name: string, column: string | undefined) {
  const s = shapes.get(name)!;
  const p = pos[name];
  const i = column ? s.cols.findIndex((c) => c.name === column) : -1;
  return i < 0 ? p.y + HEAD / 2 : p.y + HEAD + 5 + i * ROW + ROW / 2;
}

export function edgesOf(links: ErLink[], shapes: Shapes, pos: Positions): Drawn[] {
  const out: Drawn[] = [];
  for (const l of links) {
    const s = shapes.get(l.from);
    const t = shapes.get(l.to);
    const ps = pos[l.from];
    const pt = pos[l.to];
    if (!s || !t || !ps || !pt) continue;
    const sy = rowY(shapes, pos, l.from, l.fromColumns[0]);
    const ty = rowY(shapes, pos, l.to, l.toColumns[0]);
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
}

/** Crow's foot (many), or a bar (one), at the end that points out of `p`. */
export function endMark(p: { x: number; y: number; dir: number }, many: boolean, optional: boolean) {
  const d = p.dir;
  const parts: string[] = [];
  if (many) parts.push(`M${p.x + d * 12},${p.y} L${p.x},${p.y - 6} M${p.x + d * 12},${p.y} L${p.x},${p.y} M${p.x + d * 12},${p.y} L${p.x},${p.y + 6}`);
  else parts.push(`M${p.x + d * 7},${p.y - 6} L${p.x + d * 7},${p.y + 6}`);
  if (!optional) parts.push(`M${p.x + d * 17},${p.y - 6} L${p.x + d * 17},${p.y + 6}`);
  return parts.join(' ');
}

/** The column under a point of the diagram; the header means the primary key. */
export function columnAt(shapes: Shapes, pos: Positions, wx: number, wy: number): { table: string; col: string } | null {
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

/** The boxes that show in a region, besides the ones that must stay. */
export const boxesIn = (shapes: Shapes, pos: Positions, r: Rect, keep: (string | null)[]): Shape[] =>
  [...shapes.values()].filter((s) => {
    const p = pos[s.t.name];
    if (!p) return false;
    if (keep.includes(s.t.name)) return true;
    return p.x < r.x2 && p.x + s.w > r.x1 && p.y < r.y2 && p.y + s.h > r.y1;
  });

/**
 * The lines that show in a region. A line that reaches past it is cut to the
 * part inside: painting a long curve costs its whole length, even off
 * screen, and a few long ones were most of the cost of a frame.
 */
export function edgesIn(edges: Drawn[], r: Rect, k: number): Drawn[] {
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
}

/** The parts of a cubic curve inside `r`, as straight runs fine enough to look curved. */
function clippedCurve(c: Drawn['c'], r: Rect, k: number) {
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
