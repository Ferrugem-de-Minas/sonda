/** The immutable check: whether a row says what its line says. It reads the cells by itself, without the program. */
import type { DateOrder, Field, NumberStyle, Output, Spec, Value } from './spec';

const plain = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
/** Letters and digits only: spaces, punctuation and accents may change, the content may not. */
const essence = (s: string) => plain(s).replace(/[^\p{L}\p{N}]+/gu, '');
const NOTHING = /^(?:[-–—.?*#]*|n\/?[ad]|\\n|null|nulo|none|nan|vazio|empty|sem (?:informacao|dados?)|nao (?:informado|se aplica|consta)|#(?:n\/[ad]|ref!|div\/0!|valor!|value!|nome\?|name\?))$/;
/** A cell that says there is no value. */
export const isNothing = (cell: string) => NOTHING.test(plain(cell).trim());

/** `-1234.5` from every number written in a cell; digits only, so nothing is lost to a float. */
export function numbersIn(cell: string, style: NumberStyle): string[] {
  const t = cell.replace(/[\u00a0\u202f]/g, ' ').trim();
  // Excel's own numbers arrive with a dot, whatever the file uses: 0.1, 1.5e-7.
  if (/^-?\d+\.\d+e-?\d+$/i.test(t)) return [tidy(inFull(t))];
  const [group, mark] = style === 'comma' ? ['.', ','] : [',', '.'];
  const g = `\\${group}`;
  const out: string[] = [];
  const find = new RegExp(`(?:\\d{1,3}(?:[${g} ']\\d{3})+|\\d+)(?:\\${mark}\\d+)?`, 'g');
  for (const m of t.matchAll(find)) {
    const before = t.slice(0, m.index);
    const after = t.slice(m.index + m[0].length);
    const sign = /[-−–]\s*(?:[A-Z]{0,3}\$|[€£¥])?\s*$/i.test(before) || /\(\s*(?:[A-Z]{0,3}\$|[€£¥])?\s*$/i.test(before) || /^\s*(?:-|D)\s*$/.test(after);
    // In the middle of a text a dash is not always a sign: "NF-123", "200 D".
    const loose = /[\p{L}\d][-–]$/u.test(before) || (!sign && /^\s*D\b/.test(after));
    const minus = sign || loose;
    const n = tidy(m[0].replace(new RegExp(`[${g} ']`, 'g'), '').replace(mark, '.'));
    out.push(minus && n !== '0' ? `-${n}` : n);
    if (loose && n !== '0') out.push(n);
    // The same number as a share: 12% is 0.12 too.
    if (/^\s*%/.test(after)) out.push((minus ? '-' : '') + percent(n));
  }
  // A lone number that only makes sense the other way, as Excel gives it: 1234.5 in a file of commas.
  if (style === 'comma' && /^-?\d+\.\d+$/.test(t) && !/^-?\d{1,3}\.\d{3}$/.test(t)) out.push(tidy(t));
  return out;
}
/** 1.5e-7 written in full. */
function inFull(t: string): string {
  const [m, e] = t.toLowerCase().split('e');
  const minus = m.startsWith('-');
  const [i, f = ''] = m.replace('-', '').split('.');
  const digits = i + f;
  const at = i.length + Number(e);
  const s = at <= 0 ? `0.${'0'.repeat(-at)}${digits}` : at >= digits.length ? digits + '0'.repeat(at - digits.length) : `${digits.slice(0, at)}.${digits.slice(at)}`;
  return (minus ? '-' : '') + s;
}
function percent(n: string): string {
  const [i, f = ''] = n.split('.');
  const digits = i.padStart(3, '0') + f;
  const at = i.padStart(3, '0').length - 2;
  return tidy(`${digits.slice(0, at)}.${digits.slice(at)}`);
}
/** The same number with no zeros to spare. */
export function tidy(n: string): string {
  const minus = n.startsWith('-');
  let s = n.replace(/^[-+]/, '').replace(/^0+(?=\d)/, '');
  if (s.includes('.')) s = s.replace(/0+$/, '').replace(/\.$/, '');
  return minus && s !== '0' ? `-${s}` : s;
}

const MONTHS = ['jan', 'fev|feb', 'mar', 'abr|apr', 'mai|may', 'jun', 'jul', 'ago|aug', 'set|sep', 'out|oct', 'nov', 'dez|dec'];
const two = (n: number) => String(n).padStart(2, '0');
function iso(y: number, m: number, d: number): string | null {
  const year = y < 100 ? y + (y < 70 ? 2000 : 1900) : y;
  const t = new Date(Date.UTC(year, m - 1, d));
  return year >= 1000 && year < 10000 && t.getUTCMonth() === m - 1 && t.getUTCDate() === d ? `${year}-${two(m)}-${two(d)}` : null;
}
/** Every date written in a cell, in the order the file uses. */
export function datesIn(cell: string, order: DateOrder): string[] {
  const out: (string | null)[] = [];
  const t = plain(cell);
  for (const [, y, m, d] of t.matchAll(/(?<!\d)(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})(?!\d)/g)) out.push(iso(+y, +m, +d));
  for (const [, a, b, y] of t.matchAll(/(?<!\d)(\d{1,2})\s*[-/. ]\s*(\d{1,2})\s*[-/. ]\s*(\d{4}|\d{2})(?!\d)/g)) out.push(order === 'mdy' ? iso(+y, +a, +b) : order === 'dmy' ? iso(+y, +b, +a) : null);
  if (order === 'ymd') for (const [, y, m, d] of t.matchAll(/(?<!\d)(\d{2})[-/.](\d{1,2})[-/.](\d{1,2})(?!\d)/g)) out.push(iso(+y, +m, +d));
  for (const [, x] of t.matchAll(/(?<!\d)(\d{8})(?!\d)/g)) out.push(order === 'ymd' ? iso(+x.slice(0, 4), +x.slice(4, 6), +x.slice(6)) : order === 'dmy' ? iso(+x.slice(4), +x.slice(2, 4), +x.slice(0, 2)) : iso(+x.slice(4), +x.slice(0, 2), +x.slice(2, 4)));
  MONTHS.forEach((names, i) => {
    for (const [, d, y] of t.matchAll(new RegExp(`(?<!\\d)(\\d{1,2})(?:o|º|st|nd|rd|th)?[\\s./-]*(?:de\\s+)?(?:${names})[a-z]*[\\s.,/-]*(?:de\\s+)?(\\d{4}|\\d{2})(?!\\d)`, 'g'))) out.push(iso(+y, i + 1, +d));
    for (const [, d, y] of t.matchAll(new RegExp(`(?:${names})[a-z]*[\\s./-]+(\\d{1,2})(?:st|nd|rd|th)?[\\s.,/-]+(\\d{4})(?!\\d)`, 'g'))) out.push(iso(+y, i + 1, +d));
    // Only a month and a year: its first day.
    for (const [, y] of t.matchAll(new RegExp(`(?<![\\da-z][\\s./-]*)(?:${names})[a-z]*[\\s./-]+(?:de\\s+)?(\\d{4}|\\d{2})(?!\\d)`, 'g'))) out.push(iso(+y, i + 1, 1));
  });
  for (const [, m, y] of t.matchAll(/^\s*(\d{1,2})[-/](\d{4})\s*$/g)) out.push(iso(+y, +m, 1));
  // Seconds or thousandths since 1970, as computers write.
  const unix = unixIn(t);
  if (unix) out.push(unix.slice(0, 10));
  // A date that Excel lost and shows as days since 1899-12-30.
  const serial = /^\s*(\d{5})(?:\.\d+)?\s*$/.exec(t);
  if (serial) out.push(new Date(Date.UTC(1899, 11, 30) + Number(serial[1]) * 86_400_000).toISOString().slice(0, 10));
  return out.filter((x) => x !== null);
}
function unixIn(t: string): string | null {
  const [x] = /^\s*(?:\d{10}(?:\.\d+)?|\d{13})\s*$/.exec(t) ?? [];
  return x ? new Date(Math.floor(Number(x) / (x.trim().length === 13 && !x.includes('.') ? 1000 : 1)) * 1000).toISOString() : null;
}
/** Every time written in a cell, as `HH:MM:SS`. */
export function timesIn(cell: string): string[] {
  const out: string[] = [];
  for (const [, h, m, s, half] of plain(cell).matchAll(/(?<!\d)(\d{1,2})[:h](\d{2})(?::(\d{2}))?(?:[.,]\d+)?\s*([ap])?/g)) {
    const hour = half ? (Number(h) % 12) + (half === 'p' ? 12 : 0) : Number(h);
    if (hour < 24 && +m < 60 && +(s ?? 0) < 60) out.push(`${two(hour)}:${m}:${s ?? '00'}`);
  }
  const unix = unixIn(cell);
  if (unix) out.push(unix.slice(11, 19));
  return out;
}

const YES = /^(?:s|sim|y|yes|true|t|verdadeiro|v|1|x|✓|✔|ok|ativo|active|on)$/;
const NO = /^(?:n|nao|no|false|f|falso|0|inativo|inactive|off)$/;

/** What is wrong with a value, in words for Claude; null when the cells say the same. */
function wrong(f: Field, raw: unknown, cells: string[], s: Spec, shared: Set<number>): string | null {
  const said = f.from.map((i) => cells[i] ?? '');
  const seen = said.map((c) => JSON.stringify(c.slice(0, 80))).join(', ');
  if (raw === null || raw === undefined || raw === '') return f.from.every((i) => shared.has(i) || isNothing(cells[i] ?? '')) ? null : `is null, but the file has ${seen}`;
  if (f.type === 'boolean') {
    if (typeof raw !== 'boolean') return `must be true, false or null, not ${JSON.stringify(raw)}`;
    const known = said.map((c) => plain(c).trim()).filter(Boolean);
    if (!known.length) return 'has a value, but the file has none';
    if (known.some((c) => (raw ? NO : YES).test(c)) && !known.some((c) => (raw ? YES : NO).test(c))) return `is ${raw}, but the file has ${seen}`;
    return null;
  }
  if (typeof raw !== 'string') return `must be a string, not ${typeof raw}`;
  if (f.type === 'text') {
    // Joined cells, a piece of one, or a code whose zeros at the left Excel took.
    const e = essence(raw);
    const all = said.map(essence);
    const inside = (x: string) => all.some((c) => c.includes(x)) || all.join('').includes(x) || [...all].reverse().join('').includes(x);
    if (e ? inside(e) || (/^0+\d+$/.test(e) && all.includes(e.replace(/^0+/, '')) ) : said.some((c) => c.includes(raw.trim()))) return null;
    return `is ${JSON.stringify(raw.slice(0, 80))}, which is not in the file: ${seen}`;
  }
  if (f.type === 'integer' || f.type === 'decimal') {
    if (!/^-?\d+(?:\.\d+)?$/.test(raw) || (f.type === 'integer' && raw.includes('.'))) return `must be a plain ${f.type} such as "${f.type === 'integer' ? '-1234' : '-1234.56'}", not ${JSON.stringify(raw)}`;
    if (raw.replace(/\D/g, '').replace(/^0+/, '').length > (f.type === 'integer' ? 18 : 15)) return `is too long for a number without losing digits: the field should be text`;
    return said.some((c) => numbersIn(c, s.numbers).includes(tidy(raw))) ? null : `is ${raw}, but the file has ${seen}`;
  }
  const shape = f.type === 'date' ? /^\d{4}-\d{2}-\d{2}$/ : /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/;
  if (!shape.test(raw)) return `must be like "${f.type === 'date' ? '2026-01-31' : '2026-01-31 14:05:00'}", not ${JSON.stringify(raw)}`;
  if (!said.some((c) => datesIn(c, s.dates).includes(raw.slice(0, 10)))) return `is ${raw}, but the file has ${seen}`;
  if (f.type === 'datetime') {
    const times = said.flatMap(timesIn);
    if (times.length ? !times.includes(raw.slice(11)) : raw.slice(11) !== '00:00:00') return `is ${raw}, but the file has ${seen}`;
  }
  return null;
}

/** The columns that more than one field comes from. */
const sharedIn = new WeakMap<Spec, Set<number>>();
function sharedOf(s: Spec): Set<number> {
  let x = sharedIn.get(s);
  if (!x) sharedIn.set(s, (x = new Set(s.fields.flatMap((f, i) => f.from.filter((c) => s.fields.some((g, k) => k !== i && g.from.includes(c)))))));
  return x;
}

/** `blank`: fields left empty in a cell that holds others too, so that nobody can say if something was lost. */
export type Verdict = { row: Value[]; blank?: string[] } | { skip: string } | { problem: string };

/** Judges what the program answered for a line. */
export function judge(s: Spec, out: Output | null | undefined, cells: string[]): Verdict {
  if (!out || typeof out !== 'object' || Array.isArray(out)) return { problem: 'the program gave no object for the line' };
  if ('skip' in out && !s.fields.some((f) => f.key === 'skip')) return { skip: String(out.skip || '?').slice(0, 120) };
  const values = out as Record<string, unknown>;
  const row: Value[] = [];
  const shared = sharedOf(s);
  const blank: string[] = [];
  for (const f of s.fields) {
    let raw = values[f.key];
    // How MySQL writes that there is nothing.
    if (raw === '\\N') raw = null;
    const bad = wrong(f, raw, cells, s, shared);
    if (bad) return { problem: `${f.key} ${bad}` };
    if ((raw === null || raw === undefined || raw === '') && !f.from.every((i) => isNothing(cells[i] ?? ''))) blank.push(f.key);
    row.push(raw === null || raw === undefined || raw === '' ? null : typeof raw === 'boolean' ? (raw ? '1' : '0') : f.type === 'integer' || f.type === 'decimal' ? tidy(raw as string) : (raw as string));
  }
  return row.every((v) => v === null) ? { problem: 'every field is null; an empty line should be skipped' } : blank.length ? { row, blank } : { row };
}
