/** Extensions made by other people: what they add to the app, and running their commands. */
import { rpc, saveMadeFile } from '../api';
import type { Cell, ColumnInfo, SavedConnection } from '../api/types';
import type { Extension } from '../api/generated/Extension';
import type { ExtensionCommand } from '../api/generated/ExtensionCommand';
import type { ExtensionPlace } from '../api/generated/ExtensionPlace';
import { runInWorker } from '../lib/extensionHost';
import { tr } from '../lib/i18n';
import { added, make, type Base } from '../lib/themes.svelte';
import { qualified, quoteIdent } from '../lib/dialects.svelte';
import { read } from '../mcp/common';
import { catalog } from './catalog.svelte';
import { connections } from './connections.svelte';
import { journal } from './journal.svelte';
import { ui } from './ui.svelte';
import { workspace } from './workspace.svelte';
import { drivers } from './drivers.svelte';

/** Where a command was called. */
export interface Target {
  connId: string;
  schema?: string | null;
  table?: string;
  /** Text of the editor or of the query. */
  sql?: string;
  result?: { columns: ColumnInfo[]; rows: Cell[][]; truncated: boolean };
}

class Extensions {
  list = $state<Extension[]>([]);
  loaded = $state(false);
  running = $state<Record<string, () => void>>({});
  readonly on = $derived(this.list.filter((e) => e.enabled && e.manifest));
  readonly snippets = $derived(this.on.flatMap((e) => e.manifest!.snippets));

  async load() {
    this.list = await rpc('listExtensions');
    this.loaded = true;
    added.list = this.on.flatMap((e) =>
      e.manifest!.themes.map((t) => {
        const scheme = t.dark ? ('dark' as const) : ('light' as const);
        return { id: `${e.id}.${t.id}`, name: t.name, note: t.note || e.manifest!.name, scheme, vars: make(t.colors as unknown as Base, scheme) };
      }),
    );
  }

  /** It arrives turned off: what it brings is shown before. */
  async install(source: string) {
    const e = await rpc('installExtension', { source });
    await this.load();
    return e;
  }
  async turn(id: string, on: boolean) {
    const e = await rpc('enableExtension', { id, on });
    if (on) for (const d of e.manifest?.drivers ?? []) await drivers.save(d);
    await this.load();
  }
  async remove(id: string) {
    const mine = this.list.find((e) => e.id === id)?.manifest?.drivers ?? [];
    const used = mine.filter((d) => connections.all.some((c) => c.jdbc?.driver === d.id));
    if (used.length) throw new Error(tr(`Há conexões que usam ${used.map((d) => d.name).join(', ')}. Mude o driver delas primeiro.`, `Some connections use ${used.map((d) => d.name).join(', ')}. Change their driver first.`));
    await drivers.load();
    for (const d of mine) if (drivers.get(d.id)) await drivers.remove(d.id);
    await rpc('removeExtension', { id });
    await this.load();
  }

  commands(on: ExtensionPlace, c: SavedConnection | null | undefined): { extension: Extension; command: ExtensionCommand }[] {
    return this.on.flatMap((extension) => extension.manifest!.commands.filter((x) => x.on === on && (!x.databases?.length || (!!c && (x.databases.includes(c.driver) || (!!c.jdbc && x.databases.includes(c.jdbc.driver)))))).map((command) => ({ extension, command })));
  }
  /** Ready to go in a menu. */
  menu(on: ExtensionPlace, connId: string, target: () => Omit<Target, 'connId'>) {
    return this.commands(on, connections.get(connId)).map(({ extension, command }) => ({ label: command.title, icon: 'extension', hint: extension.manifest!.name, action: () => void this.run(extension.id, command.id, { connId, ...target() }) }));
  }

  /** From a menu: what goes wrong shows up as a notice. */
  async run(id: string, command: string, t: Target) {
    try {
      await this.start(id, command, t);
    } catch (e) {
      ui.notify(`${this.list.find((x) => x.id === id)?.manifest?.name ?? id}: ${String((e as Error).message ?? e)}`, 'error');
    }
  }

  async start(id: string, command: string, t: Target, notes: (text: string) => void = (text) => ui.notify(text, 'info')): Promise<void> {
    const m = this.on.find((e) => e.id === id)?.manifest;
    const c = m?.commands.find((x) => x.id === command);
    const conn = connections.get(t.connId);
    if (!m || !c || !conn) throw new Error(tr('A extensão está desligada.', 'The extension is off.'));
    const quotedTable = t.table ? qualified(t.schema ?? '', t.table, conn.driver) : '';
    if (c.sql != null) {
      const values: Record<string, string> = { table: quotedTable, schema: t.schema ? quoteIdent(t.schema, conn.driver) : '', name: t.table ?? '', sql: t.sql ?? '' };
      workspace.newSqlTab(conn.id, c.sql.replace(/\$\{(table|schema|name|sql)\}/g, (_, k: string) => values[k]) + '\n', t.schema ?? null);
      return;
    }
    const may = (p: 'read' | 'write') => {
      if (!m.permissions.includes(p)) throw new Error(`"${p}" is not in the permissions of extension.json`);
    };
    const text = (v: unknown, what: string) => {
      if (typeof v !== 'string' || !v.trim()) throw new Error(`${what} must be a text`);
      return v;
    };
    let stopped = false;
    const calls: Record<string, (...a: unknown[]) => Promise<unknown>> = {
      columns: async (schema, table) => {
        await connections.ensureConnected(conn.id);
        const d = await catalog.tableDetails(conn.id, typeof schema === 'string' ? schema : '', text(table, 'table'));
        const kind = (type: string) => (/int|numeric|decimal|float|double|real|serial|number|money/i.test(type) && !/interval|point/i.test(type) ? 'number' : /^bool/i.test(type) ? 'bool' : /json/i.test(type) ? 'json' : /\[\]$|^array/i.test(type) ? 'array' : /date|time/i.test(type) ? 'date' : 'text');
        return d.columns.map((x) => ({ name: x.name, type: x.dataType, kind: kind(x.dataType), nullable: x.nullable, primaryKey: x.primaryKey, comment: x.comment }));
      },
      query: async (sql, o) => {
        may('read');
        const q = text(sql, 'sql');
        await connections.ensureConnected(conn.id);
        if (!(await rpc('onlyReads', { sql: q, dialect: conn.driver }))) throw new Error('sonda.query only reads; use sonda.execute to change something');
        const limit = Math.min(10_000, Math.max(1, Number((o as { limit?: number } | undefined)?.limit) || 1000));
        const all = await read(conn, q, { onCancel: () => {}, cancelled: () => stopped } as unknown as Parameters<typeof read>[2], { schema: t.schema ?? undefined, limit });
        const r = all.find((x) => x.error) ?? all.at(-1);
        if (!r || r.error) throw new Error(r?.error?.message ?? 'no result');
        return { columns: r.columns, rows: r.rows, truncated: r.truncated };
      },
      execute: async (sql) => {
        may('write');
        const q = text(sql, 'sql');
        if (conn.readOnly) throw new Error(`${conn.name} is read-only`);
        await connections.ensureConnected(conn.id);
        if (!(await this.ask({ title: tr(`${m.name} quer alterar ${conn.name}`, `${m.name} wants to change ${conn.name}`), body: tr('Confira o SQL antes de deixar.', 'Check the SQL before letting it.'), sql: q }))) throw new Error('the user said no');
        const session = `extension:${crypto.randomUUID()}`;
        try {
          const { results } = await rpc('query', { id: conn.id, session, sql: q, mode: 'all', schema: t.schema ?? null, limit: 100 });
          const bad = results.find((r) => r.error);
          for (const r of results) journal.remember({ sql: r.statement, connId: conn.id, at: Date.now(), ms: r.durationMs, ok: !r.error });
          if (bad) throw new Error(bad.error!.message);
          return { rowsAffected: results.reduce((n, r) => n + (r.rowsAffected ?? 0), 0) };
        } finally {
          void rpc('closeSession', { id: conn.id, session }).catch(() => {});
        }
      },
      openEditor: async (sql) => void workspace.newSqlTab(conn.id, text(sql, 'sql'), t.schema ?? null),
      notify: async (x) => notes(text(x, 'text').slice(0, 500)),
      copy: async (x) => navigator.clipboard.writeText(text(x, 'text')),
      save: async (name, x) => !!(await saveMadeFile({ text: String(x) }, text(name, 'name').replace(/[\\/:*?"<>|]/g, '-').slice(0, 120), m.name)),
      ask: async (label, value) => this.askText(`${m.name}: ${c.title}`, text(label, 'label').slice(0, 200), typeof value === 'string' ? value : ''),
    };
    const code = await rpc('extensionCode', { id });
    const input = $state.snapshot({ connection: { name: conn.name, database: conn.database, driver: conn.jdbc?.driver ?? conn.driver }, schema: t.schema ?? null, table: t.table ?? null, quotedTable: quotedTable || null, sql: t.sql ?? null, columns: t.result?.columns ?? null, rows: t.result?.rows ?? null, truncated: t.result?.truncated ?? false });
    const quote = quoteIdent('a', conn.driver)[0];
    const job = runInWorker(code, command, input, /["`[]/.test(quote) ? quote : quoteIdent('a b', conn.driver)[0], (method, args) => {
      if (!Object.hasOwn(calls, method)) throw new Error(`there is no sonda.${method}`);
      return calls[method](...args);
    });
    const key = `${id}.${command}`;
    this.running[key] = () => ((stopped = true), job.stop());
    try {
      await job.done;
    } finally {
      delete this.running[key];
    }
  }

  /** A dialog may already be open: this one waits for its turn. */
  private async free() {
    while (ui.dialog) await new Promise((ok) => setTimeout(ok, 200));
  }
  private async ask(d: { title: string; body: string; sql: string }): Promise<boolean> {
    await this.free();
    return new Promise((ok) => ui.confirm({ ...d, cancel: () => ok(false), buttons: [{ label: tr('Rodar', 'Run'), tone: 'danger', action: () => ok(true) }] }));
  }
  private async askText(title: string, label: string, value: string): Promise<string | null> {
    await this.free();
    return new Promise((ok) => ui.confirm({ title, body: '', input: { label, value }, cancel: () => ok(null), buttons: [{ label: 'OK', tone: 'primary', action: (x) => ok(x) }] }));
  }
}
export const extensions = new Extensions();

/** What an extension brings, to read before turning it on. */
export function brings(e: Extension): string[] {
  const m = e.manifest;
  if (!m) return [];
  const list = (n: string[], one: string, many: string) => (n.length ? [`${n.length} ${n.length === 1 ? one : many}: ${n.join(', ')}`] : []);
  return [
    ...list(m.commands.map((c) => c.title), tr('comando', 'command'), tr('comandos', 'commands')),
    ...list(m.themes.map((t) => t.name), tr('tema', 'theme'), tr('temas', 'themes')),
    ...list(m.snippets.map((s) => s.prefix), tr('modelo de SQL', 'SQL template'), tr('modelos de SQL', 'SQL templates')),
    ...list(m.drivers.map((d) => `${d.name}${d.files.map((f) => ` (${f.maven ?? f.link ?? f.path})`).join('')}`), 'driver JDBC', 'drivers JDBC'),
    ...(m.main ? [m.permissions.includes('read') ? tr('O código dela pode ler dados das conexões em que você a usar.', 'Its code can read data from the connections you use it in.') : tr('O código dela não lê os bancos, só as colunas e as linhas que você der.', "Its code doesn't read the databases, only the columns and rows you give it."), ...(m.permissions.includes('write') ? [tr('Pode pedir para alterar dados; você confirma cada SQL.', 'It can ask to change data; you confirm each SQL.')] : []), tr('O código não acessa a internet nem os seus arquivos.', "The code doesn't reach the internet or your files.")] : []),
    ...(m.drivers.length ? [tr('Um driver JDBC é um programa e roda com acesso ao computador. Ligue só se confiar em quem fez.', 'A JDBC driver is a program that runs with access to the computer. Only turn it on if you trust who made it.')] : []),
  ];
}
