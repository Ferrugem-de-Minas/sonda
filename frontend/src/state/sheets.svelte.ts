/** Files with data that Claude prepares as tables, kept in a database of this computer. Only while Claude is there. */
import { rpc } from '../api';
import type { SheetInfo } from '../api/generated/SheetInfo';
import type { Extracted, Sink } from '../lib/extraction/extract';
import type { Kind, Source } from '../lib/extraction/source';
import type { Field, FieldType, Spec, Value } from '../lib/extraction/spec';
import { tr } from '../lib/i18n';
import { assistant } from './assistant.svelte';
import { catalog } from './catalog.svelte';
import { connections } from './connections.svelte';
import { projects } from './projects.svelte';
import { persist, store } from './storage';

export interface Sheet {
  table: string;
  /** The file it came from. */
  file: string;
  at: number;
  rows: number;
  signature: string | null;
  spec: Spec;
  /** The program that read it, used again for the next file of the same format. */
  code: string;
}
/** Anything with data goes, in one of these. */
const TYPES = ['csv', 'tsv', 'xlsx', 'xlsm', 'xlsb', 'xls', 'ods', 'json', 'jsonl', 'ndjson', 'txt', 'log'];
export const SHEET_FILES = TYPES.map((t) => `.${t}`).join(',');
export const isSheetFile = (name: string) => TYPES.includes(name.split('.').pop()!.toLowerCase());
export const sheetTypes = () => tr('CSV, TSV, Excel, LibreOffice (.ods), JSON, JSONL, TXT e LOG', 'CSV, TSV, Excel, LibreOffice (.ods), JSON, JSONL, TXT and LOG');

/** A file that is read in pieces, from the screen or from the disk. */
export interface Input {
  name: string;
  size: number;
  part(from: number, to: number): Promise<ArrayBuffer>;
}
export const inputOf = (f: File): Input => ({ name: f.name, size: f.size, part: (from, to) => f.slice(from, to).arrayBuffer() });

const MAX = 2 * 1024 ** 3;
const PIECE = 3 * 1024 * 1024;
const SCHEMA = 'main';
const STAGE = 'sonda_reading_';
const SQL_TYPE: Record<FieldType, string> = { text: 'TEXT', integer: 'INTEGER', decimal: 'NUMERIC', date: 'DATE', datetime: 'DATETIME', boolean: 'BOOLEAN' };

function base64(buf: ArrayBuffer) {
  const bytes = new Uint8Array(buf);
  let bin = '';
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}
const quote = (n: string) => `"${n.replaceAll('"', '""')}"`;

/** A file copied to the disk of the app, which gives it back in blocks. */
export class OpenFile implements Source {
  private constructor(private id: string, readonly name: string, readonly info: SheetInfo) {}
  get kind(): Kind {
    return this.info.kind;
  }
  get width() {
    return this.info.width;
  }
  get total() {
    return this.info.total;
  }

  static async open(f: Input, sheet: string | null = null, onRead: (done: number) => void = () => {}): Promise<OpenFile> {
    if (!isSheetFile(f.name)) throw new Error(tr(`Os tipos aceitos são ${sheetTypes()}.`, `The types accepted are ${sheetTypes()}.`));
    if (f.size > MAX) throw new Error(tr('O arquivo tem mais de 2 GB. Divida-o em partes menores.', 'The file is larger than 2 GB. Split it into smaller parts.'));
    let id: string | null = null;
    try {
      for (let at = 0; at < f.size || !id; at += PIECE) {
        id = await rpc('sheetUpload', { id, base64: base64(await f.part(at, Math.min(f.size, at + PIECE))) });
        onRead(Math.min(1, (at + PIECE) / Math.max(1, f.size)));
      }
      return await new OpenFile(id, f.name, null as never).pick(sheet);
    } catch (e) {
      if (id) void rpc('sheetClose', { id }).catch(() => {});
      throw e;
    }
  }
  /** Reads another sheet of the same file. */
  async pick(sheet: string | null): Promise<OpenFile> {
    const info = await rpc('sheetPrepare', { id: this.id, name: this.name, sheet });
    if (!info.total) throw new Error(tr('O arquivo está vazio.', 'The file is empty.'));
    return new OpenFile(this.id, this.name, info);
  }
  async *blocks() {
    for (let from: number | null = 0; from !== null; ) {
      const b: { rows: string[][]; lines: number[]; next?: number | null } = await rpc('sheetRows', { id: this.id, width: this.width, from });
      yield b;
      from = b.next ?? null;
    }
  }
  close() {
    void rpc('sheetClose', { id: this.id }).catch(() => {});
  }
}

/** A table apart, where the rows wait for the person to accept them. */
class Stage implements Sink {
  static made = 0;
  readonly table = `${STAGE}${Date.now()}_${++Stage.made}`;
  private started = false;
  constructor(private connId: string, private spec: Spec) {}

  async write(rows: Value[][]) {
    const cell = (v: Value) => (v === null ? '\\N' : `"${v.replaceAll('"', '""')}"`);
    const { fields } = this.spec;
    const text = [fields.map((f) => quote(f.key)).join(','), ...rows.map((r) => r.map(cell).join(','))].join('\n');
    const r = await rpc('importCsv', {
      id: this.connId, schema: SCHEMA, table: this.table, create: !this.started, text,
      options: { delimiter: ',', header: true, emptyIsNull: false, trim: false, nullText: '\\N' },
      columns: fields.map((f, i) => ({ source: i, target: f.key, sqlType: SQL_TYPE[f.type] })),
    });
    this.started = true;
    if (r.error) throw new Error(r.error.message);
    if (r.rows !== rows.length) throw new Error(tr(`Entraram ${r.rows} de ${rows.length} linhas.`, `${r.rows} of ${rows.length} rows went in.`));
  }
  async drop() {
    if (this.started) await runAll(this.connId, `DROP TABLE IF EXISTS ${quote(this.table)}`);
    this.started = false;
  }
}

async function runAll(connId: string, sql: string) {
  const session = `sonda:sheets:${crypto.randomUUID()}`;
  try {
    const { results } = await rpc('query', { id: connId, session, sql, mode: 'all', schema: null, limit: 1 });
    const bad = results.find((r) => r.error);
    if (bad?.error) throw new Error(bad.error.message);
  } catch (e) {
    if (sql.startsWith('BEGIN')) await rpc('query', { id: connId, session, sql: 'ROLLBACK', mode: 'exact', schema: null, limit: 1 }).catch(() => {});
    throw e;
  } finally {
    void rpc('closeSession', { id: connId, session }).catch(() => {});
  }
}

class Sheets {
  list = $state<Sheet[]>(store('sonda.sheets', []));
  /** The connection of the tables, once it was needed. */
  connId = $state<string | null>(null);

  /** The person has Claude working: without it none of this appears. */
  get active() {
    return !!assistant.status?.found && !assistant.status.problem;
  }

  /** The table read by a file of the same format, if there is one. */
  known(signature: string | null) {
    return signature === null ? null : (this.list.find((s) => s.signature === signature) ?? null);
  }
  get(table: string) {
    return this.list.find((s) => s.table === table) ?? null;
  }

  async connection() {
    const c = await rpc('sheetsConnection', { project: projects.current });
    if (!connections.get(c.id)) connections.all.push(c);
    this.connId = c.id;
    if (!(await connections.ensureConnected(c.id))) throw new Error(tr('Não deu para abrir os seus arquivos.', "Couldn't open your files."));
    return c;
  }
  async tables() {
    const c = await this.connection();
    const all = (await rpc('objects', { id: c.id, schema: SCHEMA })).filter((o) => o.kind === 'table').map((o) => o.name);
    // What a closed app left waiting. Another window may still be reading a recent one.
    const old = all.filter((n) => n.startsWith(STAGE) && Number(n.slice(STAGE.length).split('_')[0]) < Date.now() - 86_400_000);
    if (old.length) void runAll(c.id, old.map((n) => `DROP TABLE IF EXISTS ${quote(n)}`).join(';\n')).catch(() => {});
    return all.filter((n) => !n.startsWith(STAGE));
  }
  /** Where the rows of a reading go. Opens the connection before. */
  async stages(): Promise<(spec: Spec) => Sink> {
    const { id } = await this.connection();
    return (spec) => new Stage(id, spec);
  }

  /** The rows that waited become the table, with the fields the person kept. Only then the old one goes. */
  async keep(e: Extracted, fields: Field[], table: string, from: { file: string; signature: string | null }) {
    const c = await this.connection();
    const stage = quote((e.sink as Stage).table);
    const making = quote(`${table}__new`);
    await runAll(
      c.id,
      [
        'BEGIN',
        `DROP TABLE IF EXISTS ${making}`,
        `CREATE TABLE ${making} (${fields.map((f) => `${quote(f.name)} ${SQL_TYPE[f.type]}`).join(', ')})`,
        `INSERT INTO ${making} SELECT ${fields.map((f) => quote(f.key)).join(', ')} FROM ${stage}`,
        `DROP TABLE IF EXISTS ${quote(table)}`,
        `ALTER TABLE ${making} RENAME TO ${quote(table)}`,
        `DROP TABLE ${stage}`,
        'COMMIT',
      ].join(';\n'),
    );
    const spec = $state.snapshot({ ...e.spec, table, fields }) as Spec;
    this.list = [{ table, file: from.file, at: Date.now(), rows: e.count, signature: from.signature, spec, code: e.code }, ...this.list.filter((s) => s.table !== table)];
    persist('sonda.sheets', this.list);
    await catalog.loadObjects(c.id, SCHEMA, true);
    await catalog.tableDetails(c.id, SCHEMA, table, true).catch(() => {});
    // The connections that join this one read the tables when they open.
    for (const j of connections.all) if (connections.servers[j.id] && j.jdbc?.sources?.some((s) => s.connectionId === c.id)) await connections.disconnect(j.id).catch(() => {});
    return { connId: c.id, schema: SCHEMA, table };
  }
}
export const sheets = new Sheets();
