/**
 * Formulas of calculated columns: `price * quantity`, `if(total > 100, 'big', 'small')`.
 * A small language read here, never JavaScript, so a formula can't do anything but calculate.
 */
import type { Cell, ColumnInfo } from '../api/types';
import { tr } from './i18n';

export interface ComputedColumn {
  name: string;
  formula: string;
}

type Eval = (row: Cell[]) => Cell;
type Token = { t: 'num' | 'str' | 'name' | 'quoted' | 'op' | 'end'; v: string; at: number };

const fail = (pt: string, en: string): never => {
  throw new Error(tr(pt, en));
};

function tokens(src: string): Token[] {
  const out: Token[] = [];
  const re = /\s+|(\d+(?:\.\d+)?(?:e[+-]?\d+)?|\.\d+)|'((?:[^']|'')*)'|"((?:[^"]|"")*)"|\[([^\]]+)\]|([\p{L}_][\p{L}\p{N}_$]*)|(\|\||<=|>=|<>|!=|==|[-+*/%(),<>=])/uy;
  while (re.lastIndex < src.length) {
    const at = re.lastIndex;
    const m = re.exec(src);
    if (!m) return fail(`Não entendi “${src.slice(at, at + 12)}”.`, `Couldn't understand “${src.slice(at, at + 12)}”.`);
    if (m[1] !== undefined) out.push({ t: 'num', v: m[1], at });
    else if (m[2] !== undefined) out.push({ t: 'str', v: m[2].replace(/''/g, "'"), at });
    else if (m[3] !== undefined) out.push({ t: 'quoted', v: m[3].replace(/""/g, '"'), at });
    else if (m[4] !== undefined) out.push({ t: 'quoted', v: m[4], at });
    else if (m[5] !== undefined) out.push({ t: 'name', v: m[5], at });
    else if (m[6] !== undefined) out.push({ t: 'op', v: m[6], at });
  }
  return [...out, { t: 'end', v: '', at: src.length }];
}

/** A number, or null when the value isn't one. */
function num(v: Cell): number | null {
  if (typeof v === 'number') return v;
  if (typeof v === 'boolean') return v ? 1 : 0;
  if (v === null || !/^\s*[-+]?(\d+\.?\d*|\.\d+)(e[+-]?\d+)?\s*$/i.test(v)) return null;
  return Number(v);
}
/** 0.1 + 0.2 is 0.3 here. */
const tidy = (n: number): Cell => (Number.isFinite(n) ? (Number.isInteger(n) ? n : Number(n.toPrecision(15))) : null);
const text = (v: Cell) => (v === null ? '' : String(v));
const truth = (v: Cell) => v === true || (typeof v === 'number' ? v !== 0 : typeof v === 'string' && /^(t|true|1|yes)$/i.test(v));
const whole = (v: Cell) => /^-?\d+$/.test(text(v));

function math(op: string, a: Cell, b: Cell): Cell {
  if (a === null || b === null) return null;
  const x = num(a);
  const y = num(b);
  if (x === null || y === null) return op === '+' ? text(a) + text(b) : null;
  if ((op === '/' || op === '%') && y === 0) return null;
  const r = op === '+' ? x + y : op === '-' ? x - y : op === '*' ? x * y : op === '/' ? x / y : x % y;
  // Integers too big for a number keep every digit.
  if (op !== '/' && whole(a) && whole(b) && !(Number.isSafeInteger(r) && Number.isSafeInteger(x) && Number.isSafeInteger(y))) {
    const p = BigInt(text(a));
    const q = BigInt(text(b));
    return String(op === '+' ? p + q : op === '-' ? p - q : op === '*' ? p * q : p % q);
  }
  return tidy(r);
}
function order(a: Cell, b: Cell): number | null {
  if (a === null || b === null) return null;
  const x = num(a);
  const y = num(b);
  if (x !== null && y !== null) return x - y;
  if (typeof a === 'boolean' || typeof b === 'boolean') return Number(truth(a)) - Number(truth(b));
  return a < b ? -1 : a > b ? 1 : 0;
}

/** Dates are read as they are written, without changing the time zone. */
function date(v: Cell): Date | null {
  const m = /^(\d{4})-(\d\d)-(\d\d)(?:[T ](\d\d):(\d\d)(?::(\d\d))?)?/.exec(text(v));
  return m && new Date(Date.UTC(+m[1], +m[2] - 1, +m[3], +(m[4] ?? 0), +(m[5] ?? 0), +(m[6] ?? 0)));
}
const part = (f: (d: Date) => number) => (v: Cell[]) => {
  const d = date(v[0]);
  return d && f(d);
};
const number1 = (f: (n: number) => number) => (v: Cell[]) => {
  const n = num(v[0]);
  return n === null ? null : tidy(f(n));
};
const text1 = (f: (s: string) => Cell) => (v: Cell[]) => (v[0] === null ? null : f(text(v[0])));
const best = (sign: 1 | -1) => (v: Cell[]) => v.filter((x) => x !== null).reduce<Cell>((a, b) => (a === null || (order(b, a) ?? 0) * sign > 0 ? b : a), null);

/** Function → [fewest, most arguments, how it is written, what it does]. `if` and `coalesce` are here for the list. */
export const FUNCTIONS: Record<string, { min: number; max: number; use: string; run: (v: Cell[]) => Cell }> = {
  if: { min: 2, max: 3, use: tr('if(condição, então, senão)', 'if(condition, then, else)'), run: (v) => (truth(v[0]) ? v[1] : (v[2] ?? null)) },
  coalesce: { min: 1, max: 99, use: tr('coalesce(a, b): o primeiro que não é nulo', 'coalesce(a, b): the first that is not null'), run: (v) => v.find((x) => x !== null) ?? null },
  round: { min: 1, max: 2, use: tr('round(número, casas)', 'round(number, digits)'), run: (v) => {
    const n = num(v[0]);
    const d = Math.trunc(num(v[1] ?? 0) ?? 0);
    if (n === null) return null;
    const r = Number(`${Math.round(Number(`${Math.abs(n)}e${d}`))}e${-d}`);
    return Number.isNaN(r) ? n : Math.sign(n) * r;
  } },
  floor: { min: 1, max: 1, use: 'floor(n)', run: number1(Math.floor) },
  ceil: { min: 1, max: 1, use: 'ceil(n)', run: number1(Math.ceil) },
  abs: { min: 1, max: 1, use: 'abs(n)', run: number1(Math.abs) },
  sqrt: { min: 1, max: 1, use: 'sqrt(n)', run: number1(Math.sqrt) },
  power: { min: 2, max: 2, use: 'power(n, e)', run: (v) => { const a = num(v[0]); const b = num(v[1]); return a === null || b === null ? null : tidy(a ** b); } },
  least: { min: 1, max: 99, use: 'least(a, b, …)', run: best(-1) },
  greatest: { min: 1, max: 99, use: 'greatest(a, b, …)', run: best(1) },
  upper: { min: 1, max: 1, use: 'upper(t)', run: text1((s) => s.toUpperCase()) },
  lower: { min: 1, max: 1, use: 'lower(t)', run: text1((s) => s.toLowerCase()) },
  trim: { min: 1, max: 1, use: 'trim(t)', run: text1((s) => s.trim()) },
  length: { min: 1, max: 1, use: 'length(t)', run: text1((s) => [...s].length) },
  concat: { min: 1, max: 99, use: 'concat(a, b, …)', run: (v) => v.map(text).join('') },
  substr: { min: 2, max: 3, use: tr('substr(t, início, tamanho)', 'substr(t, start, length)'), run: (v) => {
    const from = num(v[1]);
    if (v[0] === null || from === null) return null;
    const size = v.length > 2 ? num(v[2]) : null;
    return [...text(v[0])].slice(Math.max(0, from - 1), size === null ? undefined : Math.max(0, from - 1 + size)).join('');
  } },
  replace: { min: 3, max: 3, use: tr('replace(t, de, para)', 'replace(t, from, to)'), run: (v) => (v[0] === null ? null : text(v[1]) === '' ? v[0] : text(v[0]).split(text(v[1])).join(text(v[2]))) },
  contains: { min: 2, max: 2, use: tr('contains(t, trecho)', 'contains(t, part)'), run: (v) => (v[0] === null ? null : text(v[0]).toLowerCase().includes(text(v[1]).toLowerCase())) },
  year: { min: 1, max: 1, use: 'year(d)', run: part((d) => d.getUTCFullYear()) },
  month: { min: 1, max: 1, use: 'month(d)', run: part((d) => d.getUTCMonth() + 1) },
  day: { min: 1, max: 1, use: 'day(d)', run: part((d) => d.getUTCDate()) },
  hour: { min: 1, max: 1, use: 'hour(d)', run: part((d) => d.getUTCHours()) },
  days: { min: 2, max: 2, use: tr('days(início, fim): dias entre as datas', 'days(start, end): days between the dates'), run: (v) => { const a = date(v[0]); const b = date(v[1]); return a && b ? Math.floor((b.getTime() - a.getTime()) / 86_400_000) : null; } },
  today: { min: 0, max: 0, use: 'today()', run: () => { const d = new Date(); return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`; } },
};

/** Reads a formula; throws an explanation when it is wrong. */
export function compile(formula: string, names: string[]): Eval {
  const list = tokens(formula);
  if (list.length === 1) return fail('Escreva a fórmula.', 'Write the formula.');
  let at = 0;
  let depth = 0;
  const peek = () => list[at];
  const word = (w: string) => peek().t === 'name' && peek().v.toLowerCase() === w;
  const op = (...o: string[]) => peek().t === 'op' && o.includes(peek().v);
  const expect = (v: string) => {
    if (!op(v)) fail(`Falta “${v}”${peek().t === 'end' ? ' no fim' : ` antes de “${peek().v}”`}.`, `Missing “${v}” ${peek().t === 'end' ? 'at the end' : `before “${peek().v}”`}.`);
    at++;
  };
  const column = (name: string, exact: boolean): Eval => {
    let i = names.indexOf(name);
    if (i < 0) i = names.findIndex((n) => n.toLowerCase() === name.toLowerCase());
    if (i < 0) return fail(`Não há a coluna “${name}”${exact ? '' : '. Textos ficam entre aspas simples'}.`, `There is no column “${name}”${exact ? '' : '. Texts go between single quotes'}.`);
    return (r) => r[i] ?? null;
  };
  const binary = (next: () => Eval, ops: string[], f: (o: string, a: Cell, b: Cell) => Cell) => () => {
    let a = next();
    while (op(...ops)) {
      const o = list[at++].v;
      const l = a;
      const r = next();
      a = (row) => f(o, l(row), r(row));
    }
    return a;
  };
  const atom = (): Eval => {
    const k = list[at++];
    if (k.t === 'num') {
      const n = whole(k.v) && !Number.isSafeInteger(Number(k.v)) ? k.v : Number(k.v);
      return () => n;
    }
    if (k.t === 'str') return () => k.v;
    if (k.t === 'quoted') return column(k.v, true);
    if (k.t === 'op' && k.v === '(') {
      const e = or();
      expect(')');
      return e;
    }
    if (k.t === 'name') {
      if (op('(')) {
        const name = k.v.toLowerCase();
        if (!Object.hasOwn(FUNCTIONS, name)) return fail(`Não conheço a função ${k.v}.`, `Unknown function ${k.v}.`);
        const f = FUNCTIONS[name];
        at++;
        const args: Eval[] = [];
        if (!op(')'))
          do args.push(or());
          while (op(',') && ++at);
        expect(')');
        if (args.length < f.min || args.length > f.max) return fail(`Use assim: ${f.use}`, `Use it like this: ${f.use}`);
        return (r) => f.run(args.map((a) => a(r)));
      }
      // A column wins over a word of the language.
      const w = k.v.toLowerCase();
      if (!names.some((n) => n.toLowerCase() === w)) {
        if (w === 'null') return () => null;
        if (w === 'true' || w === 'false') return () => w === 'true';
      }
      return column(k.v, false);
    }
    return k.t === 'end' ? fail('A fórmula está pela metade.', 'The formula is unfinished.') : fail(`Não esperava “${k.v}”.`, `Didn't expect “${k.v}”.`);
  };
  const unary = (): Eval => {
    if (++depth > 200) fail('A fórmula é grande demais.', 'The formula is too big.');
    try {
      if (op('-')) {
        at++;
        const e = unary();
        return (r) => math('-', 0, e(r));
      }
      return atom();
    } finally {
      depth--;
    }
  };
  const mul = binary(unary, ['*', '/', '%'], math);
  const add = binary(mul, ['+', '-', '||'], (o, a, b) => (o === '||' ? (a === null || b === null ? null : text(a) + text(b)) : math(o, a, b)));
  const comparison = (): Eval => {
    const a = add();
    if (word('is')) {
      at++;
      const not = word('not');
      if (not) at++;
      if (!word('null')) return fail('Depois de IS vem NULL ou NOT NULL.', 'After IS comes NULL or NOT NULL.');
      at++;
      return (r) => (a(r) === null) !== not;
    }
    if (!op('=', '==', '<>', '!=', '<', '>', '<=', '>=')) return a;
    const o = list[at++].v;
    const b = add();
    return (r) => {
      const c = order(a(r), b(r));
      if (c === null) return null;
      return o === '=' || o === '==' ? c === 0 : o === '<>' || o === '!=' ? c !== 0 : o === '<' ? c < 0 : o === '>' ? c > 0 : o === '<=' ? c <= 0 : c >= 0;
    };
  };
  const not = (): Eval => {
    if (!word('not')) return comparison();
    at++;
    const e = not();
    return (r) => {
      const v = e(r);
      return v === null ? null : !truth(v);
    };
  };
  const and = (): Eval => {
    let a = not();
    while (word('and')) {
      at++;
      const l = a;
      const r = not();
      a = (row) => truth(l(row)) && truth(r(row));
    }
    return a;
  };
  const or = (): Eval => {
    let a = and();
    while (word('or')) {
      at++;
      const l = a;
      const r = and();
      a = (row) => truth(l(row)) || truth(r(row));
    }
    return a;
  };
  const e = or();
  if (peek().t !== 'end') fail(`Não esperava “${peek().v}”.`, `Didn't expect “${peek().v}”.`);
  return e;
}

/** The columns and rows with the calculated ones at the end. A formula can use the ones before it. */
export function withComputed(columns: ColumnInfo[], rows: Cell[][], computed: ComputedColumn[] | undefined): { columns: ColumnInfo[]; rows: Cell[][] } {
  if (!computed?.length || !columns.length) return { columns, rows };
  const names = columns.map((c) => c.name);
  const run: Eval[] = [];
  for (const c of computed) {
    try {
      run.push(compile(c.formula, names));
    } catch {
      // The query no longer brings a column that the formula uses.
      run.push(() => null);
    }
    names.push(c.name);
  }
  const out = rows.map((r) => {
    const row = [...r];
    // New rows can still be short of values.
    row.length = columns.length;
    for (const f of run) row.push(f(row));
    return row;
  });
  const kinds = computed.map((_, i): ColumnInfo['kind'] => {
    const at = columns.length + i;
    const v = out.find((r) => r[at] !== null)?.[at];
    if (typeof v === 'boolean') return 'bool';
    return typeof v === 'number' || (typeof v === 'string' && whole(v) && out.every((r) => r[at] === null || num(r[at]) !== null)) ? 'number' : 'text';
  });
  return { columns: [...columns, ...computed.map((c, i) => ({ name: c.name, typeName: tr('calculada', 'calculated'), kind: kinds[i] }))], rows: out };
}
