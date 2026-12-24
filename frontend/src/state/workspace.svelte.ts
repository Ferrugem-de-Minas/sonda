/** The tabs: opening, finding and closing them. */
import { traits } from '../lib/traits';
import { rpc } from '../api';
import type { Task } from '../api/generated/Task';
import { CODE_KINDS } from '../lib/dialects.svelte';
import { tr } from '../lib/i18n';
import { catalog } from './catalog.svelte';
import { connections } from './connections.svelte';
import { dashboards } from './dashboards.svelte';
import { library } from './library.svelte';
import { loader } from './loader.svelte';
import { prefs } from './prefs.svelte';
import { projects } from './projects.svelte';
import { reports } from './reports.svelte';
import { runner } from './runner.svelte';
import { uid } from './storage';
import { tasks } from './tasks.svelte';
import { editCount, noEdits, type AdminView, type BuilderTab, type CompareTab, type DashboardTab, type DebugTab, type DesignTab, type ErTab, type GitTab, type HistoryTab, type ReportTab, type SearchTab, type SessionsTab, type SqlTab, type Tab, type TableTab, type TasksTab } from './types';
import { ui } from './ui.svelte';

class Workspace {
  tabs = $state<Tab[]>([]);
  activeTabId = $state<string | null>(null);
  get activeTab(): Tab | null {
    return this.tabs.find((t) => t.id === this.activeTabId) ?? null;
  }

  /** What a name of the SQL means: its table, view or routine, in the schema of the editor or in the one written. */
  async openDefinition(connId: string, schema: string | undefined, names: string[]) {
    if (!(await connections.ensureConnected(connId))) return;
    const name = names[names.length - 1];
    const written = names.slice(0, -1).join('.');
    const places = written ? [written, ...(catalog.schemas[connId] ?? []).map((s) => s.name).filter((s) => s.toLowerCase() === written.toLowerCase() || s.toLowerCase().endsWith(`.${written.toLowerCase()}`))] : [schema, ...(catalog.schemas[connId] ?? []).filter((s) => !s.system).map((s) => s.name)];
    for (const place of new Set(places)) {
      if (!place || !(catalog.schemas[connId] ?? []).some((s) => s.name === place)) continue;
      await catalog.loadObjects(connId, place);
      const list = catalog.objects[`${connId}|${place}`];
      const o = Array.isArray(list) ? (list.find((x) => x.name === name) ?? list.find((x) => x.name.toLowerCase() === name.toLowerCase())) : undefined;
      if (o) return this.openTable(connId, place, o.name, o.kind);
    }
    ui.notify(tr(`Não encontrei ${names.join('.')}.`, `Couldn't find ${names.join('.')}.`), 'info');
  }

  newSqlTab(connId: string | null = connections.activeId, sql = '', schema: string | null = null) {
    const id = connId ?? projects.mine[0]?.id;
    if (!id) {
      ui.dialog = { kind: 'connection', config: null };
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
      manualCommit: (connections.get(id)?.manualCommit ?? prefs.settings.manualCommit) && traits(connections.get(id)?.driver).transactions,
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
    library.noteOpened({ connId, schema, name, kind: objKind });
    const existing = this.tabs.find((t) => t.kind === 'table' && t.connId === connId && t.schema === schema && t.name === name) as TableTab | undefined;
    if (existing) {
      this.activeTabId = existing.id;
      if (where && existing.where !== where) {
        if (editCount(existing.edits) > 0) {
          ui.notify(tr(`${name} tem alterações não salvas; salve ou descarte antes de filtrar.`, `${name} has unsaved changes; save or discard them before filtering.`), 'error');
          return;
        }
        existing.where = where;
        void loader.reloadTableData(existing);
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
    void loader.refreshTable(live, !routine);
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
      title: tr(`Administração · ${connections.get(connId)?.name ?? ''}`, `Administration · ${connections.get(connId)?.name ?? ''}`),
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
    const tab: SearchTab = { id: uid('b'), kind: 'search', title: tr(`Busca · ${connections.get(connId)?.name ?? ''}`, `Search · ${connections.get(connId)?.name ?? ''}`), connId, schema, mode };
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
    const other = connections.all.find((c) => c.id !== connId && c.driver === connections.get(connId)?.driver) ?? connections.all.find((c) => c.id !== connId);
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

  /** The debugging run of each debugger tab, to stop it when the tab closes. */
  debugRuns: Record<string, string> = {};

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
    void tasks.load();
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
    void loader.loadDiagram(this.tabs.find((t) => t.id === tab.id) as ErTab);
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
    void loader.loadDesign(live);
  }

  /** Closes a tab, asking first when work would be lost. */
  requestClose(id: string) {
    const t = this.tabs.find((x) => x.id === id);
    if (!t) return;
    if (t.kind === 'sql' && t.inTransaction) {
      ui.confirm({
        title: tr('Transação aberta', 'Open transaction'),
        body: tr(`${t.title} tem alterações que ainda não foram confirmadas. O que faço com elas antes de fechar?`, `${t.title} has changes that have not been committed yet. What should happen to them before closing?`),
        buttons: [
          { label: tr('Confirmar e fechar', 'Commit and close'), tone: 'primary', action: async () => { if (await runner.endTransaction(t, true)) this.closeTab(id); } },
          { label: tr('Desfazer e fechar', 'Roll back and close'), tone: 'danger', action: async () => { if (await runner.endTransaction(t, false)) this.closeTab(id); } },
        ],
      });
      return;
    }
    if (t.kind === 'table' && editCount(t.edits) > 0) {
      const n = editCount(t.edits);
      ui.confirm({
        title: tr('Alterações não salvas', 'Unsaved changes'),
        body: tr(`${t.title} tem ${n} ${n === 1 ? 'alteração que não foi salva' : 'alterações que não foram salvas'} na grade.`, `${t.title} has ${n} ${n === 1 ? 'unsaved change' : 'unsaved changes'} in the grid.`),
        buttons: [{ label: tr('Descartar e fechar', 'Discard and close'), tone: 'danger', action: () => this.closeTab(id) }],
      });
      return;
    }
    if (t.kind === 'design' && t.design && JSON.stringify(t.design) !== t.saved) {
      ui.confirm({
        title: tr('Estrutura não salva', 'Unsaved structure'),
        body: tr(`${t.title} tem mudanças na estrutura que não foram salvas.`, `${t.title} has unsaved structure changes.`),
        buttons: [{ label: tr('Descartar e fechar', 'Discard and close'), tone: 'danger', action: () => this.closeTab(id) }],
      });
      return;
    }
    if (t.kind === 'sql' && t.dirty && t.filePath) {
      ui.confirm({
        title: tr('Arquivo não salvo', 'Unsaved file'),
        body: tr(`${t.title} tem mudanças que não foram salvas no arquivo.`, `${t.title} has changes that were not saved to the file.`),
        buttons: [
          { label: tr('Salvar e fechar', 'Save and close'), tone: 'primary', action: async () => { if (await library.saveFile(t)) this.closeTab(id); } },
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
    if (t.kind === 'sql' && !t.filePath) library.scriptClosed(t);
    if (t.kind === 'sessions') void rpc('closeSession', { id: t.connId, session: t.id }).catch(() => {});
    if (t.kind === 'debug' && this.debugRuns[t.id]) void rpc('debugStop', { debugId: this.debugRuns[t.id] }).catch(() => {});
    const at = projects.shownTabs.findIndex((x) => x.id === id);
    this.tabs.splice(i, 1);
    const left = projects.shownTabs;
    if (this.activeTabId === id) this.activeTabId = left[Math.min(Math.max(at, 0), left.length - 1)]?.id ?? null;
    library.rememberOpenScripts();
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

  newDashboard() {
    ui.confirm({
      title: tr('Novo painel', 'New dashboard'),
      body: tr('Junta gráficos e números de várias consultas, atualizados sozinhos.', 'Puts together charts and numbers from several queries, refreshed by themselves.'),
      input: { label: tr('Nome', 'Name'), value: '' },
      buttons: [{ label: tr('Criar', 'Create'), tone: 'primary', action: (name) => this.openDashboard(dashboards.create(name).id) }],
    });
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
}

export const workspace = new Workspace();
