/**
 * Files turned into tables by a program that Claude writes and that is thrown away when the format changes.
 * It follows IDAE (Intent-Driven Adaptive Extraction, doi.org/10.5281/zenodo.23050791): what lasts is the
 * specification of the table, checked by the app on every line. The checks are ours and never rewritten by
 * Claude, and a line that should not become a row is refused with a reason instead of counting as a failure.
 */

export type FieldType = 'text' | 'integer' | 'decimal' | 'date' | 'datetime' | 'boolean';
export const FIELD_TYPES: FieldType[] = ['text', 'integer', 'decimal', 'date', 'datetime', 'boolean'];

/** How the file writes numbers and dates. */
export type NumberStyle = 'comma' | 'dot';
export type DateOrder = 'dmy' | 'mdy' | 'ymd';

export interface Field {
  /** The column of the table. */
  name: string;
  /** What the program calls it: stays when the person renames the column. */
  key: string;
  type: FieldType;
  /** The columns of the file it comes from, from 0. The check looks only at these. */
  from: number[];
  /** Written once and left blank below, as in merged cells: the app repeats it. */
  fillDown?: boolean;
}

export interface Spec {
  table: string;
  /** The first line with data, as a position in the lines read. */
  start: number;
  fields: Field[];
  numbers: NumberStyle;
  dates: DateOrder;
}

/** What the program answers for a line: a value for each field, or why it isn't a row. */
export type Output = Record<string, unknown> | { skip: string };
export type Value = string | null;

export const cleanName = (n: string) =>
  n
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9_]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .replace(/^(\d)/, 'c_$1')
    .slice(0, 60);

/** What has to be true of a specification that comes from outside. Gives the reason when it isn't. */
export function checkSpec(s: Spec, width: number, lines: number): string | null {
  if (!Array.isArray(s?.fields) || !s.fields.length) return 'the specification has no fields';
  if (!Number.isInteger(s.start) || s.start < 0 || s.start >= lines) return `"start" must be a line from 0 to ${lines - 1}`;
  if (s.numbers !== 'comma' && s.numbers !== 'dot') return '"numbers" must be "comma" or "dot"';
  if (!['dmy', 'mdy', 'ymd'].includes(s.dates)) return '"dates" must be "dmy", "mdy" or "ymd"';
  const seen = new Set<string>();
  for (const f of s.fields) {
    if (typeof f?.name !== 'string' || !f.name || cleanName(f.name) !== f.name) return `the field name ${JSON.stringify(f?.name)} must be in snake_case, without accents`;
    if (seen.has(f.name)) return `the field ${f.name} appears twice`;
    seen.add(f.name);
    if (!FIELD_TYPES.includes(f.type)) return `the field ${f.name} has an unknown type`;
    if (!Array.isArray(f.from) || !f.from.length || f.from.some((i) => !Number.isInteger(i) || i < 0 || i >= width)) return `"from" of ${f.name} must have columns of the file, from 0 to ${width - 1}`;
  }
  return null;
}

/** Repeats the merged cells. `last` goes from one block of lines to the next. */
export function filled(rows: string[][], s: Spec, last: Record<number, string>): string[][] {
  const down = [...new Set(s.fields.filter((f) => f.fillDown).flatMap((f) => f.from))];
  if (!down.length) return rows;
  return rows.map((r) => {
    const out = [...r];
    for (const i of down) {
      if (out[i].trim()) last[i] = out[i];
      else out[i] = last[i] ?? '';
    }
    return out;
  });
}

export const fold = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]+/g, '');
