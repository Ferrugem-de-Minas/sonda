/** Swaps what is personal in the lines Claude sees. */

import { isNothing } from './check';
import { headerAt } from './header';
import { personalAt } from './personal';
import type { Kind } from './source';

/** The same letters and digits always become the same others, so that equal values stay equal. */
function mix(c: string, seed: number): string {
  let h = seed;
  for (const x of c) h = (Math.imul(h, 31) + x.codePointAt(0)!) >>> 0;
  return [...c]
    .map((x) => {
      h = (Math.imul(h ^ (h >>> 15), 0x2c1b3c6d) + 0x297a2d39) >>> 0;
      if (/\d/.test(x)) return x === '0' ? x : String(1 + (h % 9));
      if (/\p{Lu}/u.test(x)) return 'BCDFGLMNPRSTV'[h % 13];
      if (/\p{L}/u.test(x)) return 'abcdefgilmnoprstuv'[h % 18];
      return x;
    })
    .join('');
}

/** Words the program may look for: levels, months and those in a good part of the lines. */
const KEPT = /^(?:trace|debug|info|notice|warn|warning|error|fatal|critical|true|false|null|get|post|put|patch|delete|head|options|http|https|total|subtotal|(?:jan|fev|feb|mar|abr|apr|mai|may|jun|jul|ago|aug|set|sep|out|oct|nov|dez|dec)\p{L}*)$/iu;
function labelsOf(rows: string[][]): Set<string> {
  const some = rows.slice(0, 2000);
  const times = new Map<string, number>();
  for (const [c] of some) for (const w of new Set(c.match(/\p{L}{3,}/gu))) times.set(w, (times.get(w) ?? 0) + 1);
  return new Set([...times].filter(([, n]) => n > 1 && n >= some.length * 0.3).map(([w]) => w));
}
/** Text keeps its labels (`user=`, `Name:`), dates, times and amounts. */
function inText(c: string, words: Set<string>, seed: number): string {
  return c.replace(/(\p{L}{3,})(?=(["']?\s*[:=](?!\/))?)|\d[\d./-]*\d/gu, (x, word?: string, label?: string) => {
    if (word) return label || words.has(word) || KEPT.test(word) ? x : mix(x, seed);
    const plain = x.replace(/\D/g, '').length < 8 || /^\d{4}[-/.]\d\d?[-/.]\d\d?|^\d\d?[/.-]\d\d?[/.-]\d{4}/.test(x) || /^\d{1,3}(?:[.,]\d{3})*[.,]\d\d$/.test(x);
    return plain ? x : mix(x, seed);
  });
}

/**
 * Gives lines whose names, documents and e-mails were swapped for others with the same shape. Titles, dates,
 * numbers and the few words that repeat in a column (a state, a status) stay, because the program depends on them.
 */
export function disguise(rows: string[][], kind: Kind = 'table'): (cells: string[]) => string[] {
  const from = headerAt(rows) + 1;
  const width = rows[0]?.length ?? 0;
  const seed = Math.floor(Math.random() * 2 ** 32);
  const times: Map<string, number>[] = Array.from({ length: width }, () => new Map());
  for (const r of rows.slice(from, from + 5000)) r.forEach((c, i) => c.trim() && times[i].set(c.trim(), (times[i].get(c.trim()) ?? 0) + 1));
  const personal = new Set(personalAt(rows));
  // A person may be in many lines too: only a short list of words is a list of states.
  const known = (i: number, t: string) => !personal.has(i) && (times[i]?.size ?? 0) <= 20 && (times[i]?.get(t) ?? 0) > 2;
  const titles = new Set(rows.slice(0, from).map((r) => r.join('\u0001')));
  // A document may have lost its zeros: in its column, any number is one.
  const isCode = (c: string, i: number) => c.replace(/\D/g, '').length >= (personal.has(i) ? 1 : 8) && !/\d[.,]\d{2}$/.test(c) && !/^\d{4}-\d\d-\d\d|^\d\d?[/.-]\d\d?[/.-]\d{4}/.test(c);
  const words = kind === 'text' ? labelsOf(rows) : new Set<string>();
  return (cells) =>
    titles.has(cells.join('\u0001'))
      ? cells
      : cells.map((c, i) => {
          const t = c.trim();
          if (kind === 'text' || /^[[{]/.test(t)) return inText(c, words, seed);
          if (isNothing(t) || /^(?:sub)?tota(?:l|is)\b/i.test(t) || known(i, t)) return c;
          return isCode(t, i) || (/\p{L}{3,}/u.test(t) && !/\d[/. -]*(?:de )?\p{L}+[/. -]*(?:de )?\d{2,4}/u.test(t)) ? mix(c, seed) : c;
        });
}
