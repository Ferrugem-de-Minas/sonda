import type { Cell, ColumnInfo } from '../../api/types';

export type ChartKind = 'column' | 'bar' | 'line' | 'area' | 'scatter';
export type Summary = 'none' | 'sum' | 'avg' | 'count' | 'min' | 'max';
export interface ChartSpec {
  kind: ChartKind;
  x: number;
  ys: number[];
  summary: Summary;
}
export interface Series {
  name: string;
  /** Place of the column in the result, so its colour doesn't change when others leave. */
  slot: number;
  values: (number | null)[];
}
export interface ChartData {
  labels: string[];
  xs: number[] | null;
  series: Series[];
  /** Points left out because there were too many. */
  dropped: number;
}

export const MAX_SERIES = 8;
export const isTime = (c: ColumnInfo | undefined) => !!c && /date|time/i.test(c.typeName) && !/^time(\b|$)/i.test(c.typeName);
const number = (v: Cell): number | null => {
  if (v === null || v === '' || typeof v === 'boolean') return null;
  const n = Number(v);
  return Number.isFinite(n) ? n : null;
};

/** The chart a result most likely asks for; null when it has no number to draw. */
export function guess(columns: ColumnInfo[], rows: Cell[][]): ChartSpec | null {
  const nums = columns.map((_, i) => i).filter((i) => columns[i].kind === 'number' && rows.some((r) => number(r[i]) !== null));
  if (!nums.length) return null;
  const time = columns.findIndex(isTime);
  const text = columns.findIndex((c, i) => !nums.includes(i) && c.kind !== 'binary' && c.kind !== 'json');
  const x = time >= 0 ? time : text >= 0 ? text : nums[0];
  // An id is a number but says nothing on a chart.
  const useful = nums.filter((i) => i !== x && !/(^|_)id$/i.test(columns[i].name));
  // On one axis, a column hundreds of times bigger would flatten the others.
  const size = (i: number) => rows.reduce((m, r) => Math.max(m, Math.abs(number(r[i]) ?? 0)), 0);
  const all = useful.length ? useful : nums.filter((i) => i !== x);
  const first = all.length ? size(all[0]) : 0;
  const ys = all.filter((i) => size(i) <= first * 20 && size(i) >= first / 20).slice(0, 3);
  if (!ys.length) return { kind: 'column', x: nums[0], ys: [nums[0]], summary: 'count' };
  const repeats = new Set(rows.map((r) => String(r[x]))).size < rows.length;
  return { kind: time >= 0 ? 'line' : text >= 0 ? (rows.length > 14 ? 'bar' : 'column') : 'scatter', x, ys, summary: repeats && !(time < 0 && text < 0) ? 'sum' : 'none' };
}

/** What someone asked of a chart, by the names of the columns; what is missing is guessed. */
export interface ChartWish {
  kind?: ChartKind;
  x?: string;
  y?: string[];
  summary?: Summary;
}
export function wished(columns: ColumnInfo[], rows: Cell[][], wish: ChartWish, old: ChartSpec | null = null): ChartSpec {
  const place = (name: string) => {
    const exact = columns.findIndex((c) => c.name === name);
    const i = exact >= 0 ? exact : columns.findIndex((c) => c.name.toLowerCase() === name.toLowerCase());
    if (i < 0) throw new Error(`there is no column "${name}" in the result; there are: ${columns.map((c) => c.name).join(', ')}`);
    return i;
  };
  // Without rows yet, the types of the columns say enough.
  const numbers = columns.map((_, i) => i).filter((i) => columns[i].kind === 'number');
  const first = Math.max(0, columns.findIndex((c) => c.kind !== 'number'));
  const base = old ?? guess(columns, rows) ?? { kind: isTime(columns[first]) ? 'line' : 'column', x: first, ys: numbers.filter((i) => i !== first).slice(0, 3), summary: 'none' };
  const x = wish.x === undefined ? base.x : place(wish.x);
  const ys = wish.y?.length ? wish.y.map(place) : base.ys.filter((i) => i !== x || base.x === x);
  const wrong = ys.find((i) => columns[i]?.kind !== 'number');
  if (wrong !== undefined) throw new Error(`the column "${columns[wrong]?.name}" is not a number, so it can't be drawn`);
  if (!ys.length) throw new Error('the result has no column of numbers to draw; use the view "table"');
  if (ys.length > MAX_SERIES) throw new Error(`a chart draws up to ${MAX_SERIES} columns`);
  return { kind: wish.kind ?? base.kind, x, ys, summary: wish.summary ?? base.summary };
}

export function build(columns: ColumnInfo[], rows: Cell[][], spec: ChartSpec): ChartData {
  const most = spec.kind === 'scatter' ? 5000 : spec.kind === 'line' || spec.kind === 'area' ? 2000 : 60;
  const ys = spec.ys.slice(0, MAX_SERIES);
  const nums = columns.map((_, i) => i).filter((i) => columns[i].kind === 'number');
  const series = (values: (number | null)[][]): Series[] => ys.map((y, k) => ({ name: spec.summary === 'count' ? 'count' : columns[y]?.name ?? '', slot: Math.max(0, nums.indexOf(y)) % MAX_SERIES, values: values[k] }));

  if (spec.kind === 'scatter') {
    const ok = rows.filter((r) => number(r[spec.x]) !== null);
    const used = ok.slice(0, most);
    return { labels: used.map((r) => String(r[spec.x])), xs: used.map((r) => number(r[spec.x])!), series: series(ys.map((y) => used.map((r) => number(r[y])))), dropped: ok.length - used.length };
  }
  let labels: string[];
  let values: (number | null)[][];
  if (spec.summary === 'none') {
    labels = rows.map((r) => (r[spec.x] === null ? 'NULL' : String(r[spec.x])));
    values = ys.map((y) => rows.map((r) => number(r[y])));
  } else {
    const at = new Map<string, number>();
    const groups: { n: number; sum: number; min: number; max: number }[][] = [];
    const sizes: number[] = [];
    for (const r of rows) {
      const k = r[spec.x] === null ? 'NULL' : String(r[spec.x]);
      let g = at.get(k);
      if (g === undefined) {
        at.set(k, (g = groups.length));
        groups.push(ys.map(() => ({ n: 0, sum: 0, min: Infinity, max: -Infinity })));
        sizes.push(0);
      }
      sizes[g]++;
      ys.forEach((y, i) => {
        const v = number(r[y]);
        if (v === null) return;
        const a = groups[g!][i];
        a.n++;
        a.sum += v;
        a.min = Math.min(a.min, v);
        a.max = Math.max(a.max, v);
      });
    }
    labels = [...at.keys()];
    values = ys.map((_, i) =>
      groups.map((g, j) => {
        if (spec.summary === 'count') return sizes[j];
        if (!g[i].n) return null;
        return spec.summary === 'sum' ? g[i].sum : spec.summary === 'avg' ? g[i].sum / g[i].n : g[i][spec.summary as 'min' | 'max'];
      }),
    );
  }
  let order = labels.map((_, i) => i);
  if ((spec.kind === 'line' || spec.kind === 'area') && (isTime(columns[spec.x]) || columns[spec.x]?.kind === 'number')) {
    const num = columns[spec.x].kind === 'number';
    order.sort((a, b) => (num ? Number(labels[a]) - Number(labels[b]) : labels[a] < labels[b] ? -1 : labels[a] > labels[b] ? 1 : 0));
  }
  const dropped = Math.max(0, order.length - most);
  order = order.slice(0, most);
  const all = series(values.map((v) => order.map((i) => v[i])));
  return { labels: order.map((i) => labels[i]), xs: null, series: spec.summary === 'count' ? all.slice(0, 1) : all, dropped };
}

/** Clean steps that cover the values: 0, 20, 40… */
export function ticks(min: number, max: number, want = 5): number[] {
  if (min === max) {
    const pad = Math.abs(min) || 1;
    if (min > 0) min = 0;
    else if (max < 0) max = 0;
    else max = pad;
  }
  const raw = (max - min) / want;
  const mag = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * mag).find((s) => s >= raw * 0.999) ?? raw;
  const from = Math.floor(min / step);
  const to = Math.ceil(max / step);
  return Array.from({ length: to - from + 1 }, (_, i) => Number(((from + i) * step).toPrecision(12)));
}
