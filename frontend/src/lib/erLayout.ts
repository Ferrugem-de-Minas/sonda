// Places the boxes of a table diagram: tables that others point to on the
// left, the tables that point to them on the right, linked groups packed
// together and tables with no keys in a grid at the end.

export interface Box {
  id: string;
  w: number;
  h: number;
}
export interface Edge {
  from: string;
  to: string;
}
export type Positions = Record<string, { x: number; y: number }>;

const GAP_X = 96;
const GAP_Y = 30;
const GROUP_GAP = 120;

export function layout(boxes: Box[], edges: Edge[]): Positions {
  const byId = new Map(boxes.map((b) => [b.id, b]));
  const links = edges.filter((e) => e.from !== e.to && byId.has(e.from) && byId.has(e.to));

  // Linked groups.
  const parent = new Map(boxes.map((b) => [b.id, b.id]));
  const find = (x: string): string => {
    let p = parent.get(x)!;
    while (p !== parent.get(p)) p = parent.get(p)!;
    parent.set(x, p);
    return p;
  };
  for (const e of links) parent.set(find(e.from), find(e.to));
  const groups = new Map<string, Box[]>();
  for (const b of boxes) {
    const r = find(b.id);
    if (!groups.has(r)) groups.set(r, []);
    groups.get(r)!.push(b);
  }
  const linked = [...groups.values()].filter((g) => g.length > 1).sort((a, b) => b.length - a.length);
  const alone = [...groups.values()].filter((g) => g.length === 1).map((g) => g[0]);

  const placed: { pos: Positions; w: number; h: number }[] = linked.map((g) => placeGroup(g, links));
  if (alone.length) placed.push(grid(alone.sort((a, b) => a.id.localeCompare(b.id))));

  // Pack the groups in rows about as wide as the whole is tall.
  const area = placed.reduce((s, p) => s + (p.w + GROUP_GAP) * (p.h + GROUP_GAP), 0);
  const rowWidth = Math.max(Math.sqrt(area) * 1.5, ...placed.map((p) => p.w));
  const out: Positions = {};
  let x = 0;
  let y = 0;
  let rowH = 0;
  for (const p of placed) {
    if (x > 0 && x + p.w > rowWidth) {
      x = 0;
      y += rowH + GROUP_GAP;
      rowH = 0;
    }
    for (const [id, q] of Object.entries(p.pos)) out[id] = { x: q.x + x, y: q.y + y };
    x += p.w + GROUP_GAP;
    rowH = Math.max(rowH, p.h);
  }
  return out;
}

function placeGroup(group: Box[], all: Edge[]) {
  const ids = new Set(group.map((b) => b.id));
  const edges = all.filter((e) => ids.has(e.from) && ids.has(e.to));
  const out = new Map<string, string[]>();
  const into = new Map<string, string[]>();
  for (const b of group) {
    out.set(b.id, []);
    into.set(b.id, []);
  }
  for (const e of edges) {
    out.get(e.from)!.push(e.to);
    into.get(e.to)!.push(e.from);
  }
  // Column: one past the deepest table this one points to (cycles cut).
  const col = new Map<string, number>();
  const visiting = new Set<string>();
  const depth = (id: string): number => {
    if (col.has(id)) return col.get(id)!;
    if (visiting.has(id)) return 0;
    visiting.add(id);
    let d = 0;
    for (const t of out.get(id)!) d = Math.max(d, depth(t) + 1);
    visiting.delete(id);
    col.set(id, d);
    return d;
  };
  for (const b of group) depth(b.id);
  // A table pointed to only from far columns sits next to them.
  for (const b of group) {
    const users = into.get(b.id)!;
    if (users.length && !out.get(b.id)!.length) {
      const nearest = Math.min(...users.map((u) => col.get(u)!)) - 1;
      col.set(b.id, Math.max(col.get(b.id)!, nearest));
    }
  }
  const nCols = Math.max(...col.values()) + 1;
  const columns: string[][] = Array.from({ length: nCols }, () => []);
  for (const b of [...group].sort((a, b) => a.id.localeCompare(b.id))) columns[col.get(b.id)!].push(b.id);
  for (let i = columns.length - 1; i >= 0; i--) if (!columns[i].length) columns.splice(i, 1);

  // Order inside each column by where the neighbours sit (a few sweeps).
  const index = new Map<string, number>();
  const reindex = () => columns.forEach((c) => c.forEach((id, i) => index.set(id, i)));
  reindex();
  const neighbours = (id: string) => [...out.get(id)!, ...into.get(id)!];
  for (let sweep = 0; sweep < 6; sweep++) {
    const order = sweep % 2 ? [...columns].reverse() : columns;
    for (const c of order) {
      const score = new Map(
        c.map((id) => {
          const n = neighbours(id);
          return [id, n.length ? n.reduce((s, x) => s + index.get(x)!, 0) / n.length : index.get(id)!];
        }),
      );
      c.sort((a, b) => score.get(a)! - score.get(b)!);
    }
    reindex();
  }

  // Coordinates: columns left to right, each box near the middle of its neighbours.
  const byId = new Map(group.map((b) => [b.id, b]));
  const pos: Positions = {};
  let x = 0;
  for (const c of columns) {
    const width = Math.max(...c.map((id) => byId.get(id)!.w));
    let bottom = -Infinity;
    for (const id of c) {
      const b = byId.get(id)!;
      const placedNeighbours = neighbours(id).filter((n) => pos[n]);
      let want = placedNeighbours.length
        ? placedNeighbours.reduce((s, n) => s + pos[n].y + byId.get(n)!.h / 2, 0) / placedNeighbours.length - b.h / 2
        : 0;
      if (bottom > -Infinity) want = Math.max(want, bottom + GAP_Y);
      pos[id] = { x, y: want };
      bottom = want + b.h;
    }
    x += width + GAP_X;
  }
  const minY = Math.min(...Object.values(pos).map((p) => p.y));
  let h = 0;
  for (const id of Object.keys(pos)) {
    pos[id].y -= minY;
    h = Math.max(h, pos[id].y + byId.get(id)!.h);
  }
  return { pos, w: x - GAP_X, h };
}

function grid(boxes: Box[]) {
  const cols = Math.min(boxes.length, Math.max(1, Math.round(Math.sqrt(boxes.length * 1.4))));
  const colW: number[] = [];
  boxes.forEach((b, i) => (colW[i % cols] = Math.max(colW[i % cols] ?? 0, b.w)));
  const pos: Positions = {};
  const colY: number[] = Array(cols).fill(0);
  const colX: number[] = colW.map((_, i) => colW.slice(0, i).reduce((s, w) => s + w + GAP_X / 2, 0));
  boxes.forEach((b, i) => {
    const c = i % cols;
    pos[b.id] = { x: colX[c], y: colY[c] };
    colY[c] += b.h + GAP_Y;
  });
  return { pos, w: colX[cols - 1] + colW[cols - 1], h: Math.max(...colY) - GAP_Y };
}
