// Reads the spatial values a database can hand back and turns them into
// simple shapes to draw: PostGIS (EWKB in hex, WKT, GeoJSON), MySQL (SRID +
// WKB), ClickHouse (Point, Ring, Polygon... as tuples) and PostgreSQL's own
// point, box, path, polygon and circle types.

import { locale, tr } from './i18n';
export type Pt = [number, number];
export interface Part {
  kind: 'point' | 'line' | 'poly';
  /** A point has one ring of one point; a line one ring; a polygon its outer ring then holes. */
  rings: Pt[][];
}
export interface Geo {
  type: string;
  srid: number | null;
  parts: Part[];
}

const SPATIAL = /^(geometry|geography|point|linestring|polygon|multipoint|multilinestring|multipolygon|geometrycollection|geomcollection|ring|box|path|lseg|circle)\b/i;

/** Column types worth trying as a map. */
export function isSpatialType(typeName: string): boolean {
  return SPATIAL.test(typeName.trim()) || /^(public\.)?(geometry|geography)/i.test(typeName.trim());
}

const WKT_HEAD = /^\s*(SRID=\d+;\s*)?(POINT|LINESTRING|POLYGON|MULTIPOINT|MULTILINESTRING|MULTIPOLYGON|GEOMETRYCOLLECTION|TRIANGLE|TIN|POLYHEDRALSURFACE)\b/i;

/** Hex in any of the spellings the drivers use: `\x0101…`, `0x0101…`, `X'0101…'` or bare. */
export function hexBytes(v: string): Uint8Array | null {
  let s = v.trim();
  if (s.startsWith('\\x')) s = s.slice(2);
  else if (/^0x/i.test(s)) s = s.slice(2);
  else if (/^X'.*'$/is.test(s)) s = s.slice(2, -1);
  if (s.length < 2 || s.length % 2 || !/^[0-9a-f]+$/i.test(s)) return null;
  const out = new Uint8Array(s.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(s.substr(i * 2, 2), 16);
  return out;
}

export function parseGeometry(v: unknown, typeName = ''): Geo | null {
  if (v === null || v === undefined || typeof v === 'boolean') return null;
  if (typeof v === 'object') return fromGeoJson(v);
  const s = String(v).trim();
  if (!s) return null;
  const spatial = isSpatialType(typeName);
  try {
    if (WKT_HEAD.test(s)) return fromWkt(s);
    if (s.startsWith('{')) {
      const j = JSON.parse(s);
      return fromGeoJson(j);
    }
    if (!spatial) return null;
    const bytes = hexBytes(s);
    if (bytes) return fromWkbAny(bytes);
    return fromTuples(s, typeName);
  } catch {
    return null;
  }
}

// ------------------------------------------------------------------ WKB

class Reader {
  o = 0;
  le = true;
  constructor(private v: DataView) {}
  u8() {
    return this.v.getUint8(this.o++);
  }
  u32() {
    const n = this.v.getUint32(this.o, this.le);
    this.o += 4;
    return n;
  }
  f64() {
    const n = this.v.getFloat64(this.o, this.le);
    this.o += 8;
    return n;
  }
  get done() {
    return this.o >= this.v.byteLength;
  }
}

const NAMES = ['', 'Point', 'LineString', 'Polygon', 'MultiPoint', 'MultiLineString', 'MultiPolygon', 'GeometryCollection'];

function readWkb(r: Reader, out: Part[], depth = 0): { type: string; srid: number | null } {
  if (depth > 8) throw new Error(tr('aninhado demais', 'nested too deeply'));
  const order = r.u8();
  if (order > 1) throw new Error(tr('ordem de bytes', 'byte order'));
  r.le = order === 1;
  let t = r.u32();
  let srid: number | null = null;
  let dims = 2;
  if (t & 0x20000000) srid = 0;
  if (t & 0x80000000) dims++;
  if (t & 0x40000000) dims++;
  t &= 0x0fffffff;
  if (t >= 1000 && t < 4000) {
    dims += t >= 3000 ? 2 : 1;
    t %= 1000;
  }
  if (srid !== null) srid = r.u32();
  const pt = (): Pt => {
    const x = r.f64();
    const y = r.f64();
    for (let i = 2; i < dims; i++) r.f64();
    return [x, y];
  };
  const ring = (): Pt[] => {
    const n = r.u32();
    if (n > 5_000_000) throw new Error(tr('grande demais', 'too large'));
    const a: Pt[] = [];
    for (let i = 0; i < n; i++) a.push(pt());
    return a;
  };
  switch (t) {
    case 1: {
      const p = pt();
      if (!Number.isNaN(p[0])) out.push({ kind: 'point', rings: [[p]] });
      break;
    }
    case 2:
      out.push({ kind: 'line', rings: [ring()] });
      break;
    case 3: {
      const n = r.u32();
      const rings: Pt[][] = [];
      for (let i = 0; i < n; i++) rings.push(ring());
      if (rings.length) out.push({ kind: 'poly', rings });
      break;
    }
    case 4:
    case 5:
    case 6:
    case 7: {
      const n = r.u32();
      const le = r.le;
      for (let i = 0; i < n; i++) readWkb(r, out, depth + 1);
      r.le = le;
      break;
    }
    default:
      throw new Error(tr('tipo desconhecido ', 'unknown type ') + t);
  }
  return { type: NAMES[t] ?? 'Geometry', srid };
}

function tryWkb(bytes: Uint8Array, offset: number): Geo | null {
  try {
    const r = new Reader(new DataView(bytes.buffer, bytes.byteOffset + offset, bytes.byteLength - offset));
    const parts: Part[] = [];
    const head = readWkb(r, parts);
    if (!r.done) return null;
    return { type: head.type, srid: head.srid, parts };
  } catch {
    return null;
  }
}

/** PostGIS EWKB, ISO WKB, or MySQL's internal form (4-byte SRID then WKB). Only a read that uses every byte counts. */
function fromWkbAny(bytes: Uint8Array): Geo | null {
  const plain = tryWkb(bytes, 0);
  if (plain) return plain;
  if (bytes.length > 9) {
    const g = tryWkb(bytes, 4);
    if (g) {
      g.srid = new DataView(bytes.buffer, bytes.byteOffset, 4).getUint32(0, true);
      return g;
    }
  }
  return null;
}

// ------------------------------------------------------------------ WKT

type Nest = Nest[] | Pt;

function fromWkt(src: string): Geo | null {
  let s = src.trim();
  let srid: number | null = null;
  const m = /^SRID=(\d+);\s*/i.exec(s);
  if (m) {
    srid = Number(m[1]);
    s = s.slice(m[0].length);
  }
  let i = 0;
  const ws = () => {
    while (i < s.length && /\s/.test(s[i])) i++;
  };
  const word = () => {
    ws();
    const st = i;
    while (i < s.length && /[A-Za-z]/.test(s[i])) i++;
    return s.slice(st, i).toUpperCase();
  };
  const list = (): Nest => {
    ws();
    if (s[i] !== '(') throw new Error('esperava (');
    i++;
    const items: Nest[] = [];
    for (;;) {
      ws();
      if (s[i] === '(') items.push(list());
      else {
        const st = i;
        while (i < s.length && s[i] !== ',' && s[i] !== ')') i++;
        const nums = s.slice(st, i).trim().split(/\s+/).map(Number);
        if (nums.length < 2 || nums.some((n) => Number.isNaN(n))) throw new Error('coordenada');
        items.push([nums[0], nums[1]] as Pt);
      }
      ws();
      if (s[i] === ',') {
        i++;
        continue;
      }
      if (s[i] === ')') {
        i++;
        return items;
      }
      throw new Error('esperava , ou )');
    }
  };
  const parts: Part[] = [];
  const one = (): string => {
    const t = word();
    const mod = (() => {
      const save = i;
      const w = word();
      if (w === 'Z' || w === 'M' || w === 'ZM') return w;
      i = save;
      return '';
    })();
    void mod;
    ws();
    if (s.slice(i, i + 5).toUpperCase() === 'EMPTY') {
      i += 5;
      return t;
    }
    if (t === 'GEOMETRYCOLLECTION') {
      ws();
      i++; // (
      for (;;) {
        one();
        ws();
        if (s[i] === ',') {
          i++;
          continue;
        }
        i++; // )
        break;
      }
      return t;
    }
    const body = list() as Nest[];
    const isPt = (x: Nest): x is Pt => typeof x[0] === 'number';
    const pts = (xs: Nest[]): Pt[] => xs.map((x) => (isPt(x) ? x : (x as Nest[])[0] as Pt));
    if (t === 'POINT') parts.push({ kind: 'point', rings: [[body[0] as Pt]] });
    else if (t === 'MULTIPOINT') for (const p of pts(body)) parts.push({ kind: 'point', rings: [[p]] });
    else if (t === 'LINESTRING') parts.push({ kind: 'line', rings: [pts(body)] });
    else if (t === 'MULTILINESTRING') for (const l of body) parts.push({ kind: 'line', rings: [pts(l as Nest[])] });
    else if (t === 'POLYGON' || t === 'TRIANGLE') parts.push({ kind: 'poly', rings: body.map((r) => pts(r as Nest[])) });
    else if (t === 'MULTIPOLYGON' || t === 'TIN' || t === 'POLYHEDRALSURFACE') for (const p of body) parts.push({ kind: 'poly', rings: (p as Nest[]).map((r) => pts(r as Nest[])) });
    else throw new Error('tipo ' + t);
    return t;
  };
  const t = one();
  const name = { POINT: 'Point', LINESTRING: 'LineString', POLYGON: 'Polygon', MULTIPOINT: 'MultiPoint', MULTILINESTRING: 'MultiLineString', MULTIPOLYGON: 'MultiPolygon', GEOMETRYCOLLECTION: 'GeometryCollection' }[t] ?? t;
  return { type: name, srid, parts };
}

// ------------------------------------------------------------------ GeoJSON

function fromGeoJson(j: any): Geo | null {
  if (!j || typeof j !== 'object' || typeof j.type !== 'string') return null;
  const parts: Part[] = [];
  const add = (g: any) => {
    if (!g) return;
    const c = g.coordinates;
    const p2 = (p: number[]): Pt => [Number(p[0]), Number(p[1])];
    switch (g.type) {
      case 'Point':
        parts.push({ kind: 'point', rings: [[p2(c)]] });
        break;
      case 'MultiPoint':
        for (const p of c) parts.push({ kind: 'point', rings: [[p2(p)]] });
        break;
      case 'LineString':
        parts.push({ kind: 'line', rings: [c.map(p2)] });
        break;
      case 'MultiLineString':
        for (const l of c) parts.push({ kind: 'line', rings: [l.map(p2)] });
        break;
      case 'Polygon':
        parts.push({ kind: 'poly', rings: c.map((r: number[][]) => r.map(p2)) });
        break;
      case 'MultiPolygon':
        for (const p of c) parts.push({ kind: 'poly', rings: p.map((r: number[][]) => r.map(p2)) });
        break;
      case 'GeometryCollection':
        for (const x of g.geometries ?? []) add(x);
        break;
      case 'Feature':
        add(g.geometry);
        break;
      case 'FeatureCollection':
        for (const f of g.features ?? []) add(f.geometry);
        break;
      default:
        throw new Error('tipo');
    }
  };
  add(j);
  if (!parts.length && !['GeometryCollection', 'FeatureCollection'].includes(j.type)) return null;
  const crs = j.crs?.properties?.name;
  const m = typeof crs === 'string' ? /(\d+)$/.exec(crs) : null;
  return { type: j.type, srid: m ? Number(m[1]) : 4326, parts };
}

// ------------------------------------------------------------------ tuples

type T = number | T[];

/** `(1,2)`, `[(1,2),(3,4)]`, `[[(…)]]`, `<(1,2),3>`: ClickHouse geo types and PostgreSQL's own. */
function fromTuples(s: string, typeName: string): Geo | null {
  const tn = typeName.toLowerCase().replace(/^nullable\((.*)\)$/, '$1');
  const circle = /^<\s*\(\s*([-\d.e+]+)\s*,\s*([-\d.e+]+)\s*\)\s*,\s*([-\d.e+]+)\s*>$/i.exec(s);
  if (circle) {
    const [cx, cy, rad] = circle.slice(1).map(Number);
    const ring: Pt[] = [];
    for (let k = 0; k <= 64; k++) ring.push([cx + rad * Math.cos((k / 64) * 2 * Math.PI), cy + rad * Math.sin((k / 64) * 2 * Math.PI)]);
    return { type: 'Circle', srid: null, parts: [{ kind: 'poly', rings: [ring] }] };
  }
  let i = 0;
  const value = (): T => {
    while (s[i] === ' ') i++;
    if (s[i] === '(' || s[i] === '[') {
      const close = s[i] === '(' ? ')' : ']';
      i++;
      const items: T[] = [];
      while (s[i] === ' ') i++;
      if (s[i] === close) {
        i++;
        return items;
      }
      for (;;) {
        items.push(value());
        while (s[i] === ' ') i++;
        if (s[i] === ',') {
          i++;
          continue;
        }
        if (s[i] === close) {
          i++;
          return items;
        }
        throw new Error('fechamento');
      }
    }
    const st = i;
    while (i < s.length && /[-\d.eE+]/.test(s[i])) i++;
    const n = Number(s.slice(st, i));
    if (st === i || Number.isNaN(n)) throw new Error(tr('número', 'number'));
    return n;
  };
  const top: T[] = [];
  for (;;) {
    top.push(value());
    while (s[i] === ' ') i++;
    if (s[i] === ',') {
      i++;
      continue;
    }
    break;
  }
  if (i < s.length) return null;
  const root: T = top.length === 1 ? top[0] : top;
  const isPt = (x: T): x is [number, number] => Array.isArray(x) && x.length === 2 && typeof x[0] === 'number' && typeof x[1] === 'number';
  const depth = (x: T): number => (isPt(x) ? 0 : Array.isArray(x) && x.length ? 1 + depth(x[0]) : -1);
  const d = depth(root);
  const pts = (x: T) => (x as T[]).map((p) => p as unknown as Pt);
  if (d === 0) return { type: 'Point', srid: null, parts: [{ kind: 'point', rings: [[root as unknown as Pt]] }] };
  if (d === 1) {
    const line = pts(root);
    if (tn.startsWith('box') && line.length === 2) {
      const [[x1, y1], [x2, y2]] = line;
      return { type: 'Box', srid: null, parts: [{ kind: 'poly', rings: [[[x1, y1], [x2, y1], [x2, y2], [x1, y2], [x1, y1]]] }] };
    }
    // PostgreSQL writes a closed path and a polygon with ( ), an open path with [ ]; ClickHouse's Ring is closed.
    const closed = tn.startsWith('polygon') || tn.startsWith('ring') || (tn.startsWith('path') && s.trim().startsWith('('));
    return { type: closed ? 'Polygon' : 'LineString', srid: null, parts: [{ kind: closed ? 'poly' : 'line', rings: [line] }] };
  }
  if (d === 2) {
    const rings = (root as T[]).map(pts);
    if (tn.startsWith('multilinestring')) return { type: 'MultiLineString', srid: null, parts: rings.map((r) => ({ kind: 'line' as const, rings: [r] })) };
    return { type: 'Polygon', srid: null, parts: [{ kind: 'poly', rings }] };
  }
  if (d === 3) return { type: 'MultiPolygon', srid: null, parts: (root as T[]).map((p) => ({ kind: 'poly' as const, rings: (p as T[]).map(pts) })) };
  return null;
}

// ------------------------------------------------------------------ drawing

export interface Bounds {
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export function boundsOf(geos: Geo[]): Bounds | null {
  let x0 = Infinity,
    y0 = Infinity,
    x1 = -Infinity,
    y1 = -Infinity;
  for (const g of geos)
    for (const p of g.parts)
      for (const r of p.rings)
        for (const [x, y] of r) {
          if (!Number.isFinite(x) || !Number.isFinite(y)) continue;
          if (x < x0) x0 = x;
          if (x > x1) x1 = x;
          if (y < y0) y0 = y;
          if (y > y1) y1 = y;
        }
  return x0 === Infinity ? null : { x0, y0, x1, y1 };
}

/** Longitude and latitude, so the map can use Web Mercator and a background. */
export function looksGeographic(geos: Geo[], b: Bounds | null): boolean {
  if (!b) return false;
  const srids = new Set(geos.map((g) => g.srid).filter((s) => s !== null && s !== 0));
  for (const s of srids) if (s !== 4326 && s !== 4674 && s !== 4269 && s !== 4258) return false;
  return b.x0 >= -180 && b.x1 <= 180 && b.y0 >= -85.06 && b.y1 <= 85.06;
}

/** Web Mercator in the 256-unit world of zoom 0. */
export function mercator([lon, lat]: Pt): Pt {
  const s = Math.sin((Math.max(-85.0511, Math.min(85.0511, lat)) * Math.PI) / 180);
  return [((lon + 180) / 360) * 256, (0.5 - Math.log((1 + s) / (1 - s)) / (4 * Math.PI)) * 256];
}

export function describe(g: Geo): string {
  const pts = g.parts.reduce((n, p) => n + p.rings.reduce((m, r) => m + r.length, 0), 0);
  const kinds = g.parts.length === 1 ? '' : tr(` · ${g.parts.length} partes`, ` · ${g.parts.length} parts`);
  return `${g.type}${kinds} · ${pts.toLocaleString(locale)} ${pts === 1 ? tr('ponto', 'point') : tr('pontos', 'points')}${g.srid ? ` · SRID ${g.srid}` : ''}`;
}
