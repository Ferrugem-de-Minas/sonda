/**
 * Commands of the SQL editor, one per line: @set, @unset, @echo, @include and @export.
 * They are read here and never reach the database.
 */
import { tr } from './i18n';

/** Where the string, quoted name or comment that opens at `i` ends; `i` when nothing opens there. */
export function skip(sql: string, i: number, dialect: string): number {
  const n = sql.length;
  const c = sql[i];
  const two = sql.slice(i, i + 2);
  if (two === '--' || (c === '#' && dialect === 'mysql')) {
    const e = sql.indexOf('\n', i);
    return e < 0 ? n : e;
  }
  if (two === '/*') {
    const e = sql.indexOf('*/', i + 2);
    return e < 0 ? n : e + 2;
  }
  if (c === "'" || c === '"' || c === '`') {
    let j = i + 1;
    while (j < n) {
      if (sql[j] === '\\' && dialect !== 'postgres' && dialect !== 'sqlite') j += 2;
      else if (sql[j] === c && sql[j + 1] === c) j += 2;
      else if (sql[j] === c) break;
      else j++;
    }
    return Math.min(n, j + 1);
  }
  if (c === '$' && dialect === 'postgres') {
    const m = /^\$([A-Za-z_]\w*)?\$/.exec(sql.slice(i, i + 70));
    if (m) {
      const e = sql.indexOf(m[0], i + m[0].length);
      return e < 0 ? n : e + m[0].length;
    }
  }
  return i;
}

function scanVariables(sql: string, dialect: string, f: (name: string) => string | null): string {
  let out = '';
  let i = 0;
  while (i < sql.length) {
    const end = skip(sql, i, dialect);
    if (end > i) {
      out += sql.slice(i, end);
      i = end;
      continue;
    }
    const c = sql[i];
    let m: RegExpExecArray | null = null;
    if (c === '$' && sql[i + 1] === '{') m = /^\$\{\s*([A-Za-z_][\w.]*)\s*\}/.exec(sql.slice(i, i + 200));
    else if (c === ':' && sql[i + 1] !== ':' && sql[i - 1] !== ':' && /[\s(,=<>]/.test(sql[i - 1] ?? ' ')) {
      m = /^:([A-Za-z_]\w*)/.exec(sql.slice(i, i + 200));
      if (m && sql[i + m[0].length] === '=') m = null;
    }
    if (m) {
      out += f(m[1]) ?? m[0];
      i += m[0].length;
      continue;
    }
    out += c;
    i++;
  }
  return out;
}

/**
 * Names of ${name} and :name variables, outside strings and comments.
 * `::type` casts and `:=` assignments are not variables.
 */
export function findVariables(sql: string, dialect: string): string[] {
  const names: string[] = [];
  scanVariables(sql, dialect, (name) => {
    if (!names.includes(name)) names.push(name);
    return null;
  });
  return names;
}
export function substituteVariables(sql: string, values: Record<string, string>, dialect: string) {
  return scanVariables(sql, dialect, (name) => (Object.hasOwn(values, name) ? values[name] : null));
}

export type CommandName = 'set' | 'unset' | 'echo' | 'include' | 'export';
export interface Command {
  name: CommandName;
  arg: string;
  from: number;
  to: number;
}

/** The commands of a script. Only at the start of a line and of a statement, so `@set` inside a query stays SQL. */
export function commands(sql: string, dialect: string): Command[] {
  const out: Command[] = [];
  if (!/^[ \t]*@(set|unset|echo|include|export)\b/im.test(sql)) return out;
  let i = 0;
  let fresh = true;
  while (i < sql.length) {
    if (fresh && sql[i] === '@' && /(^|\n)[ \t]*$/.test(sql.slice(Math.max(0, sql.lastIndexOf('\n', i - 1)), i))) {
      const e = sql.indexOf('\n', i);
      const to = e < 0 ? sql.length : e;
      const m = /^@(set|unset|echo|include|export)(?:\s+(.*))?$/i.exec(sql.slice(i, to).trimEnd());
      if (m) {
        const name = m[1].toLowerCase() as CommandName;
        // A semicolon at the end is a habit, except where it may be part of the text.
        const arg = (m[2] ?? '').trim();
        out.push({ name, arg: name === 'echo' ? arg : arg.replace(/\s*;$/, ''), from: i, to });
        i = to;
        continue;
      }
    }
    const end = skip(sql, i, dialect);
    if (end > i) {
      if (!/^(--|\/\*|#)/.test(sql.slice(i, i + 2))) fresh = false;
      i = end;
      continue;
    }
    if (sql[i] === ';') fresh = true;
    else if (!/\s/.test(sql[i])) fresh = false;
    i++;
  }
  return out;
}

/** The script with the commands turned into spaces: what is left is SQL, in the same positions. */
export function blankCommands(sql: string, dialect: string): string {
  let out = '';
  let at = 0;
  for (const c of commands(sql, dialect)) {
    out += sql.slice(at, c.from) + ' '.repeat(c.to - c.from);
    at = c.to;
  }
  return out + sql.slice(at);
}

export type Step =
  | { kind: 'sql'; sql: string; at: number; end: number; inside: boolean }
  | { kind: 'echo'; text: string; at: number; end: number; inside: boolean }
  | { kind: 'export'; path: string; sql: string; at: number; end: number; inside: boolean };

export interface Sources {
  dialect: string;
  /** Text of another script, and the name it is known by, to resolve what it includes. */
  read: (path: string, from: string | null) => Promise<{ name: string; text: string }>;
  split: (sql: string) => Promise<{ start: number; end: number }[]>;
  /** Asks for the values a script uses and doesn't set; null cancels the run. */
  ask: (names: string[]) => Promise<Record<string, string> | null>;
}

const unquote = (s: string) => /^(["'])(.*)\1$/.exec(s)?.[2] ?? s;

/**
 * What a script does, in order, with everything included and every variable filled in.
 * Nothing runs before the whole script was understood. Null when the person gave up.
 * With a cursor, only the step under it, with the variables set above.
 */
export async function plan(script: string, base: number, src: Sources, name: string | null = null, cursor?: number): Promise<Step[] | null> {
  type Raw = { what: 'sql' | 'set' | 'unset' | 'echo' | 'export'; text: string; path?: string; at: number; end: number; inside: boolean };
  const raw: Raw[] = [];

  const walk = async (text: string, me: string | null, open: string[], place: { at: number; end: number } | null) => {
    const list = commands(text, src.dialect);
    let at = 0;
    let target: { path: string; at: number } | null = null;
    const where = (from: number, to: number) => ({ at: place?.at ?? base + from, end: place?.end ?? base + to, inside: !!place });
    const sql = async (from: number, to: number) => {
      let start = from;
      if (target) {
        const first = (await src.split(text.slice(from, to)))[0];
        if (!first) return;
        raw.push({ what: 'export', path: target.path, text: text.slice(from + first.start, from + first.end), ...where(from + first.start, from + first.end) });
        target = null;
        start = from + first.end;
        while (/[\s;]/.test(text[start] ?? '') && start < to) start++;
      }
      if (text.slice(start, to).trim()) raw.push({ what: 'sql', text: text.slice(start, to), ...where(start, to) });
    };
    for (const c of list) {
      await sql(at, c.from);
      at = c.to;
      if (target) throw new Error(tr(`Falta a consulta depois de @export ${(target as { path: string }).path}.`, `There is no query after @export ${(target as { path: string }).path}.`));
      if (c.name === 'export') {
        if (!c.arg) throw new Error(tr('Diga o arquivo: @export clientes.csv', 'Name the file: @export customers.csv'));
        target = { path: unquote(c.arg), at: c.from };
      } else if (c.name === 'include') {
        if (!c.arg) throw new Error(tr('Diga o script: @include outro.sql', 'Name the script: @include other.sql'));
        const other = await src.read(unquote(c.arg), me);
        if (open.includes(other.name)) throw new Error(tr(`${other.name} inclui a si mesmo.`, `${other.name} includes itself.`));
        await walk(other.text, other.name, [...open, other.name], where(c.from, c.to));
      } else raw.push({ what: c.name, text: c.arg, ...where(c.from, c.to) });
    }
    await sql(at, text.length);
    if (target) throw new Error(tr(`Falta a consulta depois de @export ${(target as { path: string }).path}.`, `There is no query after @export ${(target as { path: string }).path}.`));
  };
  await walk(script, name, name ? [name] : [], null);
  if (cursor !== undefined) {
    // SQL between two commands may hold several statements: only the one under the cursor.
    const one: Raw[] = [];
    for (const r of raw) {
      if (r.what !== 'sql' || r.inside) one.push(r);
      else for (const s of await src.split(r.text)) one.push({ ...r, text: r.text.slice(s.start, s.end), at: r.at + s.start, end: r.at + s.end });
    }
    const runs = one.filter((r) => r.what !== 'set' && r.what !== 'unset');
    const line = commands(script, src.dialect).find((c) => cursor >= base + c.from && cursor <= base + c.to);
    const next = line?.name === 'export' ? runs.find((r) => r.what === 'export' && r.at >= base + line.from) : undefined;
    const here = next ?? (line && (line.name === 'set' || line.name === 'unset') ? undefined : (runs.find((r) => cursor >= r.at && cursor <= r.end + 1) ?? [...runs].reverse().find((r) => r.at <= cursor) ?? runs[0]));
    if (!here) return [];
    const last = one.indexOf(here);
    raw.splice(0, raw.length, ...one.filter((r, i) => r === here || (i < last && (r.what === 'set' || r.what === 'unset')) || (here.inside && r.inside && r.at === here.at)));
  }

  // A first pass finds what nobody set; a second one fills everything in.
  const fill = (given: Record<string, string>, missing: string[]) => {
    const values = { ...given };
    const steps: Step[] = [];
    const put = (text: string) => {
      for (const n of findVariables(text, src.dialect)) if (!Object.hasOwn(values, n) && !missing.includes(n)) missing.push(n);
      return substituteVariables(text, values, src.dialect);
    };
    // Paths and messages are not SQL: only ${name}, also between quotes.
    const plain = (text: string) =>
      text.replace(/\$\{\s*([A-Za-z_][\w.]*)\s*\}/g, (all, n: string) => {
        if (Object.hasOwn(values, n)) return values[n];
        if (!missing.includes(n)) missing.push(n);
        return all;
      });
    for (const r of raw) {
      const { at, end, inside } = r;
      if (r.what === 'set') {
        const m = /^([A-Za-z_][\w.]*)\s*(?:=\s*|\s)(.*)$/.exec(r.text);
        if (!m) throw new Error(tr(`Escreva @set nome = valor, não “@set ${r.text}”.`, `Write @set name = value, not “@set ${r.text}”.`));
        values[m[1]] = plain(m[2]);
      } else if (r.what === 'unset') delete values[r.text];
      else if (r.what === 'echo') steps.push({ kind: 'echo', text: plain(r.text), at, end, inside });
      else if (r.what === 'export') steps.push({ kind: 'export', path: plain(r.path!), sql: put(r.text), at, end, inside });
      else steps.push({ kind: 'sql', sql: put(r.text), at, end, inside });
    }
    return steps;
  };
  const missing: string[] = [];
  const steps = fill({}, missing);
  if (!missing.length) return steps;
  const given = await src.ask(missing);
  return given && fill(given, []);
}
