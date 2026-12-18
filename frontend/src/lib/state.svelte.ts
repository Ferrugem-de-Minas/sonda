import { rpc, exportCsv } from './api';
import type { ConnectionConfig, ObjectInfo, ResultSet, SchemaInfo, ServerInfo, TableDetails } from './types';

export interface SqlTab {
  id: string;
  kind: 'sql';
  title: string;
  connId: string;
  schema: string | null;
  sql: string;
  results: ResultSet[];
  activeResult: number;
  running: boolean;
  startedAt: number;
  lastMode: 'current' | 'all' | 'selection';
}

export interface TableTab {
  id: string;
  kind: 'table';
  title: string;
  connId: string;
  schema: string;
  name: string;
  objKind: string;
  view: 'data' | 'columns' | 'indexes' | 'constraints' | 'ddl';
  details: TableDetails | null;
  data: ResultSet | null;
  where: string;
  orderBy: string;
  loading: boolean;
  error: string | null;
}

export type Tab = SqlTab | TableTab;

export interface HistoryItem {
  sql: string;
  connId: string;
  at: number;
  ms: number;
  ok: boolean;
}

let seq = 0;
const uid = (p: string) => `${p}${Date.now().toString(36)}${(seq++).toString(36)}`;

function store<T>(key: string, fallback: T): T {
  try {
    const v = localStorage.getItem(key);
    return v ? (JSON.parse(v) as T) : fallback;
  } catch {
    return fallback;
  }
}
function persist(key: string, v: unknown) {
  try {
    localStorage.setItem(key, JSON.stringify(v));
  } catch {
    /* storage may be unavailable */
  }
}

export function quoteIdent(name: string, driver: string | undefined) {
  if (driver === 'mysql') return '`' + name.replace(/`/g, '``') + '`';
  // ClickHouse names are case-sensitive, so mixed case can stay bare.
  if (driver === 'clickhouse') return /^[A-Za-z_][A-Za-z0-9_]*$/.test(name) ? name : '`' + name.replace(/\\/g, '\\\\').replace(/`/g, '\\`') + '`';
  if (/^[a-z_][a-z0-9_]*$/.test(name)) return name;
  return '"' + name.replace(/"/g, '""') + '"';
}

class AppState {
  connections = $state<ConnectionConfig[]>([]);
  servers = $state<Record<string, ServerInfo>>({});
  connecting = $state<Record<string, boolean>>({});
  connectErrors = $state<Record<string, string>>({});
  schemas = $state<Record<string, SchemaInfo[]>>({});
  objects = $state<Record<string, ObjectInfo[] | 'loading' | { error: string }>>({});
  tableCache = $state<Record<string, TableDetails>>({});
  completion = $state<Record<string, Record<string, string[]>>>({});
  expanded = $state<Record<string, boolean>>({});
  showSystem = $state(false);
  filter = $state('');

  tabs = $state<Tab[]>([]);
  activeTabId = $state<string | null>(null);
  activeConnId = $state<string | null>(null);

  theme = $state<'dark' | 'light'>(store('sonda.theme', 'dark'));
  history = $state<HistoryItem[]>(store('sonda.history', []));
  toast = $state<{ text: string; tone: 'ok' | 'error' | 'info'; id: number } | null>(null);
  dialog = $state<{ kind: 'connection'; config: Partial<ConnectionConfig> | null } | { kind: 'password'; connId: string } | null>(null);
  rowLimit = $state<number>(store('sonda.rowLimit', 1000));

  get activeTab(): Tab | null {
    return this.tabs.find((t) => t.id === this.activeTabId) ?? null;
  }

  conn(id: string | null | undefined) {
    return this.connections.find((c) => c.id === id) ?? null;
  }

  notify(text: string, tone: 'ok' | 'error' | 'info' = 'info') {
    const id = Date.now();
    this.toast = { text, tone, id };
    setTimeout(() => {
      if (this.toast?.id === id) this.toast = null;
    }, tone === 'error' ? 7000 : 3500);
  }

  setTheme(t: 'dark' | 'light') {
    this.theme = t;
    persist('sonda.theme', t);
  }

  // ------------------------------------------------------------ connections

  async loadConnections() {
    this.connections = await rpc<ConnectionConfig[]>('listConnections');
  }

  async saveConnection(cfg: Partial<ConnectionConfig>) {
    const saved = await rpc<ConnectionConfig>('saveConnection', cfg as Record<string, unknown>);
    const i = this.connections.findIndex((c) => c.id === saved.id);
    if (i >= 0) this.connections[i] = saved;
    else this.connections.push(saved);
    if (this.servers[saved.id]) await this.connect(saved.id);
    return saved;
  }

  async deleteConnection(id: string) {
    await rpc('deleteConnection', { id });
    this.connections = this.connections.filter((c) => c.id !== id);
    delete this.servers[id];
    this.tabs = this.tabs.filter((t) => t.connId !== id);
    if (this.activeTab === null) this.activeTabId = this.tabs.at(-1)?.id ?? null;
  }

  needsPassword(id: string) {
    const c = this.conn(id);
    return !!c && c.driver !== 'sqlite' && !c.hasPassword && !c.savePassword;
  }

  async connect(id: string, password?: string) {
    this.connecting[id] = true;
    delete this.connectErrors[id];
    try {
      const info = await rpc<ServerInfo>('connect', { id, password: password ?? null });
      this.servers[id] = info;
      this.activeConnId = id;
      this.expanded[`c:${id}`] = true;
      await this.loadSchemas(id);
      return true;
    } catch (e) {
      this.connectErrors[id] = String((e as Error).message ?? e);
      this.notify(this.connectErrors[id], 'error');
      return false;
    } finally {
      this.connecting[id] = false;
    }
  }

  async disconnect(id: string) {
    await rpc('disconnect', { id });
    delete this.servers[id];
    delete this.schemas[id];
    for (const k of Object.keys(this.objects)) if (k.startsWith(id + '|')) delete this.objects[k];
    this.expanded[`c:${id}`] = false;
  }

  async loadSchemas(id: string) {
    const list = await rpc<SchemaInfo[]>('schemas', { id });
    this.schemas[id] = list;
    // Open the most useful schema straight away.
    const info = this.servers[id];
    const preferred =
      list.find((s) => s.name === info?.database && !s.system) ??
      list.find((s) => !s.system && s.name !== 'public' && list.filter((x) => !x.system).length <= 3) ??
      list.find((s) => s.name === 'public') ??
      list.find((s) => !s.system);
    if (preferred && list.filter((s) => !s.system).length <= 4) {
      this.expanded[`s:${id}|${preferred.name}`] = true;
      void this.loadObjects(id, preferred.name);
    }
  }

  async loadObjects(id: string, schema: string, force = false) {
    const key = `${id}|${schema}`;
    if (!force && Array.isArray(this.objects[key])) return;
    this.objects[key] = 'loading';
    try {
      this.objects[key] = await rpc<ObjectInfo[]>('objects', { id, schema });
    } catch (e) {
      this.objects[key] = { error: String((e as Error).message ?? e) };
    }
    void this.loadCompletion(id, schema);
  }

  async loadCompletion(id: string, schema: string) {
    try {
      this.completion[`${id}|${schema}`] = await rpc<Record<string, string[]>>('completion', { id, schema });
    } catch {
      /* autocomplete is optional */
    }
  }

  async tableDetails(id: string, schema: string, name: string, force = false) {
    const key = `${id}|${schema}|${name}`;
    if (!force && this.tableCache[key]) return this.tableCache[key];
    const d = await rpc<TableDetails>('table', { id, schema, name });
    this.tableCache[key] = d;
    return d;
  }

  // ------------------------------------------------------------ tabs

  newSqlTab(connId: string | null = this.activeConnId, sql = '', schema: string | null = null) {
    const id = connId ?? this.connections[0]?.id;
    if (!id) {
      this.dialog = { kind: 'connection', config: null };
      return;
    }
    const n = this.tabs.filter((t) => t.kind === 'sql').length + 1;
    const tab: SqlTab = { id: uid('q'), kind: 'sql', title: `SQL ${n}`, connId: id, schema, sql, results: [], activeResult: 0, running: false, startedAt: 0, lastMode: 'current' };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
    return tab;
  }

  openTable(connId: string, schema: string, name: string, objKind: string) {
    const existing = this.tabs.find((t) => t.kind === 'table' && t.connId === connId && t.schema === schema && t.name === name);
    if (existing) {
      this.activeTabId = existing.id;
      return;
    }
    const routine = ['function', 'procedure', 'trigger', 'sequence'].includes(objKind);
    const tab: TableTab = {
      id: uid('t'),
      kind: 'table',
      title: name,
      connId,
      schema,
      name,
      objKind,
      view: routine ? 'ddl' : 'data',
      details: null,
      data: null,
      where: '',
      orderBy: '',
      loading: true,
      error: null,
    };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
    const live = this.tabs.find((t) => t.id === tab.id) as TableTab;
    void this.refreshTable(live, !routine);
  }

  closeTab(id: string) {
    const i = this.tabs.findIndex((t) => t.id === id);
    if (i < 0) return;
    const t = this.tabs[i];
    if (t.kind === 'sql') void rpc('closeSession', { id: t.connId, session: t.id }).catch(() => {});
    this.tabs.splice(i, 1);
    if (this.activeTabId === id) this.activeTabId = this.tabs[Math.min(i, this.tabs.length - 1)]?.id ?? null;
  }

  // ------------------------------------------------------------ queries

  private remember(item: HistoryItem) {
    if (this.history[0]?.sql === item.sql && this.history[0]?.connId === item.connId) this.history.shift();
    this.history.unshift(item);
    if (this.history.length > 200) this.history.length = 200;
    persist('sonda.history', this.history);
  }

  async ensureConnected(id: string) {
    if (this.servers[id]) return true;
    if (this.needsPassword(id)) {
      this.dialog = { kind: 'password', connId: id };
      return false;
    }
    return this.connect(id);
  }

  /** The schema a SQL tab runs in: the one picked in its toolbar, else the connection's default. */
  sqlSchema(tab: SqlTab): string | undefined {
    if (tab.schema) return tab.schema;
    const list = this.schemas[tab.connId];
    if (!list) return undefined;
    const info = this.servers[tab.connId];
    return (list.find((s) => s.name === info?.database && !s.system) ?? list.find((s) => s.name === 'public') ?? list.find((s) => !s.system))?.name;
  }

  async run(tab: SqlTab, mode: 'current' | 'all' | 'selection', cursor: number, selection?: { from: number; to: number; text: string }) {
    if (tab.running) return;
    if (!(await this.ensureConnected(tab.connId))) return;
    tab.running = true;
    tab.startedAt = performance.now();
    tab.lastMode = mode;
    const params =
      mode === 'selection' && selection
        ? { sql: selection.text, mode: 'all', base: selection.from, cursor: 0 }
        : { sql: tab.sql, mode, cursor, base: 0 };
    try {
      const r = await rpc<{ results: ResultSet[] }>('query', {
        id: tab.connId,
        session: tab.id,
        schema: this.sqlSchema(tab),
        limit: this.rowLimit,
        ...params,
      });
      tab.results = r.results;
      const firstError = r.results.findIndex((x) => x.error);
      tab.activeResult = firstError >= 0 ? firstError : Math.max(0, r.results.length - 1);
      for (const x of r.results) this.remember({ sql: x.statement, connId: tab.connId, at: Date.now(), ms: x.durationMs, ok: !x.error });
      if (r.results.some((x) => !x.error && !x.isQuery)) this.refreshTreeAfterChange(tab.connId, r.results);
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.running = false;
    }
  }

  private refreshTreeAfterChange(connId: string, results: ResultSet[]) {
    const ddl = results.some((r) => /^\s*(create|drop|alter)\b/i.test(r.statement));
    if (!ddl) return;
    for (const k of Object.keys(this.objects)) if (k.startsWith(connId + '|')) void this.loadObjects(connId, k.split('|')[1], true);
  }

  async loadMore(tab: SqlTab) {
    const rs = tab.results[tab.activeResult];
    if (!rs || !rs.truncated || tab.running) return;
    tab.running = true;
    try {
      const r = await rpc<{ results: ResultSet[] }>('query', {
        id: tab.connId,
        session: tab.id,
        schema: this.sqlSchema(tab),
        sql: rs.statement,
        mode: 'exact',
        limit: this.rowLimit,
        offset: rs.offset + rs.rows.length,
      });
      const more = r.results[0];
      if (more?.error) this.notify(more.error.message, 'error');
      else if (more) {
        rs.rows.push(...more.rows);
        rs.truncated = more.truncated;
      }
    } finally {
      tab.running = false;
    }
  }

  async cancel(tab: SqlTab) {
    try {
      await rpc('cancel', { id: tab.connId, session: tab.id });
      this.notify('Pedido de cancelamento enviado');
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async exportResult(connId: string, rs: ResultSet, name = 'resultado', schema?: string) {
    try {
      const msg = await exportCsv(connId, rs.statement, rs, `${name}.csv`, schema);
      if (msg) this.notify(msg, 'ok');
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  // ------------------------------------------------------------ table tabs

  tableSql(tab: TableTab) {
    const driver = this.conn(tab.connId)?.driver;
    const q = `${quoteIdent(tab.schema, driver)}.${quoteIdent(tab.name, driver)}`;
    let sql = `SELECT * FROM ${q}`;
    if (tab.where.trim()) sql += `\nWHERE ${tab.where.trim()}`;
    if (tab.orderBy.trim()) sql += `\nORDER BY ${tab.orderBy.trim()}`;
    else if (driver === 'clickhouse') {
      // ClickHouse returns rows in no fixed order; page by the table's sort key
      // so "load more" neither repeats nor skips rows.
      const ix = tab.details?.indexes ?? [];
      const key = ix.find((i) => i.name === 'ORDER BY') ?? ix.find((i) => i.primary);
      if (key?.columns.length) sql += `\nORDER BY ${key.columns.join(', ')}`;
    }
    return sql;
  }

  async refreshTable(tab: TableTab, withData = true) {
    tab.loading = true;
    tab.error = null;
    try {
      if (!(await this.ensureConnected(tab.connId))) return;
      tab.details = await this.tableDetails(tab.connId, tab.schema, tab.name, true);
      if (withData && !['function', 'procedure', 'trigger', 'sequence'].includes(tab.objKind)) await this.loadTableData(tab);
    } catch (e) {
      tab.error = String((e as Error).message ?? e);
    } finally {
      tab.loading = false;
    }
  }

  async loadTableData(tab: TableTab, append = false) {
    const offset = append && tab.data ? tab.data.offset + tab.data.rows.length : 0;
    const r = await rpc<{ results: ResultSet[] }>('query', {
      id: tab.connId,
      session: `data-${tab.id}`,
      sql: this.tableSql(tab),
      mode: 'exact',
      limit: Math.min(this.rowLimit, 500),
      offset,
    });
    const rs = r.results[0];
    if (append && tab.data && rs && !rs.error) {
      tab.data.rows.push(...rs.rows);
      tab.data.truncated = rs.truncated;
    } else {
      tab.data = rs ?? null;
    }
  }
}

export const app = new AppState();

export function formatCount(n: number | null | undefined) {
  if (n === null || n === undefined) return '';
  if (n >= 1_000_000) return `${(n / 1_000_000).toLocaleString('pt-BR', { maximumFractionDigits: 1 })} mi`;
  if (n >= 10_000) return `${Math.round(n / 1000).toLocaleString('pt-BR')} mil`;
  return n.toLocaleString('pt-BR');
}

export function formatBytes(n: number | null | undefined) {
  if (n === null || n === undefined) return '';
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  let v = n;
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v.toLocaleString('pt-BR', { maximumFractionDigits: v < 10 ? 1 : 0 })} ${u[i]}`;
}

export function formatMs(ms: number) {
  if (ms < 1) return '<1 ms';
  if (ms < 1000) return `${Math.round(ms)} ms`;
  return `${(ms / 1000).toLocaleString('pt-BR', { maximumFractionDigits: 2 })} s`;
}
