/** The saved connections and the open ones. */
import { traits } from '../lib/traits';
import { rpc } from '../api';
import type { ConnectionConfig, SavedConnection, ServerInfo } from '../api/types';
import { tr } from '../lib/i18n';
import { catalog } from './catalog.svelte';
import { drivers } from './drivers.svelte';
import { library } from './library.svelte';
import { projects } from './projects.svelte';
import { ui } from './ui.svelte';
import { workspace } from './workspace.svelte';

class Connections {
  all = $state<SavedConnection[]>([]);
  servers = $state<Record<string, ServerInfo>>({});
  connecting = $state<Record<string, boolean>>({});
  connectErrors = $state<Record<string, string>>({});
  activeId = $state<string | null>(null);

  get(id: string | null | undefined) {
    return this.all.find((c) => c.id === id) ?? null;
  }

  async load() {
    this.all = await rpc('listConnections');
    // Their names and colors come from the list of drivers.
    if (this.all.some((c) => c.jdbc)) void drivers.load().catch(() => {});
    void library.loadFavorites();
  }

  /** Changes where a connection is kept. Not through saveConnection: an open one stays open. */
  async patch(c: SavedConnection, patch: { folder?: string; project?: string }) {
    // The secrets stay where they are: an empty one means "keep it".
    const { hasPassword: _, hasSshSecret: __, hasProxySecret: ___, ...cfg } = $state.snapshot(this.get(c.id) ?? c) as SavedConnection;
    const saved = await rpc('saveConnection', { ...cfg, ...patch });
    const i = this.all.findIndex((x) => x.id === saved.id);
    if (i >= 0) this.all[i] = saved;
  }

  async save(cfg: ConnectionConfig) {
    const saved = await rpc('saveConnection', cfg);
    const i = this.all.findIndex((c) => c.id === saved.id);
    if (i >= 0) this.all[i] = saved;
    else this.all.push(saved);
    if (this.servers[saved.id]) await this.connect(saved.id);
    return saved;
  }

  async remove(id: string) {
    await rpc('deleteConnection', { id });
    this.all = this.all.filter((c) => c.id !== id);
    delete this.servers[id];
    workspace.tabs = workspace.tabs.filter((t) => t.connId !== id);
    if (workspace.activeTab === null) workspace.activeTabId = projects.shownTabs.at(-1)?.id ?? null;
  }

  needsPassword(id: string) {
    const c = this.get(id);
    // A file, or databases joined together, have no user: there is nothing to ask.
    return !!c && !traits(c.driver).file && !(c.jdbc && !c.user) && !c.noPassword && !c.hasPassword && !c.savePassword;
  }

  /** Whether a change here reaches a production database, itself or one it joins. */
  isProduction(id: string): boolean {
    const c = this.get(id);
    if (!c || c.readOnly) return false;
    return c.environment === 'production' || !!c.jdbc?.sources?.some((s) => s.writable && this.get(s.connectionId)?.environment === 'production' && !this.get(s.connectionId)?.readOnly);
  }

  /** Once a minute, for the connections that asked for it. */
  keepAlive() {
    for (const c of this.all) if (c.keepAlive && this.servers[c.id]) void rpc('keepAlive', { id: c.id }).catch(() => {});
  }

  /** The ones being opened, so that a double click doesn't open one twice and close the first. */
  private readonly opening = new Map<string, Promise<boolean>>();

  connect(id: string, password?: string): Promise<boolean> {
    const going = this.opening.get(id) ?? this.open(id, password).finally(() => this.opening.delete(id));
    this.opening.set(id, going);
    return going;
  }

  private async open(id: string, password?: string) {
    this.connecting[id] = true;
    delete this.connectErrors[id];
    try {
      const info = await rpc('connect', { id, password: password ?? null });
      this.servers[id] = info;
      this.activeId = id;
      catalog.expanded[`c:${id}`] = true;
      await catalog.loadSchemas(id);
      return true;
    } catch (e) {
      this.connectErrors[id] = String((e as Error).message ?? e);
      ui.notify(this.connectErrors[id], 'error');
      return false;
    } finally {
      this.connecting[id] = false;
    }
  }

  async disconnect(id: string) {
    await rpc('disconnect', { id });
    delete this.servers[id];
    delete catalog.schemas[id];
    for (const k of Object.keys(catalog.objects)) if (k.startsWith(id + '|')) delete catalog.objects[k];
    catalog.expanded[`c:${id}`] = false;
  }

  /** In production, shows the SQL that changes something and waits for a yes. */
  async mayChange(connId: string, sql: string): Promise<boolean> {
    const c = this.get(connId);
    if (!c || !this.isProduction(connId)) return true;
    if (await rpc('onlyReads', { sql, dialect: c.driver })) return true;
    const wiped = await rpc('wipes', { sql, dialect: c.driver });
    return new Promise((resolve) => {
      ui.confirm({
        title: tr(`Alterar ${c.name}?`, `Change ${c.name}?`),
        body: c.environment === 'production' ? tr('Esta conexão está marcada como produção.', 'This connection is marked as production.') : tr('Ela junta um banco de produção em que se pode gravar.', 'It joins a production database that can be written to.'),
        input: ui.typeToConfirm(connId, wiped),
        sql: sql.trim(),
        buttons: [{ label: tr('Rodar em produção', 'Run in production'), tone: 'danger', action: () => resolve(true) }],
        cancel: () => resolve(false),
      });
    });
  }

  async ensureConnected(id: string) {
    if (this.servers[id]) return true;
    if (this.needsPassword(id)) {
      ui.dialog = { kind: 'password', connId: id };
      return false;
    }
    return this.connect(id);
  }
}

export const connections = new Connections();
