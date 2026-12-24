/** A file with data, read in blocks: it may be far larger than the memory. */
import { headerAt } from './header';
import { fold } from './spec';

/** With columns, with objects, or only lines of text. */
export type Kind = 'table' | 'json' | 'text';
export interface Block {
  rows: string[][];
  /** The number of each line in the file. */
  lines: number[];
}
export interface Source {
  kind: Kind;
  width: number;
  total: number;
  /** From the start, every time it is called. */
  blocks(): AsyncIterable<Block>;
}

export const inMemory = (rows: string[][], kind: Kind = 'table', size = 5000): Source => ({
  kind,
  width: rows[0]?.length ?? 0,
  total: rows.length,
  async *blocks() {
    for (let i = 0; i < rows.length; i += size) yield { rows: rows.slice(i, i + size), lines: rows.slice(i, i + size).map((_, k) => i + k + 1) };
  },
});

/**
 * Two files with the same signature are read by the same program: the line with the names of the columns, or
 * the labels in the text. Without either there is none, and each file is a new one.
 */
export function signature(kind: Kind, rows: string[][]): string | null {
  if (kind === 'text') {
    const labels = new Set(rows.slice(0, 200).flatMap((r) => [...r[0].matchAll(/([\p{L}_][\p{L}\d_.-]*)["']?\s*[:=](?!\/)/gu)].map((m) => fold(m[1]))));
    return labels.size > 1 && labels.size <= 200 ? `text:${[...labels].sort().join('|')}` : null;
  }
  const at = headerAt(rows);
  return at < 0 ? null : `${rows[at].length}:${rows[at].map(fold).join('|')}`;
}

/** The few lines that Claude sees: the first, the last and one of each shape in between. */
export class Sampler {
  private first: { at: number; cells: string[] }[] = [];
  private fresh: { at: number; cells: string[] }[] = [];
  private last: { at: number; cells: string[] }[] = [];
  private seen = new Set<string>();
  private at = 0;

  add(rows: string[][]) {
    rows.forEach((cells, i) => {
      const at = this.at + i;
      if (at >= 14 && this.fresh.length >= 16) return;
      const shapes = cells.map((c, k) => `${k}:${shape(c)}`).filter((x) => !this.seen.has(x));
      shapes.forEach((x) => this.seen.add(x));
      if (at < 14) this.first.push({ at, cells });
      else if (shapes.length) this.fresh.push({ at, cells });
    });
    this.at += rows.length;
    this.last = [...this.last, ...rows.slice(-4).map((cells, i, x) => ({ at: this.at - x.length + i, cells }))].slice(-4);
  }
  get lines() {
    const all = new Map([...this.first, ...this.fresh, ...this.last].map((l) => [l.at, l.cells]));
    return [...all].sort((a, b) => a[0] - b[0]).map(([at, cells]) => ({ at, cells }));
  }
}
const shape = (c: string) => c.slice(0, 200).trim().replace(/\p{L}+/gu, 'a').replace(/\d+/g, (d) => (d.length > 4 ? '9+' : '9')).slice(0, 40);

/** What Claude is shown of a file, found out in one reading of it. */
export async function sampleOf(source: Source, stopped: () => boolean = () => false) {
  const s = new Sampler();
  let first: string[][] | null = null;
  for await (const b of source.blocks()) {
    if (stopped()) break;
    first ??= b.rows;
    s.add(b.rows);
  }
  return { first: first ?? [], sample: s.lines };
}
