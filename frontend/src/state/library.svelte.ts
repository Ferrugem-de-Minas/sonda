/** Scripts and favourites. */
import { rpc } from '../api';
import type { Favorite } from '../api/generated/Favorite';
import type { ScriptInfo } from '../api/generated/ScriptInfo';
import type { SavedConnection } from '../api/types';
import { tr } from '../lib/i18n';
import { catalog } from './catalog.svelte';
import { connections } from './connections.svelte';
import { projects } from './projects.svelte';
import { persist, store } from './storage';
import type { SqlTab } from './types';
import { ui } from './ui.svelte';
import { workspace } from './workspace.svelte';

class Library {
  scripts = $state<ScriptInfo[]>([]);

  /** Tables and other objects pinned to the top of the tree. */
  favorites = $state<Favorite[]>([]);

  /** The last objects opened, newest first. */
  recent = $state<Favorite[]>(store('sonda.recent', []));

  async loadScripts() {
    try {
      this.scripts = await rpc('listScripts');
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async loadFavorites() {
    try {
      this.favorites = await rpc('listFavorites');
    } catch {
      /* the list just stays empty */
    }
  }

  isFavorite(connId: string, schema: string, name: string) {
    return this.favorites.some((f) => f.connId === connId && f.schema === schema && f.name === name);
  }

  async toggleFavorite(connId: string, schema: string, name: string, kind: string) {
    const on = !this.isFavorite(connId, schema, name);
    try {
      this.favorites = await rpc('setFavorite', { favorite: { connId, schema, name, kind }, on });
      ui.notify(on ? tr(`${name} fixada no alto da árvore`, `${name} pinned to the top of the tree`) : tr(`${name} não está mais fixada`, `${name} is no longer pinned`), 'ok');
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  noteOpened(f: Favorite) {
    const same = (x: Favorite) => x.connId === f.connId && x.schema === f.schema && x.name === f.name;
    let left = 12;
    // The last ones of each connection.
    this.recent = [f, ...this.recent.filter((x) => !same(x))].filter((x) => x.connId !== f.connId || left-- > 0);
    persist('sonda.recent', this.recent);
  }

  /** The last tables opened in a connection that still exist and aren't pinned. */
  recentOf(connId: string) {
    const there = (f: Favorite) => {
      const l = catalog.objects[`${connId}|${f.schema}`];
      return !Array.isArray(l) || l.some((o) => o.name === f.name);
    };
    return this.recent.filter((f) => f.connId === connId && !this.isFavorite(connId, f.schema, f.name) && there(f)).slice(0, 5);
  }
  private scriptTimers = new Map<string, ReturnType<typeof setTimeout>>();
  private scriptQueue = new Map<string, Promise<void>>();

  /** Every edit of a SQL tab lands here; the script is written shortly after typing stops. */
  scriptEdited(tab: SqlTab) {
    if (tab.filePath) return;
    clearTimeout(this.scriptTimers.get(tab.id));
    this.scriptTimers.set(tab.id, setTimeout(() => void this.flushScript(tab), 600));
  }

  /** Writes the tab's text to its script, creating the script on the first text. */
  flushScript(tab: SqlTab): Promise<void> {
    clearTimeout(this.scriptTimers.get(tab.id));
    this.scriptTimers.delete(tab.id);
    const run = async () => {
      if (tab.filePath || tab.sql === tab.savedText) return;
      if (!tab.scriptPath) {
        if (!tab.sql.trim()) return;
        const created = await rpc('createScript', { id: tab.connId });
        tab.scriptPath = created.path;
        tab.title = created.name;
      }
      const text = tab.sql;
      const info = await rpc('saveScript', { path: tab.scriptPath, text, connId: tab.connId });
      tab.savedText = text;
      this.upsertScript(info);
      this.rememberOpenScripts();
    };
    const next = (this.scriptQueue.get(tab.id) ?? Promise.resolve()).then(run).catch((e) => {
      ui.notify(tr(`Não deu para salvar o script: ${String((e as Error).message ?? e)}`, `Couldn't save the script: ${String((e as Error).message ?? e)}`), 'error');
    });
    this.scriptQueue.set(tab.id, next);
    return next;
  }

  private upsertScript(info: ScriptInfo) {
    const i = this.scripts.findIndex((x) => x.path === info.path);
    if (i >= 0) this.scripts[i] = info;
    else this.scripts.unshift(info);
  }

  /** A script closed empty is thrown away; anything else is written now. */
  scriptClosed(t: SqlTab) {
    if (!t.scriptPath || t.sql.trim()) return void this.flushScript(t);
    clearTimeout(this.scriptTimers.get(t.id));
    this.scriptTimers.delete(t.id);
    const path = t.scriptPath;
    t.scriptPath = null;
    void (this.scriptQueue.get(t.id) ?? Promise.resolve()).then(async () => {
      await rpc('deleteScript', { path }).catch(() => {});
      this.scripts = this.scripts.filter((x) => x.path !== path);
    });
  }

  rememberOpenScripts() {
    const open = workspace.tabs.filter((t): t is SqlTab => t.kind === 'sql' && !!t.scriptPath).map((t) => t.scriptPath!);
    persist('sonda.openScripts', open);
  }

  /** Opens a saved script, or shows the tab that already has it. */
  async openScript(info: ScriptInfo, activate = true) {
    const open = workspace.tabs.find((t) => t.kind === 'sql' && t.scriptPath === info.path);
    if (open) {
      if (activate) workspace.activeTabId = open.id;
      return open as SqlTab;
    }
    try {
      const text = await rpc('readScript', { path: info.path });
      const connId = info.connId && connections.get(info.connId) ? info.connId : (connections.activeId ?? projects.mine[0]?.id ?? null);
      const before = workspace.activeTabId;
      const tab = workspace.newSqlTab(connId, text);
      if (!tab) return;
      const live = workspace.tabs.find((t) => t.id === tab.id) as SqlTab;
      live.scriptPath = info.path;
      live.savedText = text;
      live.title = info.name;
      if (!activate) workspace.activeTabId = before;
      this.rememberOpenScripts();
      return live;
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  /** Reopens the scripts that were open when the app last closed. */
  async restoreScripts() {
    const paths = store<string[]>('sonda.openScripts', []);
    if (!paths.length) return;
    await this.loadScripts();
    for (const p of paths) {
      const info = this.scripts.find((x) => x.path === p);
      if (info) await this.openScript(info, false);
    }
    if (!workspace.activeTabId) workspace.activeTabId = workspace.tabs[0]?.id ?? null;
  }

  async renameScript(info: ScriptInfo, to: string) {
    try {
      const r = await rpc('renameScript', { from: info.path, to });
      this.scripts = this.scripts.map((x) => (x.path === info.path ? r : x));
      for (const t of workspace.tabs) if (t.kind === 'sql' && t.scriptPath === info.path) { t.scriptPath = r.path; t.title = r.name; }
      this.rememberOpenScripts();
      return r;
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async deleteScript(info: ScriptInfo) {
    try {
      await rpc('deleteScript', { path: info.path });
      this.scripts = this.scripts.filter((x) => x.path !== info.path);
      for (const t of workspace.tabs) if (t.kind === 'sql' && t.scriptPath === info.path) { t.scriptPath = null; t.savedText = ''; }
      this.rememberOpenScripts();
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async setScriptMeta(info: ScriptInfo, meta: { favorite?: boolean; connId?: string }) {
    try {
      this.upsertScript(await rpc('setScriptMeta', { path: info.path, ...meta }));
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async setFolder(c: SavedConnection, folder: string) {
    const clean = folder.split('/').map((x) => x.trim()).filter(Boolean).join('/');
    try {
      await connections.patch(c, { folder: clean });
      if (clean) catalog.expanded[`d:${clean}`] = true;
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async openFile(tab?: SqlTab) {
    const { openSqlFile } = await import('../api');
    try {
      const f = await openSqlFile();
      if (!f) return;
      const target = tab && !tab.sql.trim() ? tab : workspace.newSqlTab();
      if (!target) return;
      const live = workspace.tabs.find((t) => t.id === target.id) as SqlTab;
      live.sql = f.text;
      live.title = f.name;
      live.filePath = f.path;
      live.dirty = false;
      return live;
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async saveFile(tab: SqlTab, saveAs = false) {
    const { saveSqlFile } = await import('../api');
    try {
      const name = /\.sql$/i.test(tab.title) ? tab.title : `${tab.title.replace(/\s+/g, '-').toLowerCase()}.sql`;
      const r = await saveSqlFile(tab.sql, saveAs ? null : tab.filePath, name);
      if (!r) return false;
      tab.filePath = r.path;
      tab.title = r.name;
      tab.dirty = false;
      ui.notify(r.path ? tr(`Salvo em ${r.path}`, `Saved to ${r.path}`) : tr(`${r.name} baixado`, `${r.name} downloaded`), 'ok');
      return true;
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
      return false;
    }
  }
}

export const library = new Library();
