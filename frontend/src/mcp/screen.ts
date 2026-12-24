/** The assistant, the tabs and the preferences of the app. */
import { invoke } from '@tauri-apps/api/core';
import { rpc } from '../api';
import { tr } from '../lib/i18n';
import { compile, withComputed, type ComputedColumn } from '../lib/formula';
import { assistant } from '../state/assistant.svelte';
import { catalog } from '../state/catalog.svelte';
import { connections } from '../state/connections.svelte';
import { journal } from '../state/journal.svelte';
import { library } from '../state/library.svelte';
import { prefs } from '../state/prefs.svelte';
import type { AdminView, AiMessage, Settings, ShownResult, Tab } from '../state/types';
import { ui } from '../state/ui.svelte';
import { workspace } from '../state/workspace.svelte';
import { keysOf, normal, problem, SHORTCUTS } from '../lib/shortcuts';
import { dashboards, readWidget, type Widget } from '../state/dashboards.svelte';
import { reports } from '../state/reports.svelte';
import { wished, type ChartSpec } from '../lib/chartData';
import { allThemes } from '../lib/themes.svelte';
import { absolute, find, hideText, restore, show, type Args, type Call, type Handler } from './bridge';
import { connection, given, message, noHidden, object, open, plain, resultText } from './common';

/** The changed shortcuts, over the ones already changed; null goes back to the default. */
function shortcuts(wanted: Record<string, string | null>) {
  const next = { ...prefs.settings.shortcuts };
  for (const [id, keys] of Object.entries(wanted)) {
    const s = SHORTCUTS.find((x) => x.id === id);
    if (!s) throw new Error(`there is no shortcut "${id}"; there are: ${SHORTCUTS.map((x) => x.id).join(', ')}`);
    if (keys === null) delete next[id];
    else {
      const n = keys && normal(keys);
      if (n === null) throw new Error(`"${keys}" is not a shortcut; write it like Ctrl+Shift+F`);
      next[id] = n;
    }
  }
  for (const id of Object.keys(wanted)) {
    const bad = problem(id, keysOf(id, next), next);
    if (bad) throw new Error(`${id}: ${bad.clash ? `the keys are already used by ${bad.clash}` : bad.text}`);
  }
  return next;
}

const said = (m: AiMessage) => (m.role === 'user' ? `user: ${m.text}` : `assistant: ${(m.events ?? []).map((e) => (e.kind === 'text' ? e.text : `[${e.kind}${e.tool ? ` ${e.tool}` : ''}] ${e.text}`)).join('\n')}`);

const tabOf = (wanted?: string): Tab => {
  if (wanted) return find(workspace.tabs, wanted, (t) => [t.id, t.title], 'tab');
  if (!workspace.activeTab) throw new Error('there is no tab open');
  return workspace.activeTab;
};
const tabLine = (t: Tab) => `${t.id} ${t.kind} "${t.title}"${t.connId ? ` (${connections.get(t.connId)?.name})` : ''}${t.id === workspace.activeTabId ? ' [on screen]' : ''}${t.kind === 'sql' && t.inTransaction ? ' [open transaction]' : ''}${t.kind === 'sql' && t.running ? ' [running]' : ''}`;

const ADMIN: Record<string, AdminView> = { dashboard: 'painel', sessions: 'sessoes', locks: 'travas', heavy_queries: 'consultas', users: 'usuarios', storage: 'espaco', backup: 'backup' };

/** A widget as asked; over an old one, what isn't mentioned stays. */
async function widgetFrom(a: Args, old: Widget | null, call: Call): Promise<Widget> {
  const c = a.connection ? connection(a.connection) : old && connections.get(old.connId);
  if (!c) throw new Error(`"${a.title ?? old?.title}": its connection was deleted; pass another one`);
  if (a.sql !== undefined) noHidden(a.sql);
  const w: Widget = {
    id: old?.id ?? crypto.randomUUID().slice(0, 8), title: a.title ?? old?.title ?? '', connId: c.id, schema: a.schema ?? old?.schema ?? null,
    sql: a.sql ?? old?.sql ?? '', view: a.view ?? (a.chart ? 'chart' : old?.view ?? 'chart'), chart: old?.chart ?? null, wide: a.wide ?? old?.wide ?? false,
  };
  if (!(await rpc('onlyReads', { sql: w.sql, dialect: c.driver }))) throw new Error(`"${w.title}": only queries that read can be on a dashboard`);
  const moved = !!old && (old.sql !== w.sql || old.connId !== w.connId || old.schema !== w.schema);
  // The chart keeps the places of the columns, so the result says where they are.
  if (a.chart || (moved && w.chart)) {
    await open(c.id, call);
    try {
      const rs = await readWidget(w, c.driver);
      const wish = { ...a.chart, kind: a.chart?.type ?? (moved ? w.chart?.kind : undefined) };
      w.chart = wished(rs.columns, rs.rows, wish, moved ? null : w.chart);
    } catch (e) {
      // Another query may not fit the old chart, and nobody asked for one now.
      if (a.chart) throw new Error(`"${w.title}": ${message(e)}`);
      w.chart = null;
    }
  }
  return w;
}
const drawing = (s: ChartSpec | null) => (s ? `, ${s.kind} chart` : '');

export const screen: Record<string, Handler> = {
  view_assistant: async (a) => {
    const s = await rpc('aiStatus', {});
    const status = show({ found: s.found, program: s.path, version: s.version, problem: s.problem, model: s.config.model ?? 'default' });
    if (!a.connection) return status;
    const c = connection(a.connection);
    const k = await rpc('aiKnowledge', { id: c.id });
    const chat = assistant.chats[c.id];
    return hideText([status, `folders: ${k.folders.join(', ') || 'none'}`, `notes: ${k.notes || 'none'}`, ...(chat?.messages.length ? ['', ...chat.messages.map(said)] : [])].join('\n'));
  },

  edit_assistant: async (a, call) => {
    if ((a.notes !== undefined || a.folders) && !a.connection) throw new Error('missing "connection"');
    const c = a.connection && connection(a.connection);
    const folders = (a.folders as string[] | undefined)?.map(absolute);
    const ask = [...(a.claude_path ? [tr(`Programa do Claude: ${a.claude_path}`, `Claude program: ${a.claude_path}`)] : []), ...(folders?.length ? [tr(`Pastas que ele pode ler: ${folders.join(', ')}`, `Folders it may read: ${folders.join(', ')}`)] : [])];
    if (ask.length) await call.confirm(tr('Mudar o assistente?', 'Change the assistant?'), ask, tr('Mudar', 'Change'));
    if (a.claude_path !== undefined || a.model !== undefined) {
      const config = async () => (await rpc('aiStatus', {})).config;
      const before = plain(await config());
      await assistant.saveConfig(a.claude_path ?? before.claudePath ?? '', a.model ?? before.model ?? '');
      call.done(tr('Assistente configurado', 'Assistant configured'), restore(config, plain(await config()), () => assistant.saveConfig(before.claudePath ?? '', before.model ?? '')));
    }
    if (c && (a.notes !== undefined || folders)) {
      noHidden(a.notes ?? '');
      const knowledge = () => rpc('aiKnowledge', { id: c.id });
      const before = plain(await knowledge());
      await assistant.saveKnowledge(c.id, { folders: folders ?? before.folders, notes: a.notes ?? before.notes });
      call.done(tr(`O que o assistente sabe de "${c.name}"`, `What the assistant knows about "${c.name}"`), restore(knowledge, plain(await knowledge()), () => assistant.saveKnowledge(c.id, before)));
    }
    return 'saved';
  },

  ask_assistant: async (a, call) => {
    const c = await open(a.connection, call);
    if (assistant.chat(c.id).jobId) throw new Error('the assistant is still answering in the app');
    if (a.new_conversation) assistant.newChat(c.id);
    call.onCancel(() => void assistant.stop(c.id));
    await assistant.ask(c.id, a.question);
    const last = assistant.chat(c.id).messages.at(-1);
    return last ? hideText(said(last)) : 'no answer';
  },

  list_dashboards: async (a, call) => {
    if (!a.dashboard) return dashboards.list.map((d) => show({ id: d.id, name: d.name, refresh_seconds: d.every, widgets: d.widgets.map((w) => `${w.title} (${w.view})`).join(', ') })).join('\n') || 'There are no dashboards.';
    const d = find(dashboards.list, a.dashboard, (x) => [x.id, x.name], 'dashboard');
    const out = [];
    for (const w of d.widgets) {
      const head = `${w.id} ${w.title} [${w.view}${w.view === 'chart' ? drawing(w.chart) : ''}${w.wide ? ', wide' : ''}] in ${connections.get(w.connId)?.name ?? 'deleted connection'}\n${w.sql}`;
      if (!a.read) out.push(head);
      else {
        const c = await open(w.connId, call);
        out.push(`${head}\n${resultText(await readWidget(w, c.driver).catch((e) => { throw new Error(`${w.title}: ${message(e)}`); }))}`);
      }
    }
    return hideText(out.join('\n\n')) || 'It is empty.';
  },

  save_dashboard: async (a, call) => {
    const old = a.dashboard ? find(dashboards.list, a.dashboard, (x) => [x.id, x.name], 'dashboard') : null;
    if (!old && !a.name) throw new Error('missing "name"');
    if (a.widgets && (a.add_widgets || a.change_widgets || a.remove_widgets)) throw new Error('"widgets" replaces all of them; to touch only some, use add_widgets, change_widgets and remove_widgets without it');
    // Everything is checked before anything changes.
    const which = (id: string) => find(old?.widgets ?? [], id, (w) => [w.id, w.title], 'widget');
    const gone = new Set(((a.remove_widgets ?? []) as string[]).map((x) => which(x).id));
    const changed = new Map<string, Widget>();
    for (const w of a.change_widgets ?? []) {
      const now = plain(which(w.widget));
      if (gone.has(now.id) || changed.has(now.id)) throw new Error(`the widget "${now.title}" is in the request twice`);
      changed.set(now.id, await widgetFrom(w, now, call));
    }
    const fresh: Widget[] = [];
    for (const w of a.widgets ?? a.add_widgets ?? []) {
      // The same query again keeps the chart someone chose for it.
      const same = a.widgets && old?.widgets.find((o) => o.sql === w.sql && o.connId === connection(w.connection).id && !fresh.some((f) => f.id === o.id));
      fresh.push(await widgetFrom(w, same ? { ...plain(same), view: 'chart', wide: false, schema: w.schema ?? null } : null, call));
    }
    const widgets = a.widgets ? fresh : [...(old?.widgets ?? []).filter((w) => !gone.has(w.id)).map((w) => changed.get(w.id) ?? plain(w)), ...fresh];
    if (widgets.length > 40) throw new Error('a dashboard holds up to 40 widgets');
    const before = plain(dashboards.list);
    const d = old ?? dashboards.create(a.name);
    if (a.name) d.name = a.name;
    if (a.refresh_seconds !== undefined) d.every = a.refresh_seconds;
    d.widgets = widgets;
    dashboards.save();
    call.done(tr(`Painel "${d.name}" salvo`, `Dashboard "${d.name}" saved`), restore(async () => plain(dashboards.list), plain(dashboards.list), async () => ((dashboards.list = before), dashboards.save())));
    workspace.openDashboard(d.id);
    return `saved ${d.id}; widgets: ${d.widgets.map((w) => `${w.id} ${w.title}`).join(', ') || 'none'}`;
  },

  delete_dashboard: async (a, call) => {
    const d = find(dashboards.list, a.dashboard, (x) => [x.id, x.name], 'dashboard');
    const before = plain(dashboards.list);
    dashboards.remove(d.id);
    for (const t of [...workspace.tabs]) if (t.kind === 'dashboard' && t.board === d.id) workspace.closeTab(t.id);
    call.done(tr(`Painel "${d.name}" excluído`, `Dashboard "${d.name}" deleted`), restore(async () => plain(dashboards.list), plain(dashboards.list), async () => ((dashboards.list = before), dashboards.save())));
    return 'deleted';
  },

  list_tabs: async () => workspace.tabs.map(tabLine).join('\n') || 'There are no open tabs.',

  open_tab: async (a, call) => {
    const { what } = a;
    if (what === 'tasks') workspace.openTasks();
    else if (what === 'versions') workspace.openGit();
    else if (what === 'history') workspace.openHistory(a.connection ? connection(a.connection).id : '');
    else if (what === 'dashboard' && a.name) workspace.openDashboard(find(dashboards.list, a.name, (d) => [d.id, d.name], 'dashboard').id);
    else if (what === 'report') {
      if (!a.name) throw new Error('missing "name"');
      workspace.openReport(find(reports.list, a.name, (r) => [r.id, r.name], 'report').id);
    } else if (what === 'details') {
      if (!['sql', 'table'].includes(workspace.activeTab?.kind ?? '')) throw new Error('details follow an editor or a table; open one first');
      ui.showPanel('details');
      return 'showing the details of what is selected';
    } else if (what === 'drivers') {
      ui.dialog = { kind: 'drivers' };
      return 'showing the drivers';
    }
    else if (what === 'tree' || what === 'scripts') {
      ui.setSideView(what);
      return `showing ${what}`;
    } else if (what === 'script') {
      if (!a.name) throw new Error('missing "name"');
      const list = await rpc('listScripts');
      const opened = await library.openScript(find(list, a.name.replace(/\.sql$/i, ''), (s) => [s.path.replace(/\.sql$/i, ''), s.name], 'script'));
      if (!opened) throw new Error('the script did not open');
    } else {
      if (!a.connection) throw new Error('missing "connection"');
      const c = await open(a.connection, call);
      const need = (...keys: string[]) => {
        const missing = keys.find((k) => !a[k]);
        if (missing) throw new Error(`missing "${missing}"`);
      };
      if (what === 'assistant') {
        connections.activeId = c.id;
        ui.toggleAi(true);
        return 'showing the assistant';
      }
      if (what === 'builder') workspace.openBuilder(c.id, a.schema ?? catalog.schemas[c.id]?.find((s) => !s.system)?.name ?? '');
      else if (what === 'sql') workspace.newSqlTab(c.id, a.sql ?? '', a.schema ?? null);
      else if (what === 'table') {
        need('schema', 'name');
        const o = await object(c, a.schema, a.name);
        workspace.openTable(c.id, a.schema, o.name, o.kind, a.where ?? '');
      } else if (what === 'design') {
        need('schema');
        workspace.openDesign(c.id, a.schema, a.name ? (await object(c, a.schema, a.name)).name : null);
      } else if (what === 'diagram') {
        need('schema');
        workspace.openDiagram(c.id, a.schema);
      } else if (what === 'search') workspace.openSearch(c.id, a.schema ?? null);
      else if (what === 'compare') {
        need('schema');
        workspace.openCompare(c.id, a.schema, a.name ?? null);
      } else if (what === 'debug') {
        need('schema', 'name');
        workspace.openDebug(c.id, a.schema, a.name);
      } else workspace.openAdmin(c.id, ADMIN[what], a.schema ?? null, what === 'users' ? (a.name ?? null) : null);
    }
    return tabLine(workspace.activeTab!);
  },

  read_tab: async (a) => {
    const t = tabOf(a.tab);
    const cut = (rows: unknown[]) => rows.slice(0, a.limit ?? 50);
    if (t.kind === 'sql') {
      if (t.results.length && a.show) {
        t.activeResult = Math.max(0, t.activeResult);
        t.results[t.activeResult].view = a.show;
      }
      const results = t.results.map((r) => resultText({ ...r, rows: cut(r.rows) as typeof r.rows, truncated: r.truncated || r.rows.length > (a.limit ?? 50) }));
      return [tabLine(t), hideText(t.sql) || '(empty)', ...results.map((r, i) => `-- result ${i + 1}\n${r}`)].join('\n\n');
    }
    if (t.kind === 'table') {
      return [tabLine(t), `${t.schema}.${t.name}, showing ${t.view}${t.where ? `, where ${t.where}` : ''}${t.sort.length ? `, by ${t.sort.map((s) => `${s.col} ${s.dir === 1 ? 'asc' : 'desc'}`).join(', ')}` : ''}`, ...(t.error ? [`error: ${t.error}`] : []), ...(t.data ? [resultText({ ...t.data, rows: cut(t.data.rows) as typeof t.data.rows })] : [])].join('\n');
    }
    return `${tabLine(t)}\nUse the tool of this subject to read its content.`;
  },

  edit_tab: async (a, call) => {
    const t = tabOf(a.tab);
    workspace.activeTabId = t.id;
    if (a.sql === undefined) return tabLine(t);
    if (t.kind !== 'sql') throw new Error('only SQL tabs have text');
    if (t.running) throw new Error('the tab is running; wait for it to finish');
    noHidden(a.sql);
    const before = t.sql;
    const write = async (text: string) => {
      t.sql = text;
      if (t.filePath) t.dirty = true;
      library.scriptEdited(t);
    };
    await write(a.sql);
    const { id } = t;
    call.done(tr(`Texto da aba ${t.title}`, `Text of the tab ${t.title}`), restore(async () => workspace.tabs.find((x) => x.id === id && x.kind === 'sql' && x.sql === a.sql)?.id, id, () => write(before)));
    return 'saved';
  },

  edit_calculated_columns: async (a, call) => {
    const t = tabOf(a.tab);
    const rs = t.kind === 'sql' ? t.results[t.activeResult] : t.kind === 'table' ? t.data : null;
    if (!rs?.columns.length) throw new Error('the tab shows no rows: open a table, or run a query in an SQL tab');
    const names = rs.columns.map((c) => c.name);
    for (const c of a.columns as ComputedColumn[]) {
      if (names.some((n) => n.toLowerCase() === c.name.toLowerCase())) throw new Error(`there is already a column named ${c.name}`);
      compile(c.formula, names);
      names.push(c.name);
    }
    const list = (a.columns as ComputedColumn[]).map((c) => ({ name: c.name, formula: c.formula }));
    if (t.kind === 'table') {
      const key = catalog.computedKey(t);
      const read = async () => plain(catalog.computed[key] ?? []);
      const before = await read();
      catalog.setComputed(key, list);
      call.done(tr(`Colunas calculadas de ${t.name}`, `Calculated columns of ${t.name}`), restore(read, await read(), async () => catalog.setComputed(key, before)));
    } else (rs as ShownResult).computed = list;
    workspace.activeTabId = t.id;
    const out = withComputed(rs.columns, rs.rows.slice(0, 20), list);
    return resultText({ ...rs, ...out, truncated: rs.truncated || rs.rows.length > 20 });
  },

  close_tab: async (a) => {
    const t = tabOf(a.tab);
    workspace.requestClose(t.id);
    return workspace.tabs.some((x) => x.id === t.id) ? 'it has something not saved: the app is asking the user what to do' : 'closed';
  },

  view_history: async (a) => {
    const id = a.connection && connection(a.connection).id;
    const list = journal.all.filter((h) => (!id || h.connId === id) && (!a.search || h.sql.toLowerCase().includes(a.search.toLowerCase()))).slice(0, a.limit ?? 30);
    return hideText(list.map((h) => `${new Date(h.at).toLocaleString('sv')} ${connections.get(h.connId)?.name ?? 'deleted connection'} ${h.ok ? `${Math.round(h.ms)} ms` : `failed${h.error ? `: ${h.error}` : ''}`}\n${h.sql}`).join('\n\n')) || 'Nothing found.';
  },

  view_settings: async () => {
    const [vault, folder, command] = await Promise.all([rpc('secretStorage', {}), rpc('scriptsFolder', {}), invoke<string>('mcp_command').catch(message)]);
    const s = prefs.settings;
    return show({
      theme: s.theme, editor_font: s.editorFont, grid_font: s.gridFont, density: s.density, row_limit: s.rowLimit, manual_commit: s.manualCommit, tools_folder: s.toolsFolder,
      shortcuts: Object.fromEntries(SHORTCUTS.map((x) => [x.id, keysOf(x.id, s.shortcuts)])),
      themes: ['auto', ...allThemes().map((t) => t.id)], scripts_folder: folder, saved_in_system_keychain: vault.keychain, keychain_problem: vault.problem, register_command: command,
    });
  },

  edit_settings: async (a, call) => {
    if (a.theme !== undefined && a.theme !== 'auto') find(allThemes(), a.theme, (t) => [t.id, t.name], 'theme');
    const patch = given({ theme: a.theme, editorFont: a.editor_font, gridFont: a.grid_font, density: a.density, rowLimit: a.row_limit, manualCommit: a.manual_commit, toolsFolder: a.tools_folder && absolute(a.tools_folder), shortcuts: a.shortcuts && shortcuts(a.shortcuts) }) as Partial<Settings>;
    const read = async () => plain(prefs.settings);
    const before = await read();
    prefs.setSettings(patch);
    call.done(tr('Preferências alteradas', 'Preferences changed'), restore(read, await read(), async () => prefs.setSettings(before)));
    return 'saved';
  },
};
