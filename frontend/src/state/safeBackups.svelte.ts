/** Tested backups and restores. They go on when their screen is closed. */
import { rpc } from '../api';
import type { SafeProgress } from '../api/generated/SafeProgress';
import { tr } from '../lib/i18n';
import { catalog } from './catalog.svelte';
import { connections } from './connections.svelte';
import { prefs } from './prefs.svelte';
import { ui } from './ui.svelte';

export interface SafeRun {
  jobId: string;
  connId: string;
  kind: 'backup' | 'restore';
  path: string;
  progress: SafeProgress | null;
}

const two = (n: number) => String(n).padStart(2, '0');
export const stamp = (d = new Date()) => `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}-${two(d.getHours())}${two(d.getMinutes())}${two(d.getSeconds())}`;
/** A file name that every system accepts. */
export const fileName = (...parts: string[]) => parts.map((p) => p.replace(/[^\p{L}\p{N}_-]+/gu, '-').replace(/^-+|-+$/g, '')).filter(Boolean).join('-');

class SafeBackups {
  /** The last one of each connection. */
  runs = $state<Record<string, SafeRun>>({});

  tools = () => prefs.settings.toolsFolder || null;

  async backup(connId: string, path: string, database: string | null, test: boolean) {
    const { jobId } = await rpc('safeBackup', { id: connId, path, database, test, tools: this.tools() });
    return this.follow({ jobId, connId, kind: 'backup', path });
  }

  async restore(connId: string, path: string, database: string, withoutOwners: boolean, skipExtensions: string[]) {
    const { jobId } = await rpc('safeRestore', { id: connId, path, database, withoutOwners, skipExtensions, tools: this.tools() });
    return this.follow({ jobId, connId, kind: 'restore', path });
  }

  /** Follows a job to its end. */
  private async follow(run: Omit<SafeRun, 'progress'>): Promise<SafeProgress> {
    this.runs[run.connId] = { ...run, progress: null };
    for (let wait = 150; ; wait = Math.min(1000, wait + 100)) {
      const p = await rpc('safeProgress', { jobId: run.jobId });
      const now = this.runs[run.connId];
      if (now?.jobId === run.jobId) now.progress = p;
      if (p.state !== 'running') {
        const name = connections.get(run.connId)?.name ?? '';
        if (run.kind === 'backup' && p.state === 'done') {
          const t = p.backup?.test;
          if (t && !t.ok) ui.notify(tr(`O backup de ${name} foi salvo, mas o teste falhou.`, `The backup of ${name} was saved, but the test failed.`), 'error');
          else ui.notify(t ? tr(`Backup de ${name} salvo e testado.`, `Backup of ${name} saved and tested.`) : tr(`Backup de ${name} salvo.`, `Backup of ${name} saved.`), 'ok');
        } else if (p.state === 'done') ui.notify(tr(`Backup restaurado em ${p.restored?.database.split(/[\\/]/).pop()}.`, `Backup restored to ${p.restored?.database.split(/[\\/]/).pop()}.`), p.problem ? 'error' : 'ok');
        else if (p.state === 'failed') ui.notify(p.problem?.title ?? '', 'error');
        return p;
      }
      await new Promise((ok) => setTimeout(ok, wait));
    }
  }

  cancel(connId: string) {
    const run = this.runs[connId];
    if (run) void rpc('safeCancel', { jobId: run.jobId }).catch(() => {});
  }

  /** A saved connection to what was restored. */
  async connect(connId: string, database: string) {
    const made = await rpc('safeOpen', { id: connId, database });
    connections.all.push(made);
    connections.activeId = made.id;
    if (await connections.ensureConnected(made.id)) catalog.expanded[`c:${made.id}`] = true;
    return made;
  }

  /** The restored database takes the place of the one in use, which stays with the name returned. */
  async swap(connId: string, database: string) {
    const current = connections.get(connId)?.database || 'postgres';
    const old = `${current.slice(0, 40)}_${tr('antes', 'before')}_${stamp().replace(/-/g, '')}`;
    try {
      await rpc('safeSwap', { id: connId, database, old });
    } finally {
      delete connections.servers[connId];
      await connections.connect(connId);
    }
    return old;
  }
}
export const safeBackups = new SafeBackups();
