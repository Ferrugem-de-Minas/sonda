/** The versions of the saved scripts. */
import { rpc } from '../api';
import type { GitStatus } from '../api/generated/GitStatus';
import type { GitPrefer } from '../api/generated/GitPrefer';
import type { GitSync } from '../api/generated/GitSync';
import { library } from './library.svelte';
import { workspace } from './workspace.svelte';

class Git {
  /** By project; '' is the whole folder of scripts. */
  status = $state<Record<string, GitStatus | undefined>>({});

  /** What was typed a moment ago is in the files before Git looks at them. */
  private async settle() {
    for (const t of workspace.tabs) if (t.kind === 'sql' && !t.filePath) await library.flushScript(t);
  }
  async refresh(project: string): Promise<GitStatus> {
    await this.settle();
    return (this.status[project] = await rpc('gitStatus', { project }));
  }

  /** The files changed under the open editors: they show what is there now. */
  private async reread() {
    await library.loadScripts();
    for (const t of workspace.tabs) {
      if (t.kind !== 'sql' || !t.scriptPath) continue;
      const text = await rpc('readScript', { path: t.scriptPath }).catch(() => null);
      // A script that is gone stays open, and is saved again when it is edited.
      if (text === null) [t.scriptPath, t.savedText] = [null, ''];
      else if (t.sql === t.savedText && text !== t.sql) [t.sql, t.savedText] = [text, text];
    }
  }

  async start(project: string, url: string | null) {
    await this.settle();
    await rpc('gitStart', { project, url });
    await this.reread();
    return this.refresh(project);
  }
  async commit(project: string, message: string, paths: string[]) {
    await this.settle();
    // Git knows a renamed file by its two names.
    const files = this.status[project]?.files ?? [];
    await rpc('gitCommit', { project, message, paths: paths.flatMap((p) => [p, files.find((f) => f.path === p)?.oldPath ?? []].flat()) });
    return this.refresh(project);
  }
  async discard(project: string, paths: string[]) {
    await this.settle();
    await rpc('gitDiscard', { project, paths });
    await this.reread();
    return this.refresh(project);
  }
  /** On a conflict nothing changes and the names of the files come back. */
  async sync(project: string, what: GitSync, prefer: GitPrefer | null = null): Promise<string[] | null> {
    await this.settle();
    try {
      await rpc('gitSync', { project, what, prefer });
    } catch (e) {
      const files = /^conflict: (.+)$/s.exec(String((e as Error).message ?? e));
      if (!files) throw e;
      return files[1].split(', ');
    }
    if (what === 'pull') await this.reread();
    await this.refresh(project);
    return null;
  }
  async setup(project: string, set: { remote?: string; authorName?: string; authorEmail?: string }) {
    await rpc('gitSetup', { project, remote: set.remote ?? null, authorName: set.authorName ?? null, authorEmail: set.authorEmail ?? null });
    return this.refresh(project);
  }
  async switch(project: string, name: string, create: boolean) {
    await this.settle();
    await rpc('gitSwitch', { project, name, create });
    await this.reread();
    return this.refresh(project);
  }
}
export const git = new Git();

/** A file of the repository, as the scripts panel knows it. */
export const scriptOf = (s: GitStatus, path: string) => library.scripts.find((x) => x.path === (s.folder ? `${s.folder}/${path}` : path));
