import type { ResultSet, RpcMethods } from './types';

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

function csvCell(v: unknown): string {
  if (v === null || v === undefined) return '';
  const s = String(v);
  return /[",\n\r]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s;
}

export function toCsv(rs: ResultSet): string {
  const lines = [rs.columns.map((c) => csvCell(c.name)).join(',')];
  for (const r of rs.rows) lines.push(r.map(csvCell).join(','));
  return lines.join('\n') + '\n';
}

/**
 * Exports the complete result of `sql` (not only the rows on screen) to CSV.
 * Returns a short message for the status line.
 */
export async function exportCsv(id: string, sql: string, fallback: ResultSet | null, fileName = 'resultado.csv', schema?: string): Promise<string> {
  if (isDemo) {
    return 'No protótipo a exportação fica desligada. No app ela salva o resultado completo em CSV.';
  }
  if (isTauri) {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const { invoke } = await import('@tauri-apps/api/core');
    const path = await save({ defaultPath: fileName, filters: [{ name: 'CSV', extensions: ['csv'] }] });
    if (!path) return '';
    const n = await invoke<number>('export_csv', { id, sql, schema: schema ?? null, path });
    return `${n.toLocaleString('pt-BR')} linhas salvas em ${path}`;
  }
  const r = await fetch('./api/export', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ id, sql, schema }),
  });
  if (!r.ok) throw new Error(await r.text());
  const blob = await r.blob();
  const a = document.createElement('a');
  a.href = URL.createObjectURL(blob);
  a.download = fileName;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 2000);
  void fallback;
  return 'Arquivo CSV baixado';
}
