/** Blocks of cells going to and coming from the clipboard. */
import type { Cell, ColumnInfo } from '../../api/types';
import { parseBlock, parseTyped } from '../../lib/format';
import { rawText, type Range } from './cells';

/** The selected cells as other programs read them; with whole rows, the names of the columns go first. */
export function copyText(g: Range, columns: ColumnInfo[], cell: (r: number, c: number) => Cell) {
  if (g.r1 === g.r2 && g.c1 === g.c2) return rawText(cell(g.r1, g.c1));
  const lines: string[] = [];
  if (g.r2 > g.r1 && g.c1 === 0 && g.c2 === columns.length - 1) lines.push(columns.map((c) => c.name).join('\t'));
  for (let r = g.r1; r <= g.r2; r++) {
    const parts: string[] = [];
    for (let c = g.c1; c <= g.c2; c++) parts.push(rawText(cell(r, c)).replace(/\t/g, ' ').replace(/\r?\n/g, ' '));
    lines.push(parts.join('\t'));
  }
  return lines.join('\n');
}

export interface Pasted {
  /** The value for each cell, from the top left of the selection; undefined where the block has none or the column can't take it. */
  values: (Cell | undefined)[][];
  width: number;
  /** For each row, how many values reached a column that can't take them. */
  refused: number[];
}
/** What a pasted text puts in the grid. One value fills the whole selection. */
export function pasted(text: string, g: Range, columns: ColumnInfo[], takes: (c: number) => boolean): Pasted {
  const block = parseBlock(text);
  // A block that starts with the names of the columns was copied with its header.
  if (block.length > 1 && block[0].length === columns.length && block[0].every((t, c) => t === columns[c].name)) block.shift();
  const one = block.length === 1 && block[0].length === 1;
  const height = one ? g.r2 - g.r1 + 1 : block.length;
  const width = one ? g.c2 - g.c1 + 1 : Math.min(block[0].length, columns.length - g.c1);
  const refused = Array.from({ length: height }, () => 0);
  const values = Array.from({ length: height }, (_, r) =>
    Array.from({ length: width }, (_, c) => {
      const t = one ? block[0][0] : block[r][c];
      if (t === undefined) return undefined;
      if (!takes(g.c1 + c)) return void refused[r]++;
      const col = columns[g.c1 + c];
      return t === '' && col.kind !== 'text' ? null : parseTyped(t, col);
    }),
  );
  return { values, width, refused };
}
