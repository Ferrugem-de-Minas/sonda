/** Backups by the database's own programs. They go on when their screen is closed. */
import { rpc } from '../api';
import type { NativeProgress } from '../api/generated/NativeProgress';
import { tr } from '../lib/i18n';
import { app, formatBytes } from './app.svelte';

export interface NativeRun {
  jobId: string;
  connId: string;
  kind: 'backup' | 'restore';
  path: string;
  progress: NativeProgress | null;
}

class NativeBackups {
  runs = $state<Record<string, NativeRun>>({});

  /** Follows a job to its end. */
  async follow(run: Omit<NativeRun, 'progress'>): Promise<NativeProgress> {
    this.runs[run.connId] = { ...run, progress: null };
    for (let wait = 200; ; wait = Math.min(1000, wait + 100)) {
      const p = await rpc('nativeProgress', { jobId: run.jobId });
      const now = this.runs[run.connId];
      if (now?.jobId === run.jobId) now.progress = p;
      if (p.state !== 'running') {
        if (p.state === 'done') {
          app.notify(run.kind === 'backup' ? tr(`Backup salvo: ${formatBytes(p.bytes)}.`, `Backup saved: ${formatBytes(p.bytes)}.`) : tr('Backup carregado.', 'Backup loaded.'), 'ok');
          if (run.kind === 'restore') await this.reload(run.connId);
        }
        return p;
      }
      await new Promise((ok) => setTimeout(ok, wait));
    }
  }

  /** What was loaded shows up in the tree. */
  private async reload(id: string) {
    if (!app.servers[id]) return;
    await app.loadSchemas(id);
    for (const k of Object.keys(app.objects)) if (k.startsWith(`${id}|`)) void app.loadObjects(id, k.slice(id.length + 1));
  }

  cancel(connId: string) {
    const run = this.runs[connId];
    if (run) void rpc('nativeCancel', { jobId: run.jobId }).catch(() => {});
  }
}
export const nativeBackups = new NativeBackups();

/** The line that tells what went wrong, among the last ones of the program. */
export const reason = (log: string[]) => [...log].reverse().find((l) => /error|fatal|denied|unknown/i.test(l)) ?? log.at(-1) ?? '';
