/** What changed between two texts, line by line. */
export interface DiffLine {
  kind: 'same' | 'add' | 'del' | 'gap';
  text: string;
  /** Line number on each side; 0 where it doesn't exist. */
  a: number;
  b: number;
}

/** Above this, comparing every pair of lines would freeze the screen: the middle becomes one block. */
const LIMIT = 4_000_000;

export function lineDiff(before: string, after: string): DiffLine[] {
  const split = (t: string) => (t ? t.replace(/\r\n/g, '\n').replace(/\n$/, '').split('\n') : []);
  const x = split(before);
  const y = split(after);
  let top = 0;
  while (top < x.length && top < y.length && x[top] === y[top]) top++;
  let end = 0;
  while (end < x.length - top && end < y.length - top && x[x.length - 1 - end] === y[y.length - 1 - end]) end++;
  const n = x.length - top - end;
  const m = y.length - top - end;
  const out: DiffLine[] = [];
  const same = (a: number, b: number) => out.push({ kind: 'same', text: x[a], a: a + 1, b: b + 1 });
  const del = (a: number) => out.push({ kind: 'del', text: x[a], a: a + 1, b: 0 });
  const add = (b: number) => out.push({ kind: 'add', text: y[b], a: 0, b: b + 1 });
  for (let i = 0; i < top; i++) same(i, i);
  if (n * m > LIMIT) {
    for (let i = 0; i < n; i++) del(top + i);
    for (let j = 0; j < m; j++) add(top + j);
  } else {
    // Longest common lines, from the end to the start.
    const w = m + 1;
    const best = new Uint32Array((n + 1) * w);
    for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) best[i * w + j] = x[top + i] === y[top + j] ? best[(i + 1) * w + j + 1] + 1 : Math.max(best[(i + 1) * w + j], best[i * w + j + 1]);
    let i = 0;
    let j = 0;
    while (i < n || j < m) {
      if (i < n && j < m && x[top + i] === y[top + j]) same(top + i++, top + j++);
      else if (i < n && (j >= m || best[(i + 1) * w + j] >= best[i * w + j + 1])) del(top + i++);
      else add(top + j++);
    }
  }
  for (let k = end; k > 0; k--) same(x.length - k, y.length - k);
  return out;
}

/** Only the changes and the lines around them. */
export function around(lines: DiffLine[], context = 3): DiffLine[] {
  const keep = new Uint8Array(lines.length);
  lines.forEach((l, i) => l.kind !== 'same' && keep.fill(1, Math.max(0, i - context), i + context + 1));
  const out: DiffLine[] = [];
  let hidden = 0;
  const gap = () => {
    if (hidden) out.push({ kind: 'gap', text: String(hidden), a: 0, b: 0 });
    hidden = 0;
  };
  lines.forEach((l, i) => {
    if (keep[i]) gap(), out.push(l);
    else hidden++;
  });
  gap();
  return out;
}
