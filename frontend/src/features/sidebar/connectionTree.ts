import type { SavedConnection } from '../../api/types';

export type TreeRow = { folder: string; label: string; depth: number; count: number } | { conn: SavedConnection; depth: number };

const parts = (f: string | undefined) => (f ?? '').split('/').map((x) => x.trim()).filter(Boolean);

/** Connections in the order of the list, inside their folders; closed folders hide what they hold. */
export function connectionRows(list: SavedConnection[], closed: (folder: string) => boolean): TreeRow[] {
  const rows: TreeRow[] = [];
  const walk = (at: string[], inside: SavedConnection[]) => {
    const names = [...new Set(inside.map((c) => parts(c.folder)[at.length]).filter(Boolean))].sort((a, b) => a.localeCompare(b));
    for (const name of names) {
      const path = [...at, name];
      const mine = inside.filter((c) => parts(c.folder)[at.length] === name);
      const folder = path.join('/');
      rows.push({ folder, label: name, depth: at.length, count: mine.length });
      if (!closed(folder)) walk(path, mine);
    }
    for (const conn of inside.filter((c) => parts(c.folder).length === at.length)) rows.push({ conn, depth: at.length });
  };
  walk([], list);
  return rows;
}
