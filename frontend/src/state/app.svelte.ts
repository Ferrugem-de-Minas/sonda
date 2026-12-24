import type { Query } from '../features/builder/build';
import { dashboards } from './dashboards.svelte';
import { reports, type Given, type ReportQuery } from './reports.svelte';
import { writeDraft } from '../features/reports/page';
import { drivers } from './drivers.svelte';
import type { ChartSpec } from '../features/sql/chartData';
import { locale, tr } from '../lib/i18n';
import { rpc, exportResult as exportFile, exportTo, readSqlFile } from '../api';
import { keyNames, keysOf } from '../lib/shortcuts';
import { commands, findVariables, plan, substituteVariables, type Step } from '../lib/script';
import type { Cell, ConnectionConfig, Dialect, ObjectInfo, SavedConnection, ResultSet, SchemaInfo, ServerInfo, TableDetails } from '../api/types';
import type { ExportFormat } from '../api/generated/ExportFormat';
import type { TableDesign } from '../api/generated/TableDesign';
import type { ErModel } from '../api/generated/ErModel';
import type { ScriptInfo } from '../api/generated/ScriptInfo';
import type { Favorite } from '../api/generated/Favorite';
import type { Task } from '../api/generated/Task';
import type { TaskRun } from '../api/generated/TaskRun';
import type { AiEvent } from '../api/generated/AiEvent';
import type { AiStatus } from '../api/generated/AiStatus';
import type { Knowledge } from '../api/generated/Knowledge';
import { CODE_KINDS, explainSql, qualified, quoteIdent } from '../lib/dialects.svelte';
import type { ComputedColumn } from '../lib/formula';
import { DEFAULT_THEME } from '../lib/themes.svelte';
import { SvelteMap } from 'svelte/reactivity';
import type { DraggedTable } from '../features/connections/together';
import type { CellPick } from '../features/details/pick';

export type RightPanel = 'details' | 'assistant' | null;

/** One message in a conversation with the assistant. */
export interface AiMessage {
  role: 'user' | 'assistant';
  /** What the person wrote. */
  text?: string;
  /** What the assistant did and said, in order. */
  events?: AiEvent[];
  running?: boolean;
  at: number;
  /** The person's queries this message asks a page for. */
  given?: Given;
}

/** A conversation with the assistant about one connection. */
export interface AiChat {
  messages: AiMessage[];
  /** Claude Code's conversation, to continue it. */
  sessionId: string | null;
  /** About a page for the person's queries: it goes on without access to the database. */
  pageOnly?: boolean;
  jobId: string | null;
}

/** The SQL in the first ```sql block of an answer, or null. */
export function firstSql(text: string): string | null {
  const m = /```(?:sql)?[ \t]*\n([\s\S]*?)```/i.exec(text);
  return m ? m[1].trim() : null;
}

/** A result with how the window shows it. */
export type ShownResult = ResultSet & {
  /** Stays when the editor runs again. */
  pinned?: string;
  view?: 'grid' | 'chart' | 'text';
  chart?: ChartSpec | null;
  /** Columns worked out from the others, only on screen. */
  computed?: ComputedColumn[];
};

export interface SqlTab {
  id: string;
  kind: 'sql';
  title: string;
  connId: string;
  schema: string | null;
  sql: string;
  results: ShownResult[];
  /** -1 shows the output of the whole run. */
  activeResult: number;
  running: boolean;
  startedAt: number;
  lastMode: 'current' | 'all' | 'selection';
  /** Changes wait for Confirmar or Desfazer instead of saving at once. */
  manualCommit: boolean;
  inTransaction: boolean;
  /** File the text came from or was saved to (desktop). */
  filePath: string | null;
  /** The text differs from the file. */
  dirty: boolean;
  /** Saved script this tab writes to as you type (relative to the scripts folder). */
  scriptPath: string | null;
  /** Text last written to the script. */
  savedText: string;
  /** Plan of the last "Explicar". */
  plan: { statement: string; dialect: string; result: ResultSet } | null;
  /** SQL the assistant panel asked to put at the cursor. */
  aiInsert?: string | null;
  /** The editor's `@ai` is writing SQL. */
  aiWorking?: boolean;
}

/** Grid edits not yet saved, by row index of the loaded data. */
export interface PendingEdits {
  changed: Record<number, Record<number, Cell>>;
  deleted: number[];
  /** New rows; `set` lists the columns given a value (the rest take their default). */
  added: { values: Cell[]; set: number[] }[];
}

export interface TableTab {
  id: string;
  kind: 'table';
  title: string;
  connId: string;
  schema: string;
  name: string;
  objKind: string;
  view: 'data' | 'structure' | 'ddl';
  /** Column open in the details panel. */
  column?: string | null;
  details: TableDetails | null;
  data: ResultSet | null;
  where: string;
  orderBy: string;
  /** Header sort, turned into ORDER BY. */
  sort: { col: string; dir: 1 | -1 }[];
  edits: PendingEdits;
  loading: boolean;
  error: string | null;
}

/** The sections of the administration tab. */
export type AdminView = 'painel' | 'sessoes' | 'travas' | 'consultas' | 'usuarios' | 'espaco' | 'backup';

/** Administration of one connection: panel, sessions, locks, users and backup. */
export interface SessionsTab {
  id: string;
  kind: 'sessions';
  title: string;
  connId: string;
  view: AdminView;
  /** The schema the backup section starts on. */
  schema: string | null;
  /** The account the users section opens on. */
  pick?: string | null;
  data: ResultSet | null;
  loading: boolean;
  onlyActive: boolean;
}

/** The table editor: a new table when `original` is null. */
export interface DesignTab {
  id: string;
  kind: 'design';
  title: string;
  connId: string;
  schema: string;
  original: string | null;
  design: TableDesign | null;
  /** The design as last loaded or saved, to tell when there are changes. */
  saved: string;
  loading: boolean;
  error: string | null;
}

export interface ErTab {
  id: string;
  kind: 'er';
  title: string;
  connId: string;
  schema: string;
  model: ErModel | null;
  views: boolean;
  loading: boolean;
  error: string | null;
}

/** Search across a connection: names in every schema, or text in one schema's tables. */
export interface SearchTab {
  id: string;
  kind: 'search';
  title: string;
  connId: string;
  /** The schema whose tables a text search reads. */
  schema: string | null;
  mode: 'names' | 'data';
}

export interface TasksTab {
  id: string;
  kind: 'tasks';
  title: string;
  /** Not tied to one connection. */
  connId: string;
  /** A task to edit as soon as the tab opens (from "Salvar como tarefa"). */
  draft: Task | null;
  /** Task whose history is shown. */
  selected: string | null;
}

export interface CompareTab {
  id: string;
  kind: 'compare';
  title: string;
  /** The source connection. */
  connId: string;
  sourceSchema: string;
  targetId: string;
  targetSchema: string;
  mode: 'schema' | 'data';
  table: string;
  filter: string;
}

export interface DebugTab {
  id: string;
  kind: 'debug';
  title: string;
  connId: string;
  schema: string;
  /** The function or procedure. */
  name: string;
}

/** The commands that ran, of every connection. */
export interface HistoryTab {
  id: string;
  kind: 'history';
  title: string;
  /** Shows only this connection; empty for all. */
  connId: string;
  filter: string;
  onlyErrors: boolean;
}

/** The versions of the saved scripts, with Git. */
export interface GitTab {
  id: string;
  kind: 'git';
  title: string;
  connId: string;
}

/** A query built by choosing tables and columns. */
export interface BuilderTab {
  id: string;
  kind: 'builder';
  title: string;
  connId: string;
  schema: string;
  query: Query;
}

export interface DashboardTab {
  id: string;
  kind: 'dashboard';
  title: string;
  /** A dashboard may read several connections. */
  connId: '';
  board: string;
}

export interface ReportTab {
  id: string;
  kind: 'report';
  title: string;
  /** A report may read several connections. */
  connId: '';
  report: string;
}

/** A relation the database doesn't declare, noted by the user. */
export interface VirtualKey {
  connId: string;
  schema: string;
  from: string;
  fromColumns: string[];
  to: string;
  toColumns: string[];
}

export type Tab = BuilderTab | DashboardTab | ReportTab | HistoryTab | GitTab | SqlTab | TableTab | SessionsTab | DesignTab | ErTab | SearchTab | TasksTab | CompareTab | DebugTab;

export interface Settings {
  /** A theme id from themes.ts, or 'auto' to follow the system. */
  theme: string;
  editorFont: number;
  gridFont: number;
  density: 'compact' | 'normal' | 'comfortable';
  rowLimit: number;
  /** Start new editors in manual commit. */
  manualCommit: boolean;
  /** Folder of pg_dump, mysqldump and the others; empty looks in the usual places. */
  toolsFolder: string;
  /** Shortcuts the person changed, by id; '' is off. */
  shortcuts: Record<string, string>;
}

export const ROW_HEIGHT = { compact: 22, normal: 26, comfortable: 32 } as const;

export interface ConfirmDialog {
  kind: 'confirm';
  title: string;
  body: string;
  sql?: string;
  /** Text field asked before confirming (e.g. the new name). */
  input?: { label: string; value: string; /** Only this text confirms. */ match?: string; /** Room for more than one line. */ long?: boolean };
  /** One of a few options, passed along with the text. */
  choice?: { label: string; value: string; /** Enough without the text. */ alone?: boolean; options: { id: string; label: string; hint: string }[] };
  /** Closed without choosing a button. */
  cancel?: () => void;
  buttons: { label: string; tone?: 'primary' | 'danger'; action: (input: string, choice: string) => void | Promise<void> }[];
}

/** The looks of a report that the assistant knows by name (see REPORT_RULES in claude_code.rs). */
export const reportStyles = () => [
  { id: 'Executive', label: tr('Executivo', 'Executive'), hint: tr('sóbrio, para a diretoria', 'sober, for a board') },
  { id: 'Editorial', label: 'Editorial', hint: tr('como uma revista de negócios', 'like a business magazine') },
  { id: 'Dark', label: tr('Escuro', 'Dark'), hint: tr('números enormes, para o telão', 'huge numbers, for a big screen') },
  { id: 'Minimal', label: tr('Minimalista', 'Minimal'), hint: tr('só o essencial, com muito espaço', 'only the essential, with a lot of space') },
];
export const inStyle = (id: string) => (id ? tr(`\nEstilo: ${id}`, `\nStyle: ${id}`) : '');

export const noEdits = (): PendingEdits => ({ changed: {}, deleted: [], added: [] });
export const editCount = (e: PendingEdits) => Object.keys(e.changed).length + e.deleted.length + e.added.length;

export interface HistoryItem {
  sql: string;
  connId: string;
  at: number;
  ms: number;
  ok: boolean;
  error?: string;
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

export { quoteIdent };

class AppState {
  connections = $state<SavedConnection[]>([]);
  servers = $state<Record<string, ServerInfo>>({});
  connecting = $state<Record<string, boolean>>({});
  connectErrors = $state<Record<string, string>>({});
  schemas = $state<Record<string, SchemaInfo[]>>({});
  objects = $state<Record<string, ObjectInfo[] | 'loading' | { error: string }>>({});
  tableCache = $state<Record<string, TableDetails>>({});
  completion = $state<Record<string, Record<string, string[]>>>({});
  /** The table being dragged from the tree. */
  draggedTable: DraggedTable | null = null;
  expanded = $state<Record<string, boolean>>({});
  showSystem = $state(false);
  filter = $state('');
  /** What the side panel shows. */
  sideView = $state<'tree' | 'scripts'>(store('sonda.sideView', 'tree'));
  /** What the panel on the right shows; null when it is closed. */
  rightPanel = $state<RightPanel>(store<RightPanel>('sonda.rightPanel', store('sonda.aiOpen', false) ? 'assistant' : (globalThis.innerWidth ?? 0) >= 1280 ? 'details' : null));
  /** How to read what is selected in the grid of each tab. */
  picks = new SvelteMap<string, () => CellPick | null>();
  aiStatus = $state<AiStatus | null>(null);
  /** Conversations by connection id. */
  aiChats = $state<Record<string, AiChat>>(store('sonda.aiChats', {}));
  /** What is being typed in the panel, by connection id. */
  aiDraft = $state<Record<string, string>>({});
  /** Each connection's knowledge, once read. */
  aiKnowledge = $state<Record<string, Knowledge>>({});
  /** Incremented to ask the panel to focus its input. */
  aiFocus = $state(0);
  scripts = $state<ScriptInfo[]>([]);
  /** Tables and other objects pinned to the top of the tree. */
  favorites = $state<Favorite[]>([]);
  /** The last objects opened, newest first. */
  recent = $state<Favorite[]>(store('sonda.recent', []));

  tabs = $state<Tab[]>([]);
  activeTabId = $state<string | null>(null);
  activeConnId = $state<string | null>(null);

  settings = $state<Settings>(loadSettings());
  history = $state<HistoryItem[]>(store('sonda.history', []));
  toast = $state<{ text: string; tone: 'ok' | 'error' | 'info'; id: number } | null>(null);
  dialog = $state<
    | { kind: 'connection'; config: Partial<SavedConnection> | null }
    | { kind: 'password'; connId: string }
    | { kind: 'settings'; pane?: string }
    | { kind: 'drivers'; add?: boolean; name?: string }
    | { kind: 'importConnections' }
    | { kind: 'report'; connId: string; picks: ReportQuery[] }
    | { kind: 'reportQueries'; report: string }
    | { kind: 'mock'; connId: string; schema: string; table: string }
    | { kind: 'newObject'; connId: string; schema: string; what?: string; values?: Record<string, string | boolean | string[]>; done?: () => void }
    | { kind: 'rowSecurity'; connId: string; schema: string; table: string }
    | { kind: 'maintenance'; connId: string; schema: string; tables: string[] }
    | { kind: 'import'; connId: string; schema: string; table: string | null }
    | { kind: 'copy'; connId: string; schema: string; tables: string[] }
    | ConfirmDialog
    | { kind: 'variables'; names: string[]; values: Record<string, string>; resolve: (v: Record<string, string> | null) => void }
    | null
  >(null);
  /** The window that goes to anything by its name is open. */
  palette = $state(false);
  /** Calculated columns of each table, by `connection|schema.table`. */
  computed = $state<Record<string, ComputedColumn[]>>(store('sonda.computed', {}));
  computedKey = (t: { connId: string; schema: string; name: string }) => `${t.connId}|${t.schema}.${t.name}`;
  setComputed(key: string, list: ComputedColumn[]) {
    if (list.length) this.computed[key] = list;
    else delete this.computed[key];
    persist('sonda.computed', $state.snapshot(this.computed));
  }

  /** Last values typed for ${name} and :name variables. */
  variables = $state<Record<string, string>>(store('sonda.variables', {}));

  get rowLimit() {
    return this.settings.rowLimit;
  }
  get rowH() {
    return ROW_HEIGHT[this.settings.density] ?? 26;
  }

  get activeTab(): Tab | null {
    return this.tabs.find((t) => t.id === this.activeTabId) ?? null;
  }

  // ------------------------------------------------------------ projects

  /** The project on screen; '' shows everything. */
  project = $state<string>(store('sonda.project', ''));
  /** Projects created, also the ones with nothing inside yet. */
  private created = $state<string[]>(store('sonda.projects', []));
  readonly projects = $derived([...new Set([...this.created, ...this.connections.map((c) => c.project ?? '').filter(Boolean)])].sort((a, b) => a.localeCompare(b, locale)));
  /** The connections of the project on screen. */
  readonly mine = $derived(this.project ? this.connections.filter((c) => c.project === this.project) : this.connections);
  readonly shownTabs = $derived(this.tabs.filter((t) => this.inProject(t.connId)));
  get shownTasks() {
    return this.project ? this.tasks.filter((t) => [t.job.export?.id, t.job.backup?.id, t.job.copy?.sourceId, t.job.copy?.targetId].some((id) => id && this.inProject(id))) : this.tasks;
  }
  readonly shownScripts = $derived(this.project ? this.scripts.filter((s) => (s.connId ? this.inProject(s.connId) : s.path.startsWith(`${projectFolder(this.project)}/`))) : this.scripts);
  private lastTab: Record<string, string | null> = {};

  /** What has no connection, like the list of tasks, belongs to every project. */
  inProject(connId: string | null | undefined, project = this.project) {
    return !project || !connId || this.conn(connId)?.project === project;
  }
  /** A dashboard shows up in the projects of the connections it reads. */
  showsDashboard(d: { widgets: { connId: string }[] }) {
    return !d.widgets.length || d.widgets.some((w) => this.inProject(w.connId));
  }
  showsReport(r: { queries: { connId: string }[] }) {
    return !r.queries.length || r.queries.some((q) => this.inProject(q.connId));
  }
  /** The connections to choose from in a list, always with the one already chosen. */
  choices(id?: string | null) {
    return this.connections.filter((c) => c.id === id || this.inProject(c.id));
  }

  openProject(name: string) {
    if (name === this.project) return;
    this.lastTab[this.project] = this.activeTabId;
    this.project = name;
    persist('sonda.project', name);
    const back = this.shownTabs.find((t) => t.id === this.lastTab[name]) ?? this.shownTabs.find((t) => t.id === this.activeTabId) ?? this.shownTabs.at(-1);
    this.activeTabId = back?.id ?? null;
    if (!this.inProject(this.activeConnId)) this.activeConnId = back?.connId || (this.mine.find((c) => this.servers[c.id])?.id ?? null);
  }

  createProject(name: string) {
    const clean = this.projectName(name);
    this.created = [...this.created, clean];
    persist('sonda.projects', $state.snapshot(this.created));
    return clean;
  }
  private projectName(name: string, old?: string) {
    const clean = name.trim();
    if (!clean) throw new Error(tr('Dê um nome ao projeto.', 'Give the project a name.'));
    // Their folders of scripts would be the same.
    if (this.projects.some((p) => p !== old && projectFolder(p).toLowerCase() === projectFolder(clean).toLowerCase())) throw new Error(tr(`Já existe o projeto ${clean}.`, `The project ${clean} already exists.`));
    return clean;
  }

  /** The connections go along; an empty name leaves them without a project. */
  async renameProject(from: string, to: string) {
    const name = to && this.projectName(to, from);
    if (name === from) return;
    for (const c of this.connections.filter((c) => c.project === from)) await this.patchConnection(c, { project: name });
    this.created = [...this.created.filter((p) => p !== from), ...(name ? [name] : [])];
    persist('sonda.projects', $state.snapshot(this.created));
    if (this.project === from) {
      this.project = name;
      persist('sonda.project', name);
    }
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

  setSettings(patch: Partial<Settings>) {
    Object.assign(this.settings, patch);
    persist('sonda.settings', $state.snapshot(this.settings));
  }

  /** The keys of a shortcut, for a menu: `Ctrl+T`. */
  keys = (id: string) => keyNames(keysOf(id, this.settings.shortcuts)).join('+');
  /** The same after the name of a button: ` (Ctrl+T)`; nothing when it is off. */
  hint = (id: string) => (this.keys(id) ? ` (${this.keys(id)})` : '');

  rememberVariables(v: Record<string, string>) {
    Object.assign(this.variables, v);
    persist('sonda.variables', $state.snapshot(this.variables));
  }

  confirm(d: Omit<ConfirmDialog, 'kind'>) {
    this.dialog = { kind: 'confirm', ...d };
  }

  // ------------------------------------------------------------ connections

  async loadConnections() {
    this.connections = await rpc('listConnections');
    // Their names and colors come from the list of drivers.
    if (this.connections.some((c) => c.jdbc)) void drivers.load().catch(() => {});
    void this.loadFavorites();
  }

  // ------------------------------------------------------------ scripts and favourites

  setSideView(v: 'tree' | 'scripts') {
    this.sideView = v;
    persist('sonda.sideView', v);
    if (v === 'scripts') void this.loadScripts();
  }

  async loadScripts() {
    try {
      this.scripts = await rpc('listScripts');
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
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
      this.notify(on ? tr(`${name} fixada no alto da árvore`, `${name} pinned to the top of the tree`) : tr(`${name} não está mais fixada`, `${name} is no longer pinned`), 'ok');
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  private noteOpened(f: Favorite) {
    const same = (x: Favorite) => x.connId === f.connId && x.schema === f.schema && x.name === f.name;
    let left = 12;
    // The last ones of each connection.
    this.recent = [f, ...this.recent.filter((x) => !same(x))].filter((x) => x.connId !== f.connId || left-- > 0);
    persist('sonda.recent', this.recent);
  }

  /** The last tables opened in a connection that still exist and aren't pinned. */
  recentOf(connId: string) {
    const there = (f: Favorite) => {
      const l = this.objects[`${connId}|${f.schema}`];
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
      this.notify(tr(`Não deu para salvar o script: ${String((e as Error).message ?? e)}`, `Couldn't save the script: ${String((e as Error).message ?? e)}`), 'error');
    });
    this.scriptQueue.set(tab.id, next);
    return next;
  }

  private upsertScript(info: ScriptInfo) {
    const i = this.scripts.findIndex((x) => x.path === info.path);
    if (i >= 0) this.scripts[i] = info;
    else this.scripts.unshift(info);
  }

  private rememberOpenScripts() {
    const open = this.tabs.filter((t): t is SqlTab => t.kind === 'sql' && !!t.scriptPath).map((t) => t.scriptPath!);
    persist('sonda.openScripts', open);
  }

  /** Opens a saved script, or shows the tab that already has it. */
  async openScript(info: ScriptInfo, activate = true) {
    const open = this.tabs.find((t) => t.kind === 'sql' && t.scriptPath === info.path);
    if (open) {
      if (activate) this.activeTabId = open.id;
      return open as SqlTab;
    }
    try {
      const text = await rpc('readScript', { path: info.path });
      const connId = info.connId && this.conn(info.connId) ? info.connId : (this.activeConnId ?? this.mine[0]?.id ?? null);
      const before = this.activeTabId;
      const tab = this.newSqlTab(connId, text);
      if (!tab) return;
      const live = this.tabs.find((t) => t.id === tab.id) as SqlTab;
      live.scriptPath = info.path;
      live.savedText = text;
      live.title = info.name;
      if (!activate) this.activeTabId = before;
      this.rememberOpenScripts();
      return live;
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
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
    if (!this.activeTabId) this.activeTabId = this.tabs[0]?.id ?? null;
  }

  async renameScript(info: ScriptInfo, to: string) {
    try {
      const r = await rpc('renameScript', { from: info.path, to });
      this.scripts = this.scripts.map((x) => (x.path === info.path ? r : x));
      for (const t of this.tabs) if (t.kind === 'sql' && t.scriptPath === info.path) { t.scriptPath = r.path; t.title = r.name; }
      this.rememberOpenScripts();
      return r;
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async deleteScript(info: ScriptInfo) {
    try {
      await rpc('deleteScript', { path: info.path });
      this.scripts = this.scripts.filter((x) => x.path !== info.path);
      for (const t of this.tabs) if (t.kind === 'sql' && t.scriptPath === info.path) { t.scriptPath = null; t.savedText = ''; }
      this.rememberOpenScripts();
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async setScriptMeta(info: ScriptInfo, meta: { favorite?: boolean; connId?: string }) {
    try {
      this.upsertScript(await rpc('setScriptMeta', { path: info.path, ...meta }));
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async setFolder(c: SavedConnection, folder: string) {
    const clean = folder.split('/').map((x) => x.trim()).filter(Boolean).join('/');
    try {
      await this.patchConnection(c, { folder: clean });
      if (clean) this.expanded[`d:${clean}`] = true;
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  /** Changes where a connection is kept. Not through saveConnection: an open one stays open. */
  async patchConnection(c: SavedConnection, patch: { folder?: string; project?: string }) {
    // The secrets stay where they are: an empty one means "keep it".
    const { hasPassword: _, hasSshSecret: __, hasProxySecret: ___, ...cfg } = $state.snapshot(this.conn(c.id) ?? c) as SavedConnection;
    const saved = await rpc('saveConnection', { ...cfg, ...patch });
    const i = this.connections.findIndex((x) => x.id === saved.id);
    if (i >= 0) this.connections[i] = saved;
  }

  async saveConnection(cfg: ConnectionConfig) {
    const saved = await rpc('saveConnection', cfg);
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
    if (this.activeTab === null) this.activeTabId = this.shownTabs.at(-1)?.id ?? null;
  }

  needsPassword(id: string) {
    const c = this.conn(id);
    // A file, or databases joined together, have no user: there is nothing to ask.
    return !!c && c.driver !== 'sqlite' && !(c.jdbc && !c.user) && !c.noPassword && !c.hasPassword && !c.savePassword;
  }

  /** Whether a change here reaches a production database, itself or one it joins. */
  isProduction(id: string): boolean {
    const c = this.conn(id);
    if (!c || c.readOnly) return false;
    return c.environment === 'production' || !!c.jdbc?.sources?.some((s) => s.writable && this.conn(s.connectionId)?.environment === 'production' && !this.conn(s.connectionId)?.readOnly);
  }

  /** Once a minute, for the connections that asked for it. */
  keepAlive() {
    for (const c of this.connections) if (c.keepAlive && this.servers[c.id]) void rpc('keepAlive', { id: c.id }).catch(() => {});
  }

  /** What a name of the SQL means: its table, view or routine, in the schema of the editor or in the one written. */
  async openDefinition(connId: string, schema: string | undefined, names: string[]) {
    if (!(await this.ensureConnected(connId))) return;
    const name = names[names.length - 1];
    const written = names.slice(0, -1).join('.');
    const places = written ? [written, ...(this.schemas[connId] ?? []).map((s) => s.name).filter((s) => s.toLowerCase() === written.toLowerCase() || s.toLowerCase().endsWith(`.${written.toLowerCase()}`))] : [schema, ...(this.schemas[connId] ?? []).filter((s) => !s.system).map((s) => s.name)];
    for (const place of new Set(places)) {
      if (!place || !(this.schemas[connId] ?? []).some((s) => s.name === place)) continue;
      await this.loadObjects(connId, place);
      const list = this.objects[`${connId}|${place}`];
      const o = Array.isArray(list) ? (list.find((x) => x.name === name) ?? list.find((x) => x.name.toLowerCase() === name.toLowerCase())) : undefined;
      if (o) return this.openTable(connId, place, o.name, o.kind);
    }
    this.notify(tr(`Não encontrei ${names.join('.')}.`, `Couldn't find ${names.join('.')}.`), 'info');
  }

  async connect(id: string, password?: string) {
    this.connecting[id] = true;
    delete this.connectErrors[id];
    try {
      const info = await rpc('connect', { id, password: password ?? null });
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
    const list = await rpc('schemas', { id });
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
      this.objects[key] = await rpc('objects', { id, schema });
    } catch (e) {
      this.objects[key] = { error: String((e as Error).message ?? e) };
    }
    void this.loadCompletion(id, schema);
  }

  async loadCompletion(id: string, schema: string) {
    try {
      this.completion[`${id}|${schema}`] = await rpc('completion', { id, schema });
    } catch {
      /* autocomplete is optional */
    }
  }

  async tableDetails(id: string, schema: string, name: string, force = false) {
    const key = `${id}|${schema}|${name}`;
    if (!force && this.tableCache[key]) return this.tableCache[key];
    const d = await rpc('table', { id, schema, name });
    this.tableCache[key] = d;
    return d;
  }

  // ------------------------------------------------------------ tabs

  newSqlTab(connId: string | null = this.activeConnId, sql = '', schema: string | null = null) {
    const id = connId ?? this.mine[0]?.id;
    if (!id) {
      this.dialog = { kind: 'connection', config: null };
      return;
    }
    const n = this.tabs.filter((t) => t.kind === 'sql').length + 1;
    const tab: SqlTab = {
      id: uid('q'),
      kind: 'sql',
      title: `SQL ${n}`,
      connId: id,
      schema,
      sql,
      results: [],
      activeResult: 0,
      running: false,
      startedAt: 0,
      lastMode: 'current',
      manualCommit: (this.conn(id)?.manualCommit ?? this.settings.manualCommit) && this.conn(id)?.driver !== 'clickhouse',
      inTransaction: false,
      filePath: null,
      dirty: false,
      scriptPath: null,
      savedText: '',
      plan: null,
    };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
    return tab;
  }

  openTable(connId: string, schema: string, name: string, objKind: string, where = '') {
    this.noteOpened({ connId, schema, name, kind: objKind });
    const existing = this.tabs.find((t) => t.kind === 'table' && t.connId === connId && t.schema === schema && t.name === name) as TableTab | undefined;
    if (existing) {
      this.activeTabId = existing.id;
      if (where && existing.where !== where) {
        if (editCount(existing.edits) > 0) {
          this.notify(tr(`${name} tem alterações não salvas; salve ou descarte antes de filtrar.`, `${name} has unsaved changes; save or discard them before filtering.`), 'error');
          return;
        }
        existing.where = where;
        void this.reloadTableData(existing);
      }
      return;
    }
    const routine = CODE_KINDS.includes(objKind);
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
      where,
      orderBy: '',
      sort: [],
      edits: noEdits(),
      loading: true,
      error: null,
    };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
    const live = this.tabs.find((t) => t.id === tab.id) as TableTab;
    void this.refreshTable(live, !routine);
  }

  /** Opens the administration tab of a connection, on one of its sections. */
  openAdmin(connId: string, view: AdminView = 'painel', schema: string | null = null, pick: string | null = null) {
    const existing = this.tabs.find((t) => t.kind === 'sessions' && t.connId === connId) as SessionsTab | undefined;
    if (existing) {
      existing.view = view;
      if (schema) existing.schema = schema;
      if (pick) existing.pick = pick;
      this.activeTabId = existing.id;
      return;
    }
    const tab: SessionsTab = {
      id: uid('s'),
      kind: 'sessions',
      title: tr(`Administração · ${this.conn(connId)?.name ?? ''}`, `Administration · ${this.conn(connId)?.name ?? ''}`),
      connId,
      view,
      schema,
      pick,
      data: null,
      loading: false,
      onlyActive: false,
    };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
  }

  /** Opens (or brings back) the search of a connection. */
  openSearch(connId: string, schema: string | null = null, mode: 'names' | 'data' = schema ? 'data' : 'names') {
    const existing = this.tabs.find((t) => t.kind === 'search' && t.connId === connId) as SearchTab | undefined;
    if (existing) {
      if (schema) existing.schema = schema;
      existing.mode = mode;
      this.activeTabId = existing.id;
      return;
    }
    const tab: SearchTab = { id: uid('b'), kind: 'search', title: tr(`Busca · ${this.conn(connId)?.name ?? ''}`, `Search · ${this.conn(connId)?.name ?? ''}`), connId, schema, mode };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
  }

  /** Opens the PL/pgSQL debugger on a function, or shows the tab that has it. */
  openDebug(connId: string, schema: string, name: string) {
    const open = this.tabs.find((t) => t.kind === 'debug' && t.connId === connId && t.schema === schema && t.name === name);
    if (open) {
      this.activeTabId = open.id;
      return;
    }
    const tab: DebugTab = { id: uid('d'), kind: 'debug', title: tr(`Depurar ${name}`, `Debug ${name}`), connId, schema, name };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
  }

  /** Opens a comparison of a schema (or one table's rows) with another place. */
  openCompare(connId: string, schema: string, table: string | null = null) {
    const other = this.connections.find((c) => c.id !== connId && c.driver === this.conn(connId)?.driver) ?? this.connections.find((c) => c.id !== connId);
    const tab: CompareTab = {
      id: uid('m'),
      kind: 'compare',
      title: table ? tr(`Comparar ${table}`, `Compare ${table}`) : tr(`Comparar ${schema}`, `Compare ${schema}`),
      connId,
      sourceSchema: schema,
      targetId: other?.id ?? connId,
      targetSchema: '',
      mode: table ? 'data' : 'schema',
      table: table ?? '',
      filter: '',
    };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
  }

  // ------------------------------------------------------------ saved tasks

  /** The debugging run of each debugger tab, to stop it when the tab closes. */
  debugRuns: Record<string, string> = {};

  tasks = $state<Task[]>([]);
  /** Tasks running now, by id. */
  taskRunning = $state<Record<string, boolean>>({});
  private startedAt = Date.now();

  async loadTasks() {
    try {
      this.tasks = await rpc('listTasks');
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  /** A new export task for a query, ready to be named and saved. */
  exportTask(connId: string, sql: string, schema: string | null, name: string): Task {
    const safe = name.replace(/[\\/:*?"<>|]+/g, '-').trim() || tr('resultado', 'result');
    return {
      id: '',
      name: name === 'resultado' ? '' : name,
      job: { export: { id: connId, sql, schema, format: 'csv', table: null }, backup: null, copy: null },
      folder: '',
      fileName: `${safe}-{data}_{hora}.csv`,
      everyMinutes: null,
      runs: [],
    };
  }

  /** Opens the Tarefas tab, optionally with a new task to fill in. */
  openTasks(draft: Task | null = null) {
    const open = this.tabs.find((t) => t.kind === 'tasks') as TasksTab | undefined;
    if (open) {
      if (draft) open.draft = draft;
      this.activeTabId = open.id;
      return;
    }
    const tab: TasksTab = { id: uid('k'), kind: 'tasks', title: tr('Tarefas', 'Tasks'), connId: '', draft, selected: null };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
    void this.loadTasks();
  }

  async saveTask(t: Task) {
    const saved = await rpc('saveTask', t);
    const i = this.tasks.findIndex((x) => x.id === saved.id);
    if (i >= 0) this.tasks[i] = saved;
    else this.tasks.push(saved);
    return saved;
  }

  async deleteTask(id: string) {
    try {
      await rpc('deleteTask', { id });
      this.tasks = this.tasks.filter((t) => t.id !== id);
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async runTask(id: string, scheduled = false): Promise<TaskRun | null> {
    if (this.taskRunning[id]) return null;
    const task = this.tasks.find((t) => t.id === id);
    this.taskRunning[id] = true;
    try {
      // Every connection the task uses has to be open first.
      const job = task?.job;
      const conns = [job?.export?.id, job?.backup?.id, job?.copy?.sourceId, job?.copy?.targetId].filter((x): x is string => !!x);
      for (const c of conns) {
        if (scheduled && !this.servers[c] && this.needsPassword(c)) throw new Error(tr(`${this.conn(c)?.name ?? 'Uma conexão'} pede a senha; conecte e a tarefa roda na próxima vez`, `${this.conn(c)?.name ?? 'A connection'} asks for a password; connect and the task runs next time`));
        if (!(await this.ensureConnected(c))) throw new Error(tr(`Não deu para conectar em ${this.conn(c)?.name ?? 'uma conexão'}`, `Couldn't connect to ${this.conn(c)?.name ?? 'a connection'}`));
      }
      const d = new Date();
      const pad = (n: number) => String(n).padStart(2, '0');
      const stamp = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}-${pad(d.getMinutes())}`;
      const run = await rpc('runTask', { id, stamp, scheduled });
      const t = this.tasks.find((x) => x.id === id);
      if (t) t.runs = [run, ...t.runs].slice(0, 20);
      if (!scheduled || !run.ok) this.notify(`${task?.name ?? tr('Tarefa', 'Task')}: ${run.message}`, run.ok ? 'ok' : 'error');
      return run;
    } catch (e) {
      this.notify(`${task?.name ?? tr('Tarefa', 'Task')}: ${String((e as Error).message ?? e)}`, 'error');
      return null;
    } finally {
      this.taskRunning[id] = false;
    }
  }

  /** Runs the tasks whose interval has passed; called every half minute. */
  async tickTasks() {
    const now = Date.now();
    for (const t of this.tasks) {
      if (!t.everyMinutes || this.taskRunning[t.id]) continue;
      const last = Math.max(t.runs[0]?.at ?? 0, this.startedAt);
      if (now - last >= t.everyMinutes * 60_000) await this.runTask(t.id, true);
    }
  }

  openSessions(connId: string) {
    this.openAdmin(connId, 'sessoes');
  }

  /** Opens the table editor; `name` null starts a new table. */
  openDiagram(connId: string, schema: string) {
    const existing = this.tabs.find((t) => t.kind === 'er' && t.connId === connId && t.schema === schema);
    if (existing) {
      this.activeTabId = existing.id;
      return;
    }
    const tab: ErTab = { id: uid('e'), kind: 'er', title: tr(`Diagrama · ${schema}`, `Diagram · ${schema}`), connId, schema, model: null, views: false, loading: true, error: null };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
    void this.loadDiagram(this.tabs.find((t) => t.id === tab.id) as ErTab);
  }

  async loadDiagram(tab: ErTab) {
    tab.loading = true;
    tab.error = null;
    try {
      if (!(await this.ensureConnected(tab.connId))) throw new Error(tr('Sem conexão', 'No connection'));
      const model = await rpc('erModel', { id: tab.connId, schema: tab.schema, views: tab.views });
      const there = new Set(model.tables.map((t) => t.name));
      for (const k of this.virtualKeys) {
        if (k.connId !== tab.connId || k.schema !== tab.schema || !there.has(k.from) || !there.has(k.to)) continue;
        model.links.push({ name: tr('relação sua', 'your relation'), from: k.from, fromColumns: k.fromColumns, to: k.to, toColumns: k.toColumns, optional: true, oneToOne: false });
      }
      tab.model = model;
    } catch (e) {
      tab.error = String((e as Error).message ?? e);
    } finally {
      tab.loading = false;
    }
  }

  openDesign(connId: string, schema: string, name: string | null) {
    const existing = name && this.tabs.find((t) => t.kind === 'design' && t.connId === connId && t.schema === schema && t.original === name);
    if (existing) {
      this.activeTabId = existing.id;
      return;
    }
    const tab: DesignTab = {
      id: uid('d'),
      kind: 'design',
      title: name ? tr(`Estrutura · ${name}`, `Structure · ${name}`) : tr('Nova tabela', 'New table'),
      connId,
      schema,
      original: name,
      design: null,
      saved: '',
      loading: true,
      error: null,
    };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
    const live = this.tabs.find((t) => t.id === tab.id) as DesignTab;
    void this.loadDesign(live);
  }

  async loadDesign(tab: DesignTab) {
    tab.loading = true;
    tab.error = null;
    try {
      if (!(await this.ensureConnected(tab.connId))) throw new Error(tr('Sem conexão', 'No connection'));
      const design: TableDesign = tab.original
        ? await rpc('tableDesign', { id: tab.connId, schema: tab.schema, name: tab.original })
        : { schema: tab.schema, original: null, name: '', comment: null, columns: [], primaryKey: [], indexes: [], foreignKeys: [] };
      tab.design = design;
      tab.saved = JSON.stringify(design);
    } catch (e) {
      tab.error = String((e as Error).message ?? e);
    } finally {
      tab.loading = false;
    }
  }

  /** Closes a tab, asking first when work would be lost. */
  requestClose(id: string) {
    const t = this.tabs.find((x) => x.id === id);
    if (!t) return;
    if (t.kind === 'sql' && t.inTransaction) {
      this.confirm({
        title: tr('Transação aberta', 'Open transaction'),
        body: tr(`${t.title} tem alterações que ainda não foram confirmadas. O que faço com elas antes de fechar?`, `${t.title} has changes that have not been committed yet. What should happen to them before closing?`),
        buttons: [
          { label: tr('Confirmar e fechar', 'Commit and close'), tone: 'primary', action: async () => { if (await this.endTransaction(t, true)) this.closeTab(id); } },
          { label: tr('Desfazer e fechar', 'Roll back and close'), tone: 'danger', action: async () => { if (await this.endTransaction(t, false)) this.closeTab(id); } },
        ],
      });
      return;
    }
    if (t.kind === 'table' && editCount(t.edits) > 0) {
      const n = editCount(t.edits);
      this.confirm({
        title: tr('Alterações não salvas', 'Unsaved changes'),
        body: tr(`${t.title} tem ${n} ${n === 1 ? 'alteração que não foi salva' : 'alterações que não foram salvas'} na grade.`, `${t.title} has ${n} ${n === 1 ? 'unsaved change' : 'unsaved changes'} in the grid.`),
        buttons: [{ label: tr('Descartar e fechar', 'Discard and close'), tone: 'danger', action: () => this.closeTab(id) }],
      });
      return;
    }
    if (t.kind === 'design' && t.design && JSON.stringify(t.design) !== t.saved) {
      this.confirm({
        title: tr('Estrutura não salva', 'Unsaved structure'),
        body: tr(`${t.title} tem mudanças na estrutura que não foram salvas.`, `${t.title} has unsaved structure changes.`),
        buttons: [{ label: tr('Descartar e fechar', 'Discard and close'), tone: 'danger', action: () => this.closeTab(id) }],
      });
      return;
    }
    if (t.kind === 'sql' && t.dirty && t.filePath) {
      this.confirm({
        title: tr('Arquivo não salvo', 'Unsaved file'),
        body: tr(`${t.title} tem mudanças que não foram salvas no arquivo.`, `${t.title} has changes that were not saved to the file.`),
        buttons: [
          { label: tr('Salvar e fechar', 'Save and close'), tone: 'primary', action: async () => { if (await this.saveFile(t)) this.closeTab(id); } },
          { label: tr('Fechar sem salvar', 'Close without saving'), tone: 'danger', action: () => this.closeTab(id) },
        ],
      });
      return;
    }
    this.closeTab(id);
  }

  closeTab(id: string) {
    const i = this.tabs.findIndex((t) => t.id === id);
    if (i < 0) return;
    const t = this.tabs[i];
    if (t.kind === 'sql') void rpc('closeSession', { id: t.connId, session: t.id }).catch(() => {});
    if (t.kind === 'sql' && !t.filePath) {
      // A script closed empty is thrown away; anything else is written now.
      if (t.scriptPath && !t.sql.trim()) {
        clearTimeout(this.scriptTimers.get(t.id));
        this.scriptTimers.delete(t.id);
        const path = t.scriptPath;
        t.scriptPath = null;
        void (this.scriptQueue.get(t.id) ?? Promise.resolve()).then(async () => {
          await rpc('deleteScript', { path }).catch(() => {});
          this.scripts = this.scripts.filter((x) => x.path !== path);
        });
      } else void this.flushScript(t);
    }
    if (t.kind === 'sessions') void rpc('closeSession', { id: t.connId, session: t.id }).catch(() => {});
    if (t.kind === 'debug' && this.debugRuns[t.id]) void rpc('debugStop', { debugId: this.debugRuns[t.id] }).catch(() => {});
    const at = this.shownTabs.findIndex((x) => x.id === id);
    this.tabs.splice(i, 1);
    const left = this.shownTabs;
    if (this.activeTabId === id) this.activeTabId = left[Math.min(Math.max(at, 0), left.length - 1)]?.id ?? null;
    this.rememberOpenScripts();
  }

  // ------------------------------------------------------------ queries

  virtualKeys = $state<VirtualKey[]>(store('sonda.virtualKeys', []));
  addVirtualKey(k: VirtualKey) {
    this.virtualKeys.push(k);
    persist('sonda.virtualKeys', this.virtualKeys);
  }
  removeVirtualKey(k: VirtualKey) {
    const text = JSON.stringify(k);
    this.virtualKeys = this.virtualKeys.filter((x) => JSON.stringify(x) !== text);
    persist('sonda.virtualKeys', this.virtualKeys);
  }

  openBuilder(connId: string, schema: string) {
    const tab: BuilderTab = { id: uid('b'), kind: 'builder', title: tr('Montar consulta', 'Build a query'), connId, schema, query: { tables: [], joins: [], fields: [], distinct: false, limit: null } };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
  }

  openDashboard(id: string) {
    const open = this.tabs.find((t) => t.kind === 'dashboard' && t.board === id);
    const board = dashboards.get(id);
    if (!open && !board) return;
    const tab = open ?? ({ id: uid('p'), kind: 'dashboard', title: board!.name, connId: '', board: id } satisfies DashboardTab);
    if (!open) this.tabs.push(tab);
    this.activeTabId = tab.id;
  }

  openReport(id: string) {
    const open = this.tabs.find((t) => t.kind === 'report' && t.report === id);
    const report = reports.get(id);
    if (!open && !report) return;
    const tab = open ?? ({ id: uid('r'), kind: 'report', title: report!.name, connId: '', report: id } satisfies ReportTab);
    if (!open) this.tabs.push(tab);
    this.activeTabId = tab.id;
  }

  /** Asks for a page: for the person's queries, or for ones Claude writes. */
  newReport(connId = this.aiConnId ?? this.activeConnId ?? this.mine[0]?.id, picks: ReportQuery[] = []) {
    const c = this.conn(connId ?? picks[0]?.connId);
    this.dialog = c ? { kind: 'report', connId: c.id, picks } : { kind: 'connection', config: null };
  }
  askReport(connId: string, text: string, page?: { prompt: string; given: Given }) {
    this.activeConnId = connId;
    if (this.aiChat(connId).jobId) return this.notify(tr('O assistente ainda está respondendo. Espere ou pare a resposta.', 'The assistant is still answering. Wait, or stop the answer.'), 'error');
    this.toggleAi(true);
    void this.askAi(connId, text, page);
  }
  changeReport(id: string) {
    const r = reports.get(id);
    const connId = r?.queries.find((q) => this.conn(q.connId))?.connId;
    if (!r || !connId) return;
    this.confirm({
      title: tr(`Mudar ${r.name}`, `Change ${r.name}`),
      body: tr('Diga ao Claude o que mudar. O relatório de agora só muda quando você aceitar a resposta.', 'Tell Claude what to change. The current report only changes when you accept the answer.') + (r.locked ? tr(' As suas consultas não mudam.', " Your queries don't change.") : ''),
      input: { label: tr('O que mudar', 'What to change'), value: '', long: true },
      choice: { label: tr('Estilo', 'Style'), value: '', alone: true, options: [{ id: '', label: tr('Manter', 'Keep'), hint: tr('o visual de agora', 'the current look') }, ...reportStyles()] },
      buttons: [
        {
          label: tr('Pedir ao Claude', 'Ask Claude'),
          tone: 'primary',
          action: (what, style) => {
            const ask = tr(`Mude a página HTML deste relatório: ${what || 'só o visual'}`, `Change the HTML page of this report: ${what || 'only the look'}`) + inStyle(style);
            const page = (queries: { name: string; sql: string }[]) => `\n\n\`\`\`html\n${writeDraft({ title: r.name, queries, html: r.html })}\n\`\`\``;
            if (!r.locked) return this.askReport(connId, ask + page(r.queries));
            const queries = $state.snapshot(r.queries);
            this.askReport(connId, ask, { prompt: `${ask}\n\n${queries.map((q) => `${q.name}: ${q.title ?? q.name}\n\`\`\`sql\n${q.sql}\n\`\`\``).join('\n\n')}${page(queries.map((q) => ({ name: q.name, sql: '' })))}`, given: { queries, report: r.id } });
          },
        },
      ],
    });
  }

  newDashboard() {
    this.confirm({
      title: tr('Novo painel', 'New dashboard'),
      body: tr('Junta gráficos e números de várias consultas, atualizados sozinhos.', 'Puts together charts and numbers from several queries, refreshed by themselves.'),
      input: { label: tr('Nome', 'Name'), value: '' },
      buttons: [{ label: tr('Criar', 'Create'), tone: 'primary', action: (name) => this.openDashboard(dashboards.create(name).id) }],
    });
  }

  clearHistory() {
    this.history = [];
    persist('sonda.history', []);
  }

  openGit() {
    const open = this.tabs.find((t) => t.kind === 'git');
    if (open) return void (this.activeTabId = open.id);
    const tab: GitTab = { id: uid('g'), kind: 'git', title: tr('Versões', 'Versions'), connId: '' };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
  }

  openHistory(connId = '') {
    const open = this.tabs.find((t) => t.kind === 'history') as HistoryTab | undefined;
    if (open) {
      open.connId = connId;
      this.activeTabId = open.id;
      return open;
    }
    const tab: HistoryTab = { id: uid('h'), kind: 'history', title: tr('Histórico', 'History'), connId, filter: '', onlyErrors: false };
    this.tabs.push(tab);
    this.activeTabId = tab.id;
    return tab;
  }

  /**
   * In production, what reaches a whole table is only confirmed by typing its
   * name; with several, the name of the connection. Undefined asks nothing.
   */
  typeToConfirm(connId: string, wiped: string[]): ConfirmDialog['input'] {
    if (!wiped.length || !this.isProduction(connId)) return undefined;
    const match = wiped.length === 1 ? wiped[0] : (this.conn(connId)?.name ?? wiped[0]);
    return { label: tr(`Isto atinge tudo em ${wiped.join(', ')}. Digite ${match} para confirmar`, `This reaches everything in ${wiped.join(', ')}. Type ${match} to confirm`), value: '', match };
  }

  /** In production, shows the SQL that changes something and waits for a yes. */
  async mayChange(connId: string, sql: string): Promise<boolean> {
    const c = this.conn(connId);
    if (!c || !this.isProduction(connId)) return true;
    if (await rpc('onlyReads', { sql, dialect: c.driver })) return true;
    const wiped = await rpc('wipes', { sql, dialect: c.driver });
    return new Promise((resolve) => {
      this.confirm({
        title: tr(`Alterar ${c.name}?`, `Change ${c.name}?`),
        body: c.environment === 'production' ? tr('Esta conexão está marcada como produção.', 'This connection is marked as production.') : tr('Ela junta um banco de produção em que se pode gravar.', 'It joins a production database that can be written to.'),
        input: this.typeToConfirm(connId, wiped),
        sql: sql.trim(),
        buttons: [{ label: tr('Rodar em produção', 'Run in production'), tone: 'danger', action: () => resolve(true) }],
        cancel: () => resolve(false),
      });
    });
  }

  remember(item: HistoryItem) {
    if (this.history[0]?.sql === item.sql && this.history[0]?.connId === item.connId) this.history.shift();
    this.history.unshift(item);
    if (this.history.length > 2000) this.history.length = 2000;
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
  sqlSchema(tab: { connId: string; schema?: string | null }): string | undefined {
    if (tab.schema) return tab.schema;
    const list = this.schemas[tab.connId];
    if (!list) return undefined;
    const info = this.servers[tab.connId];
    return (list.find((s) => s.name === info?.database && !s.system) ?? list.find((s) => s.name === 'public') ?? list.find((s) => !s.system))?.name;
  }

  /** Asks for the values of ${name} and :name variables; null when cancelled. */
  askVariables(names: string[]): Promise<Record<string, string> | null> {
    return new Promise((resolve) => {
      const values: Record<string, string> = {};
      for (const n of names) values[n] = this.variables[n] ?? '';
      this.dialog = { kind: 'variables', names, values, resolve };
    });
  }

  async run(tab: SqlTab, mode: 'current' | 'all' | 'selection', cursor: number, selection?: { from: number; to: number; text: string }) {
    if (tab.running) return;
    if (!(await this.ensureConnected(tab.connId))) return;
    const dialect = this.conn(tab.connId)?.driver ?? 'postgres';
    let params: { sql: string; mode: string; base: number; cursor: number } =
      mode === 'selection' && selection
        ? { sql: selection.text, mode: 'all', base: selection.from, cursor: 0 }
        : { sql: tab.sql, mode, cursor, base: 0 };
    if (commands(tab.sql, dialect).length) return this.runScript(tab, mode, cursor, dialect, selection);
    // Variables: only the statement that runs is asked about.
    if (mode === 'current') {
      const stmts = await rpc('split', { sql: tab.sql, dialect });
      const cur = stmts.find((s) => cursor >= s.start && cursor <= s.end + 1) ?? [...stmts].reverse().find((s) => s.start <= cursor) ?? stmts[0];
      if (cur && findVariables(cur.text, dialect).length) params = { sql: cur.text, mode: 'all', base: cur.start, cursor: 0 };
    }
    const names = findVariables(params.sql, dialect);
    if (names.length) {
      const values = await this.askVariables(names);
      if (!values) return;
      this.rememberVariables(values);
      params = { ...params, sql: substituteVariables(params.sql, values, dialect) };
    }
    let runs = params.sql;
    if (params.mode === 'current' && this.isProduction(tab.connId)) {
      const stmts = await rpc('split', { sql: runs, dialect });
      const at = params.cursor;
      runs = (stmts.find((s) => at >= s.start && at <= s.end + 1) ?? [...stmts].reverse().find((s) => s.start <= at) ?? stmts[0])?.text ?? runs;
    }
    if (!(await this.mayChange(tab.connId, runs))) return;
    tab.running = true;
    tab.startedAt = performance.now();
    tab.lastMode = mode;
    try {
      const r = await rpc('query', {
        id: tab.connId,
        session: tab.id,
        schema: this.sqlSchema(tab),
        limit: this.rowLimit,
        manualCommit: tab.manualCommit,
        ...params,
      });
      this.showResults(tab, r.results, r.inTransaction);
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.running = false;
    }
  }

  private showResults(tab: SqlTab, results: ResultSet[], inTransaction: boolean) {
    tab.inTransaction = inTransaction;
    tab.plan = null;
    // The same query run again keeps the way it was shown.
    const before = new Map(tab.results.map((x) => [x.statement, x]));
    const pinned = tab.results.filter((x) => x.pinned);
    for (const x of pinned) x.start = -1;
    const fresh = results.map((x): ShownResult => ({ ...x, view: before.get(x.statement)?.view, chart: before.get(x.statement)?.chart, computed: before.get(x.statement)?.computed }));
    tab.results = [...pinned, ...fresh];
    const firstError = fresh.findIndex((x) => x.error);
    const rows = fresh.map((x) => x.isQuery).lastIndexOf(true);
    tab.activeResult = pinned.length + (firstError >= 0 ? firstError : rows >= 0 ? rows : Math.max(0, fresh.length - 1));
    for (const x of results) if (!/^@/.test(x.statement)) this.remember({ sql: x.statement, connId: tab.connId, at: Date.now(), ms: x.durationMs, ok: !x.error, ...(x.error ? { error: x.error.message } : {}) });
    if (results.some((x) => !x.error && !x.isQuery)) this.refreshTreeAfterChange(tab.connId, results);
  }

  /** Text for `@include`: a saved script, or a file of this computer. */
  async includedScript(path: string, from: string | null): Promise<{ name: string; text: string }> {
    const folder = from?.replace(/[^/\\]*$/, '') ?? '';
    const wanted = /\.\w+$/.test(path) ? path : `${path}.sql`;
    const absolute = /^(\/|~|[A-Za-z]:[\\/])/.test(wanted);
    // `../x.sql` beside a saved script
    const clean = (p: string) => p.split('/').reduce<string[]>((l, x) => (x === '..' ? l.slice(0, -1) : x === '.' || !x ? l : [...l, x]), []).join('/');
    const known = (p: string) => this.scripts.find((s) => s.path === clean(p))?.path;
    const saved = absolute ? undefined : (known(folder + wanted) ?? known(wanted));
    if (saved) return { name: saved, text: await rpc('readScript', { path: saved }) };
    const file = absolute ? wanted : folder + wanted;
    if (!/^(\/|~|[A-Za-z]:[\\/])/.test(file)) throw new Error(tr(`Não achei o script ${path}. Use o nome de um script salvo ou o caminho completo de um arquivo.`, `Couldn't find the script ${path}. Use the name of a saved script or the full path of a file.`));
    return { name: file, text: await readSqlFile(file) };
  }

  /** A script with @set, @include, @export or @echo: one step at a time, in the same session. */
  private async runScript(tab: SqlTab, mode: 'current' | 'all' | 'selection', cursor: number, dialect: Dialect, selection?: { from: number; to: number; text: string }) {
    const split = (sql: string) => rpc('split', { sql, dialect });
    const before = tab.results;
    try {
      let steps = await plan(mode === 'selection' && selection ? selection.text : tab.sql, mode === 'selection' && selection ? selection.from : 0, {
        dialect,
        split,
        read: (path, from) => this.includedScript(path, from),
        ask: async (names) => {
          const values = await this.askVariables(names);
          if (values) this.rememberVariables(values);
          return values;
        },
      }, tab.scriptPath ?? tab.filePath, mode === 'current' ? cursor : undefined);
      if (!steps) return;
      if (!steps.length) return this.notify(tr('Não há o que rodar aqui: @set vale para os comandos abaixo dele.', 'Nothing to run here: @set applies to the statements below it.'), 'info');
      const sql = steps.flatMap((s) => (s.kind === 'echo' ? [] : [s.sql.trim().replace(/;$/, '')])).join(';\n');
      if (sql && !(await this.mayChange(tab.connId, sql))) return;
      tab.running = true;
      tab.startedAt = performance.now();
      tab.lastMode = mode;
      const results: ResultSet[] = [];
      let open = tab.inTransaction;
      for (const s of steps) {
        if (s.kind === 'sql') {
          const r = await rpc('query', { id: tab.connId, session: tab.id, schema: this.sqlSchema(tab), limit: this.rowLimit, manualCommit: tab.manualCommit, sql: s.sql, mode: 'all', base: s.at, cursor: 0 });
          open = r.inTransaction;
          // Inside another file, what can be marked in this one is its @include line.
          results.push(...(s.inside ? r.results.map((x) => ({ ...x, start: s.at, end: s.end, error: x.error && { ...x.error, position: null } })) : r.results));
          if (r.results.some((x) => x.error)) break;
        } else {
          const r = await this.commandResult(tab, s);
          results.push(r);
          if (r.error) break;
        }
        // Each step shows up as soon as it is ready.
        if (tab.results === before || steps.length > 1) tab.results = [...tab.results.filter((x) => x.pinned), ...results];
        tab.activeResult = tab.results.length - 1;
      }
      this.showResults(tab, results, open);
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.running = false;
    }
  }

  /** What `@echo` and `@export` leave in the output. */
  private async commandResult(tab: SqlTab, s: Exclude<Step, { kind: 'sql' }>): Promise<ResultSet> {
    const t = performance.now();
    const out: ResultSet = { statement: s.kind === 'echo' ? `@echo ${s.text}` : `@export ${s.path}`, start: s.at, end: s.end, columns: [], rows: [], rowsAffected: null, truncated: false, offset: 0, durationMs: 0, error: null, isQuery: false, messages: s.kind === 'echo' ? [s.text] : [] };
    if (s.kind === 'export')
      try {
        out.messages = [await exportTo({ id: tab.connId, sql: s.sql, schema: this.sqlSchema(tab) ?? null }, s.path)];
      } catch (e) {
        out.error = { message: String((e as Error).message ?? e), code: null, detail: null, hint: null, position: null };
      }
    out.durationMs = performance.now() - t;
    return out;
  }

  private refreshTreeAfterChange(connId: string, results: ResultSet[]) {
    const ddl = results.some((r) => /^\s*(create|drop|alter)\b/i.test(r.statement));
    if (!ddl) return;
    for (const k of Object.keys(this.objects)) if (k.startsWith(connId + '|')) void this.loadObjects(connId, k.slice(connId.length + 1), true);
  }

  async loadMore(tab: SqlTab) {
    const rs = tab.results[tab.activeResult];
    if (!rs || !rs.truncated || tab.running) return;
    // Asking for the next rows runs the statement again.
    if (!(await rpc('onlyReads', { sql: rs.statement, dialect: this.conn(tab.connId)?.driver ?? 'postgres' }))) {
      this.notify(tr('Este comando pode alterar dados, então não roda de novo sozinho. Aumente as linhas por consulta e rode outra vez.', "This command may change data, so it doesn't run again by itself. Raise the rows per query and run it once more."), 'info');
      return;
    }
    tab.running = true;
    try {
      const r = await rpc('query', {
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

  /** Commits or rolls back the editor's open transaction. */
  async endTransaction(tab: SqlTab, commit: boolean) {
    try {
      await rpc('endTransaction', { id: tab.connId, session: tab.id, commit });
      tab.inTransaction = false;
      this.notify(commit ? tr('Alterações confirmadas', 'Changes committed') : tr('Alterações desfeitas', 'Changes rolled back'), 'ok');
      return true;
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
      return false;
    }
  }

  /** Switches between auto and manual commit, settling an open transaction first. */
  setManualCommit(tab: SqlTab, on: boolean) {
    if (!on && tab.inTransaction) {
      this.confirm({
        title: tr('Transação aberta', 'Open transaction'),
        body: tr('Para voltar ao modo automático, escolha o que fazer com as alterações em andamento.', 'To go back to automatic mode, choose what to do with the changes in progress.'),
        buttons: [
          { label: tr('Confirmar', 'Commit'), tone: 'primary', action: async () => { if (await this.endTransaction(tab, true)) tab.manualCommit = false; } },
          { label: tr('Desfazer', 'Roll back'), tone: 'danger', action: async () => { if (await this.endTransaction(tab, false)) tab.manualCommit = false; } },
        ],
      });
      return;
    }
    tab.manualCommit = on;
  }

  async explain(tab: SqlTab, statement: string, analyze: boolean) {
    const dialect = this.conn(tab.connId)?.driver ?? 'postgres';
    if (!(await this.ensureConnected(tab.connId))) return;
    const body = statement.trim().replace(/;\s*$/, '');
    // Oracle and SQL Server need more than one statement to show a plan.
    const several = dialect === 'oracle' || dialect === 'sqlserver';
    tab.running = true;
    tab.startedAt = performance.now();
    try {
      const r = await rpc('query', { id: tab.connId, session: tab.id, schema: this.sqlSchema(tab), sql: explainSql(dialect, body, analyze), mode: several ? 'all' : 'exact', limit: 5000 });
      const rs = r.results.find((x) => x.error) ?? r.results.find((x) => x.isQuery) ?? r.results[0];
      if (rs?.error) {
        tab.results = r.results;
        tab.activeResult = 0;
        tab.plan = null;
      } else if (rs) tab.plan = { statement: body, dialect, result: rs };
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.running = false;
    }
  }

  async openFile(tab?: SqlTab) {
    const { openSqlFile } = await import('../api');
    try {
      const f = await openSqlFile();
      if (!f) return;
      const target = tab && !tab.sql.trim() ? tab : this.newSqlTab();
      if (!target) return;
      const live = this.tabs.find((t) => t.id === target.id) as SqlTab;
      live.sql = f.text;
      live.title = f.name;
      live.filePath = f.path;
      live.dirty = false;
      return live;
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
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
      this.notify(r.path ? tr(`Salvo em ${r.path}`, `Saved to ${r.path}`) : tr(`${r.name} baixado`, `${r.name} downloaded`), 'ok');
      return true;
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
      return false;
    }
  }

  async cancel(tab: SqlTab) {
    try {
      await rpc('cancel', { id: tab.connId, session: tab.id });
      this.notify(tr('Pedido de cancelamento enviado', 'Cancel request sent'));
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async exportResult(connId: string, rs: ResultSet, format: ExportFormat, name = tr('resultado', 'result'), schema?: string, table?: string) {
    try {
      const msg = await exportFile({ id: connId, sql: rs.statement, schema: schema ?? null, format, table: table ?? null }, name);
      if (msg) this.notify(msg, 'ok');
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    }
  }

  // ------------------------------------------------------------ table tabs

  tableSql(tab: TableTab) {
    const driver = this.conn(tab.connId)?.driver;
    const q = qualified(tab.schema, tab.name, driver);
    let sql = `SELECT * FROM ${q}`;
    if (tab.where.trim()) sql += `\nWHERE ${tab.where.trim()}`;
    if (tab.sort.length) sql += `\nORDER BY ${tab.sort.map((s) => `${quoteIdent(s.col, driver)} ${s.dir === 1 ? 'ASC' : 'DESC'}`).join(', ')}`;
    else if (tab.orderBy.trim()) sql += `\nORDER BY ${tab.orderBy.trim()}`;
    else if (driver !== 'clickhouse' && tab.details?.columns.some((c) => c.primaryKey)) {
      // Keeps rows in place after an edit and makes "load more" page without repeats.
      sql += `\nORDER BY ${tab.details.columns.filter((c) => c.primaryKey).map((c) => quoteIdent(c.name, driver)).join(', ')}`;
    } else if (driver === 'clickhouse') {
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
      if (withData && !CODE_KINDS.includes(tab.objKind)) await this.loadTableData(tab);
    } catch (e) {
      tab.error = String((e as Error).message ?? e);
    } finally {
      tab.loading = false;
    }
  }

  /** Reloads the data tab after a filter or sort change. */
  async reloadTableData(tab: TableTab) {
    tab.loading = true;
    try {
      await this.loadTableData(tab);
    } catch (e) {
      this.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.loading = false;
    }
  }

  async loadTableData(tab: TableTab, append = false) {
    if (!append) tab.edits = noEdits();
    const offset = append && tab.data ? tab.data.offset + tab.data.rows.length : 0;
    const r = await rpc('query', {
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
  // ------------------------------------------------------------ assistant

  /** The connection the assistant talks about: the active tab's, or the one picked. */
  get aiConnId(): string | null {
    const t = this.activeTab;
    if (t?.kind === 'report') return reports.get(t.report)?.queries.find((q) => this.conn(q.connId))?.connId ?? this.activeConnId ?? null;
    return t?.connId ?? this.activeConnId ?? null;
  }

  /** Tells the details panel how to read the selection of a tab, while the tab is open. */
  pickFrom(tabId: string, read: () => CellPick | null) {
    this.picks.set(tabId, read);
    return () => void this.picks.delete(tabId);
  }

  /** The panel on the right that fits the open tab. Details follow only what has rows or columns. */
  get shownPanel(): RightPanel {
    if (this.rightPanel === 'details' && !['sql', 'table'].includes(this.activeTab?.kind ?? '')) return null;
    return this.rightPanel;
  }

  toggleDetails() {
    this.showPanel(this.shownPanel === 'details' ? null : 'details');
  }

  get aiOpen() {
    return this.rightPanel === 'assistant';
  }

  showPanel(panel: RightPanel) {
    if (panel === 'assistant') return this.toggleAi(true);
    this.rightPanel = panel;
    persist('sonda.rightPanel', panel);
  }

  toggleAi(open = !this.aiOpen) {
    this.rightPanel = open ? 'assistant' : null;
    persist('sonda.rightPanel', this.rightPanel);
    if (open) {
      if (!this.aiStatus) void this.loadAiStatus();
      this.aiFocus++;
    }
  }

  async loadAiStatus() {
    try {
      this.aiStatus = await rpc('aiStatus', {});
    } catch (e) {
      this.aiStatus = { found: false, path: null, version: null, problem: String((e as Error).message ?? e), config: {} };
    }
  }

  async saveAiConfig(claudePath: string, model: string) {
    this.aiStatus = await rpc('saveAiConfig', { claudePath: claudePath || undefined, model: model || undefined });
  }

  async loadKnowledge(connId: string) {
    this.aiKnowledge[connId] = await rpc('aiKnowledge', { id: connId });
    return this.aiKnowledge[connId];
  }

  async saveKnowledge(connId: string, k: Knowledge) {
    this.aiKnowledge[connId] = await rpc('saveAiKnowledge', { id: connId, knowledge: k });
  }

  aiChat(connId: string): AiChat {
    if (!this.aiChats[connId]) this.aiChats[connId] = { messages: [], sessionId: null, jobId: null };
    return this.aiChats[connId];
  }

  private saveChats() {
    // Keep the last messages of each conversation, without the work in progress.
    const out: Record<string, AiChat> = {};
    for (const [id, c] of Object.entries(this.aiChats)) {
      out[id] = { messages: c.messages.filter((m) => !m.running).slice(-60), sessionId: c.sessionId, pageOnly: c.pageOnly, jobId: null };
    }
    persist('sonda.aiChats', out);
  }

  newAiChat(connId: string) {
    const c = this.aiChat(connId);
    if (c.jobId) void this.stopAi(connId);
    this.aiChats[connId] = { messages: [], sessionId: null, jobId: null };
    this.saveChats();
  }

  /** Runs one turn and fills `msg` as the answer arrives. */
  private async aiRun(
    connId: string,
    prompt: string,
    msg: AiMessage,
    opts: { sqlOnly?: boolean; pageOnly?: boolean; sessionId?: string | null; schema?: string | null } = {},
  ): Promise<{ sessionId: string | null; failed: boolean }> {
    const schema = opts.schema ?? this.currentSchema(connId);
    if (this.servers[connId] === undefined) await this.ensureConnected(connId);
    let jobId: string;
    try {
      ({ jobId } = await rpc('aiAsk', { id: connId, schema: schema ?? undefined, prompt, sessionId: opts.sessionId ?? undefined, sqlOnly: opts.sqlOnly, pageOnly: opts.pageOnly }));
    } catch (e) {
      msg.events = [{ kind: 'error', text: String((e as Error).message ?? e) }];
      msg.running = false;
      return { sessionId: opts.sessionId ?? null, failed: true };
    }
    const chat = opts.sqlOnly ? null : this.aiChat(connId);
    if (chat) chat.jobId = jobId;
    let from = 0;
    let sessionId = opts.sessionId ?? null;
    for (;;) {
      await new Promise((r) => setTimeout(r, 160));
      let r;
      try {
        r = await rpc('aiPoll', { jobId, from });
      } catch (e) {
        msg.events = [...(msg.events ?? []), { kind: 'error', text: String((e as Error).message ?? e) }];
        break;
      }
      // The last text keeps growing; the answer resends it from `from`.
      msg.events = [...(msg.events ?? []).slice(0, from), ...r.events];
      from = r.next;
      if (r.sessionId) sessionId = r.sessionId;
      if (r.done) break;
    }
    msg.running = false;
    if (chat) chat.jobId = null;
    return { sessionId, failed: (msg.events ?? []).some((e) => e.kind === 'error') };
  }

  /** The schema the person is looking at for this connection. */
  currentSchema(connId: string): string | null {
    const t = this.activeTab;
    if (t && t.connId === connId) {
      if (t.kind === 'sql') return this.sqlSchema(t) ?? null;
      if ('schema' in t && typeof t.schema === 'string') return t.schema;
    }
    const list = this.schemas[connId] ?? [];
    return list.find((s) => !s.system)?.name ?? null;
  }

  /** Sends a message in the panel's conversation. */
  /** With `page`, the message says more than what is shown, and is about the person's own queries. */
  async askAi(connId: string, text: string, page?: { prompt: string; given: Given }) {
    const prompt = text.trim();
    const chat = this.aiChat(connId);
    if (!prompt || chat.jobId) return;
    chat.messages.push({ role: 'user', text: prompt, at: Date.now(), ...(page && { given: page.given }) });
    chat.messages.push({ role: 'assistant', events: [], running: true, at: Date.now() });
    const msg = chat.messages[chat.messages.length - 1];
    // A page for given queries starts apart: what the conversation read before stays out of it.
    const r = await this.aiRun(connId, page?.prompt ?? prompt, msg, page ? { pageOnly: true } : { sessionId: chat.sessionId, pageOnly: chat.pageOnly });
    if (page) chat.pageOnly = true;
    // A conversation Claude Code no longer has starts over.
    if (r.failed && chat.sessionId && (msg.events ?? []).some((e) => e.text.includes(tr('Comece uma conversa nova', 'Start a new conversation')))) chat.sessionId = null;
    else chat.sessionId = r.sessionId;
    this.saveChats();
  }

  async stopAi(connId: string) {
    const id = this.aiChats[connId]?.jobId;
    if (id) await rpc('aiCancel', { jobId: id }).catch(() => {});
  }

  /** Opens the panel with a query from the editor ready to ask about. */
  aiAbout(connId: string, sql: string, question = '') {
    const block = '```sql\n' + sql.trim() + '\n```\n';
    this.aiDraft[connId] = question ? `${question}\n\n${block}` : `${block}\n`;
    this.toggleAi(true);
  }

  /** Asks about a failed statement straight away. */
  explainError(connId: string, sql: string, error: string) {
    this.toggleAi(true);
    void this.askAi(connId, tr(`Este comando deu erro:\n\n\`\`\`sql\n${sql.trim()}\n\`\`\`\n\nErro: ${error}\n\nO que está errado e como corrigir?`, `This command gave an error:\n\n\`\`\`sql\n${sql.trim()}\n\`\`\`\n\nError: ${error}\n\nWhat is wrong and how do I fix it?`));
  }

  /** Puts SQL from the assistant into the active editor of that connection, or a new one. */
  useAiSql(connId: string, sql: string, where: 'insert' | 'new') {
    const t = this.activeTab;
    if (where === 'insert' && t && t.kind === 'sql' && t.connId === connId) {
      t.aiInsert = sql;
      return;
    }
    this.newSqlTab(connId, sql, this.currentSchema(connId));
  }

  /** The editor's `@ai`: writes the SQL for a request. Resolves to the SQL, or null. */
  async aiSql(connId: string, request: string, schema: string | null): Promise<{ sql: string | null; message: string | null }> {
    const msg: AiMessage = { role: 'assistant', events: [], running: true, at: Date.now() };
    await this.aiRun(connId, request, msg, { sqlOnly: true, schema });
    const text = (msg.events ?? []).filter((e) => e.kind === 'text').map((e) => e.text).join('');
    const err = (msg.events ?? []).find((e) => e.kind === 'error');
    return { sql: firstSql(text) ?? (err ? null : text.trim() || null), message: err?.text ?? null };
  }

}

/** The folder of a project's scripts: the same rule as `safe_name` in the backend. */
export const projectFolder = (name: string) => [...name.replace(/[\\/:*?"<>|\p{Cc}]/gu, '-').trim().replace(/^\.+/, '').trim()].slice(0, 80).join('') || 'Scripts';

function loadSettings(): Settings {
  const s = store<Partial<Settings>>('sonda.settings', {});
  const old = store<string | null>('sonda.theme', null);
  return {
    theme: s.theme ?? (old === 'light' ? 'dia' : DEFAULT_THEME),
    editorFont: s.editorFont ?? 13.5,
    gridFont: s.gridFont ?? 12.5,
    density: s.density ?? 'normal',
    rowLimit: s.rowLimit ?? store('sonda.rowLimit', 1000),
    manualCommit: s.manualCommit ?? false,
    toolsFolder: s.toolsFolder ?? '',
    shortcuts: s.shortcuts ?? {},
  };
}

export const app = new AppState();

export function formatCount(n: number | null | undefined) {
  if (n === null || n === undefined) return '';
  if (n >= 1_000_000) return `${(n / 1_000_000).toLocaleString(locale, { maximumFractionDigits: 1 })} mi`;
  if (n >= 10_000) return tr(`${Math.round(n / 1000).toLocaleString(locale)} mil`, `${Math.round(n / 1000).toLocaleString(locale)}K`);
  return n.toLocaleString(locale);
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
  return `${v.toLocaleString(locale, { maximumFractionDigits: v < 10 ? 1 : 0 })} ${u[i]}`;
}

export function formatMs(ms: number) {
  if (ms < 1) return '<1 ms';
  if (ms < 1000) return `${Math.round(ms)} ms`;
  return `${(ms / 1000).toLocaleString(locale, { maximumFractionDigits: 2 })} s`;
}
