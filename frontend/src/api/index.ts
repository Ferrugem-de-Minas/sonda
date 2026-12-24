import { locale, tr } from '../lib/i18n';
import type { RpcMethods } from './types';
import type { ExportFormat } from './generated/ExportFormat';
import type { DumpOptions } from './generated/DumpOptions';
import type { DumpSummary } from './generated/DumpSummary';

export const isDemo = import.meta.env.MODE === 'demo';
export const isTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

type Method = keyof RpcMethods;
type Params<M extends Method> = RpcMethods[M]['params'];
type Result<M extends Method> = RpcMethods[M]['result'];

/**
 * One entry point for every backend call: Tauri command, web server or demo.
 * Method names, parameters and results are the ones the Rust side declares
 * (generated/rpc.ts), so a mismatch fails the type check.
 */
export async function rpc<M extends Method>(
  method: M,
  ...args: [keyof Params<M>] extends [symbol] ? [params?: Params<M>] : [params: Params<M>]
): Promise<Result<M>> {
  const params = (args[0] ?? {}) as Record<string, unknown>;
  type T = Result<M>;
  if (isDemo) {
    const { demoRpc } = await import('./demo');
    return (await demoRpc(method, params)) as T;
  }
  if (isTauri) {
    const { invoke } = await import('@tauri-apps/api/core');
    return (await invoke('rpc', { method, params })) as T;
  }
  const r = await fetch(`./api/rpc/${method}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(params),
  });
  const j = await r.json();
  if (!j.ok) throw new Error(j.error);
  return j.result as T;
}

export const FORMATS: { id: ExportFormat; label: string; ext: string; note: string }[] = [
  { id: 'csv', label: 'CSV', ext: 'csv', note: tr('Planilhas', 'Spreadsheets') },
  { id: 'tsv', label: 'TSV', ext: 'tsv', note: tr('Separado por tabulação', 'Tab-separated') },
  { id: 'json', label: 'JSON', ext: 'json', note: tr('Lista de objetos', 'List of objects') },
  { id: 'sql', label: 'SQL INSERT', ext: 'sql', note: tr('Um INSERT por linha', 'One INSERT per row') },
  { id: 'markdown', label: 'Markdown', ext: 'md', note: tr('Tabela para documentos', 'Table for documents') },
  { id: 'xlsx', label: 'Excel', ext: 'xlsx', note: tr('Planilha com números e cabeçalho fixo', 'Spreadsheet with numbers and a fixed header') },
  { id: 'html', label: 'HTML', ext: 'html', note: tr('Página com a tabela', 'Page with the table') },
  { id: 'xml', label: 'XML', ext: 'xml', note: tr('Um elemento por linha', 'One element per row') },
  { id: 'parquet', label: 'Parquet', ext: 'parquet', note: tr('Colunar, para análise de dados', 'Columnar, for data analysis') },
];

/** Asks for a folder in the desktop app; null when cancelled or in the browser. */
export async function pickFolder(): Promise<string | null> {
  if (!isTauri) return null;
  const { open } = await import('@tauri-apps/plugin-dialog');
  const path = await open({ directory: true, multiple: false });
  return typeof path === 'string' ? path : null;
}

/** Asks for one file; null when cancelled. Works in the browser and in the desktop window. */
export function pickFile(accept: string): Promise<File | null> {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = accept;
    input.onchange = () => resolve(input.files?.[0] ?? null);
    input.oncancel = () => resolve(null);
    input.click();
  });
}

/** Text of a file: UTF-8 when it reads as UTF-8, else Windows-1252 (Excel on Windows). */
export function decodeText(bytes: ArrayBuffer, encoding: 'auto' | 'utf-8' | 'windows-1252' = 'auto'): { text: string; encoding: 'utf-8' | 'windows-1252' } {
  if (encoding !== 'windows-1252') {
    try {
      return { text: new TextDecoder('utf-8', { fatal: encoding === 'auto' }).decode(bytes), encoding: 'utf-8' };
    } catch {
      /* not UTF-8 */
    }
  }
  return { text: new TextDecoder('windows-1252').decode(bytes), encoding: 'windows-1252' };
}

export interface ExportRequest {
  id: string;
  sql: string;
  schema?: string | null;
  format: ExportFormat;
  /** INSERT target for the SQL format, already quoted. */
  table?: string | null;
}

function download(blob: Blob, name: string) {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
}

/**
 * Exports the complete result of `req.sql` (not only the rows on screen).
 * Returns a short message for the status line, or '' when cancelled.
 */
export async function exportResult(req: ExportRequest, baseName = tr('resultado', 'result')): Promise<string> {
  const f = FORMATS.find((x) => x.id === req.format) ?? FORMATS[0];
  const fileName = `${baseName}.${f.ext}`;
  if (isDemo) {
    return tr(`No protótipo a exportação fica desligada. No app ela salva o resultado completo em ${f.label}.`, `Exporting is turned off in the prototype. In the app it saves the complete result as ${f.label}.`);
  }
  if (isTauri) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const { invoke } = await import('@tauri-apps/api/core');
    const path = await save({ defaultPath: fileName, filters: [{ name: f.label, extensions: [f.ext] }] });
    if (!path) return '';
    const n = await invoke<number>('export_file', { req, path });
    return `${n.toLocaleString(locale)} ${n === 1 ? tr('linha salva', 'row saved') : tr('linhas salvas', 'rows saved')} em ${path}`;
  }
  const r = await fetch('./api/export', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(req),
  });
  if (!r.ok) throw new Error(await r.text());
  download(await r.blob(), fileName);
  return tr(`Arquivo ${f.label} baixado`, `${f.label} file downloaded`);
}

/** Exports to a named file; the ending chooses the format. In the browser it is a download. */
export async function exportTo(req: Omit<ExportRequest, 'format'>, path: string): Promise<string> {
  const ext = /\.(\w+)$/.exec(path)?.[1].toLowerCase();
  const f = FORMATS.find((x) => x.ext === ext);
  if (!f) throw new Error(tr(`O nome do arquivo precisa terminar em ${FORMATS.map((x) => `.${x.ext}`).join(', ')}.`, `The file name must end in ${FORMATS.map((x) => `.${x.ext}`).join(', ')}.`));
  if (!isTauri || isDemo) return exportResult({ ...req, format: f.id }, path.replace(/^.*[/\\]/, '').replace(/\.\w+$/, ''));
  const { invoke } = await import('@tauri-apps/api/core');
  const full = await fullPath(path);
  const n = await invoke<number>('export_file', { req: { ...req, format: f.id }, path: full });
  return `${n.toLocaleString(locale)} ${n === 1 ? tr('linha salva em', 'row saved to') : tr('linhas salvas em', 'rows saved to')} ${full}`;
}

/** `~` is the home folder, and a bare name goes to Downloads. */
async function fullPath(path: string): Promise<string> {
  const { homeDir, downloadDir, join } = await import('@tauri-apps/api/path');
  if (/^~[/\\]/.test(path)) return join(await homeDir(), path.slice(2));
  if (/^(\/|[A-Za-z]:[\\/])/.test(path)) return path;
  return join(await downloadDir(), path);
}

export async function readSqlFile(path: string): Promise<string> {
  if (!isTauri) throw new Error(tr('No navegador, @include só lê scripts salvos.', 'In the browser, @include only reads saved scripts.'));
  const { invoke } = await import('@tauri-apps/api/core');
  return invoke<string>('read_text_file', { path: await fullPath(path) });
}

/** Asks for a .sql file and returns its name and text, or null when cancelled. */
export async function openSqlFile(): Promise<{ path: string | null; name: string; text: string } | null> {
  if (isTauri) {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const { invoke } = await import('@tauri-apps/api/core');
    const path = await open({ multiple: false, filters: [{ name: 'SQL', extensions: ['sql', 'txt'] }] });
    if (!path || Array.isArray(path)) return null;
    const text = await invoke<string>('read_text_file', { path });
    return { path, name: path.split(/[\\/]/).pop() ?? path, text };
  }
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = '.sql,.txt,text/plain';
    input.onchange = async () => {
      const file = input.files?.[0];
      if (!file) return resolve(null);
      resolve({ path: null, name: file.name, text: await file.text() });
    };
    input.oncancel = () => resolve(null);
    input.click();
  });
}

/**
 * Saves editor text. With a known path (desktop) it writes in place; otherwise
 * it asks where, or downloads the file on the web. Returns the path, the file
 * name (web), or null when cancelled.
 */
export async function saveSqlFile(text: string, path: string | null, suggested: string): Promise<{ path: string | null; name: string } | null> {
  if (isTauri) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const { invoke } = await import('@tauri-apps/api/core');
    const target = path ?? (await save({ defaultPath: suggested, filters: [{ name: 'SQL', extensions: ['sql'] }] }));
    if (!target) return null;
    await invoke('write_text_file', { path: target, text });
    return { path: target, name: target.split(/[\\/]/).pop() ?? target };
  }
  download(new Blob([text], { type: 'text/plain;charset=utf-8' }), suggested);
  return { path: null, name: suggested };
}

/** Saves a file made in the page: text, or a picture as a `data:` URL. Returns where, or null when cancelled. */
export async function saveMadeFile(content: { text: string } | { dataUrl: string }, suggested: string, label: string): Promise<string | null> {
  const ext = suggested.split('.').pop() ?? '';
  if (isTauri) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const { invoke } = await import('@tauri-apps/api/core');
    const path = await save({ defaultPath: suggested, filters: [{ name: label, extensions: [ext] }] });
    if (!path) return null;
    if ('text' in content) await invoke('write_text_file', { path, text: content.text });
    else await invoke('write_data_url', { path, url: content.dataUrl });
    return path;
  }
  const blob = 'text' in content ? new Blob([content.text], { type: ext === 'svg' ? 'image/svg+xml;charset=utf-8' : ext === 'html' ? 'text/html;charset=utf-8' : 'text/plain;charset=utf-8' }) : await (await fetch(content.dataUrl)).blob();
  download(blob, suggested);
  return suggested;
}

export interface DumpResult {
  /** Where it went: a path on the desktop, the file name on the web. */
  where: string;
  tables: number;
  rows: number;
  other: number;
  notes: string[];
}

/**
 * Saves a backup of a schema as one SQL script. Returns null when cancelled.
 * The rows stream to the file; nothing is held in the page.
 */
export async function dumpToFile(req: { id: string } & DumpOptions, fileName: string): Promise<DumpResult | null> {
  if (isDemo) {
    throw new Error(tr('No protótipo o backup fica desligado. No app ele salva o esquema inteiro num arquivo .sql.', 'Backup is turned off in the prototype. In the app it saves the whole schema to an .sql file.'));
  }
  if (isTauri) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const { invoke } = await import('@tauri-apps/api/core');
    const path = await save({ defaultPath: fileName, filters: [{ name: 'SQL', extensions: ['sql'] }] });
    if (!path) return null;
    const s = await invoke<DumpSummary>('dump_file', { req, path });
    return { where: path, ...s };
  }
  const r = await fetch('./api/dump', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(req),
  });
  if (!r.ok) throw new Error(await r.text());
  const num = (h: string) => Number(r.headers.get(h) ?? 0);
  const notes = r.headers.get('x-sonda-notes');
  const blob = await r.blob();
  download(blob, fileName);
  return {
    where: fileName,
    tables: num('x-sonda-tables'),
    rows: num('x-sonda-rows'),
    other: num('x-sonda-other'),
    notes: notes ? (JSON.parse(decodeURIComponent(notes)) as string[]) : [],
  };
}

/** Where the frame of a report starts: apart from the app, whose own pages don't run scripts from outside. */
export async function reportShell(): Promise<string | null> {
  if (isDemo) return null;
  if (!isTauri) return './report-shell';
  const { convertFileSrc } = await import('@tauri-apps/api/core');
  return convertFileSrc('shell', 'report');
}

/** Opens a page saved in the computer with the browser of the system. */
export async function openPage(path: string): Promise<void> {
  const { invoke } = await import('@tauri-apps/api/core');
  await invoke('open_page', { path });
}
