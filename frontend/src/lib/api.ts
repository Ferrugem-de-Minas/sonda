import type { RpcMethods } from './types';
import type { ExportFormat } from './generated/ExportFormat';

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
  { id: 'csv', label: 'CSV', ext: 'csv', note: 'Planilhas' },
  { id: 'tsv', label: 'TSV', ext: 'tsv', note: 'Separado por tabulação' },
  { id: 'json', label: 'JSON', ext: 'json', note: 'Lista de objetos' },
  { id: 'sql', label: 'SQL INSERT', ext: 'sql', note: 'Um INSERT por linha' },
  { id: 'markdown', label: 'Markdown', ext: 'md', note: 'Tabela para documentos' },
];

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
export async function exportResult(req: ExportRequest, baseName = 'resultado'): Promise<string> {
  const f = FORMATS.find((x) => x.id === req.format) ?? FORMATS[0];
  const fileName = `${baseName}.${f.ext}`;
  if (isDemo) {
    return `No protótipo a exportação fica desligada. No app ela salva o resultado completo em ${f.label}.`;
  }
  if (isTauri) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const { invoke } = await import('@tauri-apps/api/core');
    const path = await save({ defaultPath: fileName, filters: [{ name: f.label, extensions: [f.ext] }] });
    if (!path) return '';
    const n = await invoke<number>('export_file', { req, path });
    return `${n.toLocaleString('pt-BR')} ${n === 1 ? 'linha salva' : 'linhas salvas'} em ${path}`;
  }
  const r = await fetch('./api/export', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify(req),
  });
  if (!r.ok) throw new Error(await r.text());
  download(await r.blob(), fileName);
  return `Arquivo ${f.label} baixado`;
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
