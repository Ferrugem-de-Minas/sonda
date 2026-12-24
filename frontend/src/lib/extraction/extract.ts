/** The cycle of IDAE: ask for a program, run it on every line, judge each result, and ask again with what failed. */
import { judge } from './check';
import { checkSpec, filled, type Field, type Spec, type Value } from './spec';
import { promptFor, readAnswer, runProgram, type Ask, type Ran, type Trouble } from './program';
import { disguise } from './sample';
import { sampleOf, type Source } from './source';

export interface Line {
  /** Its position among the lines read. */
  at: number;
  /** Its number in the file. */
  line: number;
  cells: string[];
}
/** What came out of a file. The rows go to the sink; here stay the counts and what the person looks at. */
export interface Extracted {
  spec: Spec;
  code: string;
  count: number;
  /** Some rows beside their lines: those that changed the most. */
  shown: (Line & { row: Value[] })[];
  /** Lines that are not data, by reason. */
  skipped: { count: number; reasons: { reason: string; count: number; examples: Line[] }[] };
  /** Skipped lines with as much in them as the rows, which the person should look at. */
  odd: { count: number; list: (Line & { reason: string })[] };
  problems: { count: number; list: (Line & { problem: string })[] };
  /** Columns of the file with data that no field uses. */
  unused: number[];
  /** By field, the lines where it is empty and the cell, which holds other fields, isn't. */
  blanks: Record<string, number>;
  sink: Sink;
}
/** Where the rows go, a block at a time. */
export interface Sink {
  write(rows: Value[][]): Promise<void>;
  drop(): Promise<void>;
}
type Run = (code: string, lines: string[][]) => Promise<Ran[]>;
export interface Tools {
  /** One answer of Claude. */
  ask: (prompt: string) => Promise<string>;
  /** A new place for the rows of this specification. */
  sink: (spec: Spec) => Sink;
  run?: Run;
  /** `done`: from 0 to 1, how much of the file was checked. */
  onStep?: (step: 'reading' | 'asking' | 'checking', attempt: number, done: number) => void;
  stopped?: () => boolean;
}
/** Programs asked for before giving up. */
export const ATTEMPTS = 3;
const SHOWN = 10;
/** Kept of each kind of line. The rest is only counted. */
const KEPT = 200;
/** Problems that are enough to ask for another program, without reading the rest. */
const HOPELESS = 300;
class Stopped extends Error {}

const brief = (cells: string[]) => cells.map((c) => (c.length > 2000 ? `${c.slice(0, 2000)}…` : c));
const many = (cells: string[]) => cells.reduce((n, c) => n + (c.trim() ? 1 : 0), 0);
export const cellsOf = (f: Field, cells: string[]) => f.from.map((i) => cells[i] ?? '').join(' · ').trim();

/** Runs a program over the whole file, a block at a time, and judges each line. Null when it gave up. */
export async function apply(source: Source, spec: Spec, code: string, t: Omit<Tools, 'ask'>, attempt = 1, giveUp = false): Promise<{ result: Extracted; whole: boolean }> {
  const run = t.run ?? runProgram;
  const sink = t.sink(spec);
  const e: Extracted = { spec, code, count: 0, shown: [], skipped: { count: 0, reasons: [] }, odd: { count: 0, list: [] }, problems: { count: 0, list: [] }, unused: [], blanks: {}, sink };
  const last: Record<number, string> = {};
  const titles = new Set<string>();
  const used = new Set(spec.fields.flatMap((f) => f.from));
  const unused = new Set<number>();
  /** How many rows have each number of cells with something. */
  const sizes: number[] = [];
  const typical = () => {
    let left = e.count / 2;
    return Math.max(0, sizes.findIndex((n) => (left -= n ?? 0) <= 0));
  };
  let offset = 0;
  try {
    for await (const b of source.blocks()) {
      if (t.stopped?.()) throw new Stopped();
      const from = Math.max(0, spec.start - offset);
      b.rows.slice(0, from).forEach((r) => titles.add(r.join('\u0001')));
      const raw = b.rows.slice(from);
      const lines = filled(raw, spec, last);
      const ran = await run(code, lines);
      const rows: Value[][] = [];
      const skipped: (Line & { reason: string })[] = [];
      ran.forEach((r, i) => {
        const line = () => ({ at: offset + from + i, line: b.lines[from + i], cells: brief(lines[i]) });
        raw[i].forEach((c, k) => !used.has(k) && c.trim() && unused.add(k));
        const v = 'error' in r ? { problem: `the program failed: ${r.error}` } : judge(spec, r.out, lines[i]);
        if ('row' in v) {
          rows.push(v.row);
          e.count++;
          const n = many(raw[i]);
          sizes[n] = (sizes[n] ?? 0) + 1;
          for (const k of v.blank ?? []) e.blanks[k] = (e.blanks[k] ?? 0) + 1;
          if (e.shown.length < 400) e.shown.push({ ...line(), row: v.row });
        } else if ('skip' in v) skipped.push({ ...line(), reason: v.skip });
        else {
          e.problems.count++;
          if (e.problems.list.length < KEPT) e.problems.list.push({ ...line(), problem: v.problem });
        }
      });
      for (const s of skipped) {
        const cells = b.rows[s.at - offset];
        if (many(cells) >= Math.max(1, typical() * 0.75) && source.kind !== 'text' && !titles.has(cells.join('\u0001')) && many(cells) > 1) {
          e.odd.count++;
          if (e.odd.list.length < KEPT) e.odd.list.push(s);
          continue;
        }
        const { reason, ...line } = s;
        e.skipped.count++;
        let same = e.skipped.reasons.find((x) => x.reason === reason);
        if (!same) {
          if (e.skipped.reasons.length < KEPT) e.skipped.reasons.push((same = { reason, count: 0, examples: [] }));
          else same = e.skipped.reasons[KEPT - 1];
        }
        same.count++;
        if (same.examples.length < 5) same.examples.push(line);
      }
      offset += b.rows.length;
      if (giveUp && e.problems.count >= HOPELESS) {
        await sink.drop();
        return { result: e, whole: false };
      }
      if (rows.length) await sink.write(rows);
      t.onStep?.('checking', attempt, offset / Math.max(1, source.total));
    }
  } catch (x) {
    await sink.drop().catch(() => {});
    throw x;
  }
  e.unused = [...unused].sort((a, b) => a - b);
  const changed = (x: (typeof e.shown)[number]) => x.row.filter((v, k) => (v ?? '') !== cellsOf(spec.fields[k], x.cells)).length;
  e.shown = e.shown
    .map((x) => ({ x, n: changed(x) }))
    .sort((a, b) => b.n - a.n || a.x.at - b.x.at)
    .slice(0, 8)
    .map(({ x }) => x)
    .sort((a, b) => a.at - b.at);
  e.skipped.reasons.sort((a, b) => b.count - a.count);
  return { result: e, whole: true };
}

/** Fewer lines lost is better; a line refused counts as lost too, but less. */
const cost = (e: Extracted) => e.problems.count * 3 + e.odd.count * 2 + e.skipped.count;

export interface Request {
  file: string;
  source: Source;
  wish: string;
  /** Accepted by the person, or by an earlier file: nothing in it changes. */
  fixed?: Spec;
  /** For the reasons, which the person reads. */
  language?: string;
  /** Swaps names and documents for others of the same shape in what Claude sees. */
  hide: boolean;
}

/**
 * Until the person accepts it, the specification is a proposal and may be corrected with the program. From
 * then on it is fixed. What judges the lines never changes, in either case.
 */
export async function extract(r: Request, tools: Tools): Promise<Extracted> {
  const run = tools.run ?? runProgram;
  const { source } = r;
  tools.onStep?.('reading', 1, 0);
  const { first, sample } = await sampleOf(source, tools.stopped);
  const mask = r.hide ? disguise(first, source.kind) : (cells: string[]) => cells;
  const base: Ask = { file: r.hide ? r.file.replace(/^.*(\.\w+)$/, 'file$1') : r.file, total: source.total, kind: source.kind, sample: sample.map((l) => ({ at: l.at, cells: mask(l.cells) })), wish: r.wish, language: r.language, fixed: r.fixed };
  let last: Ask['last'];
  let best: Extracted | null = null;
  try {
    for (let attempt = 1; attempt <= ATTEMPTS; attempt++) {
      if (tools.stopped?.()) throw new Stopped();
      tools.onStep?.('asking', attempt, 0);
      const text = await tools.ask(promptFor({ ...base, last }));
      tools.onStep?.('checking', attempt, 0);
      let spec: Spec | undefined;
      let code: string | undefined;
      try {
        ({ spec, code } = readAnswer(text, r.fixed));
        const wrong = checkSpec(spec, source.width, first.length);
        if (wrong) throw new Error(wrong);
        const { result: e, whole } = await apply(source, spec, code, tools, attempt, attempt < ATTEMPTS);
        last = { spec, code, error: e.count || e.problems.count ? undefined : 'every line was skipped', ...(await explain(e, mask, r.hide, run)) };
        if (!whole) continue;
        if (best && cost(e) >= cost(best)) await e.sink.drop();
        else {
          await best?.sink.drop();
          best = e;
        }
        if (!e.problems.count && e.count) return e;
      } catch (x) {
        if (x instanceof Stopped) throw x;
        last = { spec, code, error: String((x as Error).message ?? x), troubles: [], more: 0 };
      }
    }
    if (!best?.count) throw new Error(last?.error ?? last?.troubles[0]?.problem ?? 'no line became a row');
    return best;
  } catch (x) {
    await best?.sink.drop().catch(() => {});
    throw x;
  }
}

/** What failed, one line of each kind. When the data is disguised, the reason is found again in the disguised line. */
async function explain(e: Extracted, mask: (cells: string[]) => string[], hide: boolean, run: Run): Promise<{ troubles: Trouble[]; more: number }> {
  const kind = (p: string) => p.replace(/"(?:[^"\\]|\\.)*"|[\d.,-]+/g, '#');
  const seen = new Set<string>();
  const few = e.problems.list.filter((p) => seen.size < SHOWN && !seen.has(kind(p.problem)) && !!seen.add(kind(p.problem)));
  let troubles: Trouble[] = few.map(({ at, cells, problem }) => ({ at, cells, problem }));
  if (hide && troubles.length) {
    const hidden = troubles.map((t) => mask(t.cells));
    const ran = await run(e.code, hidden);
    troubles = troubles.map((t, i) => {
      const x = ran[i];
      const v = 'error' in x ? { problem: 'the program failed in it' } : judge(e.spec, x.out, hidden[i]);
      // It only fails with the real content: say which field, and nothing of what is in it.
      return { at: t.at, cells: hidden[i], problem: 'problem' in v ? v.problem : `${t.problem.split(' ')[0]} is not what the line says (the line shown here is disguised)` };
    });
  }
  return { troubles, more: e.problems.count - few.length };
}
export const isStopped = (e: unknown) => e instanceof Stopped;
