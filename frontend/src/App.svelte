<script lang="ts">
  import { extensions } from './state/extensions.svelte';
  import { match, pressed } from './lib/shortcuts';
  import { tr } from './lib/i18n';
  import logo from './assets/logo.svg';
  import { onMount } from 'svelte';
  import { app, editCount } from './state/app.svelte';
  import { isDemo, isTauri } from './api';
  import Sidebar from './features/sidebar/Sidebar.svelte';
  import SqlTabView from './features/sql/SqlTabView.svelte';
  import TableTabView from './features/table/TableTabView.svelte';
  import ConnectionDialog from './features/connections/ConnectionDialog.svelte';
  import MockDialog from './features/table/MockDialog.svelte';
  import NewObjectDialog from './features/objects/NewObjectDialog.svelte';
  import RowSecurityDialog from './features/objects/RowSecurityDialog.svelte';
  import MaintenanceDialog from './features/admin/MaintenanceDialog.svelte';
  import CommandPalette from './features/home/CommandPalette.svelte';
  import BuilderTabView from './features/builder/BuilderTabView.svelte';
  import ReportTabView from './features/reports/ReportTabView.svelte';
  import DashboardTabView from './features/dashboards/DashboardTabView.svelte';
  import HistoryTabView from './features/home/HistoryTabView.svelte';
  import { environmentOf } from './features/connections/environments';
  import Welcome from './features/home/Welcome.svelte';
  import DriversDialog from './features/connections/DriversDialog.svelte';
  import ImportConnectionsDialog from './features/connections/ImportConnectionsDialog.svelte';
  import PasswordDialog from './features/connections/PasswordDialog.svelte';
  import ConfirmDialog from './components/ConfirmDialog.svelte';
  import ReportDialog from './features/reports/ReportDialog.svelte';
  import ReportQueries from './features/reports/ReportQueries.svelte';
  import VariablesDialog from './features/sql/VariablesDialog.svelte';
  import GitTabView from './features/git/GitTabView.svelte';
  import SettingsDialog from './features/settings/SettingsDialog.svelte';
  import AdminTabView from './features/admin/AdminTabView.svelte';
  import TableDesignView from './features/table/TableDesignView.svelte';
  import ImportDialog from './features/transfer/ImportDialog.svelte';
  import CopyDialog from './features/transfer/CopyDialog.svelte';
  import ErTabView from './features/er/ErTabView.svelte';
  import SearchTabView from './features/search/SearchTabView.svelte';
  import TasksTabView from './features/tasks/TasksTabView.svelte';
  import CompareTabView from './features/compare/CompareTabView.svelte';
  import DebugTabView from './features/debug/DebugTabView.svelte';
  import DetailsPanel from './features/details/DetailsPanel.svelte';
  import AiPanel from './features/assistant/AiPanel.svelte';
  import { added, applyTheme } from './lib/themes.svelte';
  import InUseBar from './features/workspace/InUseBar.svelte';
  import { badge } from './lib/dialects.svelte';
  import { colorOf } from './features/connections/databases';
  import Icon from './components/Icon.svelte';
  import McpButton from './mcp/McpButton.svelte';
  import McpHost from './mcp/McpHost.svelte';

  let sideW = $state(Number(localStorage.getItem('sonda.side') ?? 280));
  let aiW = $state(Number(localStorage.getItem('sonda.aiWidth') ?? 420));
  let detailsW = $state(Number(localStorage.getItem('sonda.detailsWidth') ?? 320));

  function dragAi(e: PointerEvent) {
    const start = e.clientX;
    const details = app.shownPanel === 'details';
    const w0 = details ? detailsW : aiW;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => {
      const w = Math.max(details ? 260 : 320, Math.min(760, w0 + start - ev.clientX));
      if (details) detailsW = w;
      else aiW = w;
    };
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      localStorage.setItem(details ? 'sonda.detailsWidth' : 'sonda.aiWidth', String(details ? detailsW : aiW));
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
  }
  let ready = $state(false);
  let loadError = $state<string | null>(null);

  const active = $derived(app.activeTab);
  const activeConn = $derived(app.conn(active?.connId ?? app.activeConnId));
  const env = $derived(environmentOf(activeConn?.environment));
  /** The connections with open tabs. With more than one, each tab says which is its own. */
  const inUse = $derived([...new Set(app.shownTabs.map((t) => t.connId))].flatMap((id) => app.conn(id) ?? []));
  const several = $derived(inUse.length > 1);
  const schemaHere = $derived(active && 'schema' in active && active.schema ? active.schema : active?.kind === 'sql' ? app.sqlSchema(active) : null);

  // Rows changed in any tab that aren't in the database yet.
  const unsaved = $derived(app.tabs.flatMap((t) => (t.kind === 'table' && editCount(t.edits) ? [{ id: t.id, n: editCount(t.edits) }] : [])));
  const unsavedCount = $derived(unsaved.reduce((a, t) => a + t.n, 0));
  function toUnsaved() {
    const i = unsaved.findIndex((t) => t.id === app.activeTabId);
    app.activeTabId = unsaved[(i + 1) % unsaved.length].id;
  }
  const server = $derived(activeConn ? app.servers[activeConn.id] : undefined);

  // Theme and text sizes. "Automático" follows the system as it changes.
  let systemDark = $state(window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? true);
  $effect(() => {
    const mq = window.matchMedia?.('(prefers-color-scheme: dark)');
    const on = (e: MediaQueryListEvent) => (systemDark = e.matches);
    mq?.addEventListener('change', on);
    return () => mq?.removeEventListener('change', on);
  });
  $effect(() => {
    void added.list;
    if (app.dialog?.kind !== 'settings') applyTheme(app.settings.theme, systemDark);
  });
  $effect(() => {
    const root = document.documentElement.style;
    root.setProperty('--editor-font', `${app.settings.editorFont}px`);
    root.setProperty('--grid-font', `${app.settings.gridFont}px`);
  });

  let aliveTimer: ReturnType<typeof setInterval> | undefined;
  let taskTimer: ReturnType<typeof setInterval> | undefined;
  $effect(() => () => (clearInterval(taskTimer), clearInterval(aliveTimer)));

  onMount(async () => {
    try {
      void extensions.load().catch(() => {});
      await app.loadConnections();
      if (app.aiOpen) void app.loadAiStatus();
      if (isDemo) {
        const first = app.connections[0];
        if (first && (await app.connect(first.id))) {
          app.newSqlTab(
            first.id,
            tr(`-- Bem-vindo ao Sonda. Este é um protótipo com dados de exemplo.\n-- Ctrl+Enter roda o comando sob o cursor; Ctrl+Shift+Enter roda tudo.\n\nselect cidade, count(*) as clientes\nfrom clientes\ngroup by cidade\norder by clientes desc;\n\nselect * from pedidos where status = 'pago' order by total desc limit 200;\n\nupdate clientes set ativo = false where id = 7;\n`, "-- Welcome to Sonda. This is a prototype with sample data.\n-- Ctrl+Enter runs the command under the cursor; Ctrl+Shift+Enter runs everything.\n\nselect cidade, count(*) as clientes\nfrom clientes\ngroup by cidade\norder by clientes desc;\n\nselect * from pedidos where status = 'pago' order by total desc limit 200;\n\nupdate clientes set ativo = false where id = 7;\n"),
          );
        }
      } else await app.restoreScripts();
      // Saved tasks with an interval run by themselves while the app is open.
      await app.loadTasks();
      aliveTimer = setInterval(() => app.keepAlive(), 60_000);
      taskTimer = setInterval(() => void app.tickTasks(), 30_000);
    } catch (e) {
      loadError = String((e as Error).message ?? e);
    } finally {
      ready = true;
    }
  });

  function dragSide(e: PointerEvent) {
    e.preventDefault();
    const move = (ev: PointerEvent) => (sideW = Math.min(520, Math.max(200, ev.clientX)));
    const up = () => {
      localStorage.setItem('sonda.side', String(sideW));
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  }

  const actions: Record<string, () => unknown> = {
    history: () => app.openHistory(),
    search: () => {
      const id = app.activeConnId ?? app.mine.find((c) => app.servers[c.id])?.id ?? app.mine[0]?.id;
      if (id) app.openSearch(id);
    },
    new_editor: () => app.newSqlTab(),
    close_tab: () => app.activeTabId && app.requestClose(app.activeTabId),
    details: () => app.toggleDetails(),
    assistant: () => app.toggleAi(),
    settings: () => (app.dialog = { kind: 'settings' }),
    next_tab: () => turn(1),
    previous_tab: () => turn(-1),
  };
  function turn(by: 1 | -1) {
    const tabs = app.shownTabs;
    if (tabs.length < 2) return;
    const i = tabs.findIndex((t) => t.id === app.activeTabId);
    app.activeTabId = tabs[(i + by + tabs.length) % tabs.length].id;
  }
  /** Before anyone else hears the keys, so the editor doesn't keep the ones chosen for the app. */
  function shortcuts(e: KeyboardEvent) {
    if (app.dialog || e.isComposing) return;
    const keys = pressed(e);
    const custom = app.settings.shortcuts;
    const id = match('app', keys, custom);
    // The same keys can mean something else in the editor, like formatting the script.
    if (!id || ((e.target as HTMLElement | null)?.closest?.('.cm-editor') && match('editor', keys, custom))) return;
    if (app.palette && id !== 'palette') return;
    e.preventDefault();
    e.stopPropagation();
    if (id === 'palette') app.palette = !app.palette;
    else actions[id]?.();
  }

  // What opens in another project takes the screen there.
  $effect(() => {
    const t = app.activeTab;
    if (t && !app.inProject(t.connId)) app.openProject(app.conn(t.connId)?.project ?? '');
  });

  function tabIcon(t: (typeof app.tabs)[number]) {
    if (t.kind === 'sql') return t.filePath ? 'snippet' : 'sql';
    if (t.kind === 'sessions') return 'gear';
    if (t.kind === 'design') return 'edit';
    if (t.kind === 'er') return 'diagram';
    if (t.kind === 'search') return 'search';
    if (t.kind === 'tasks') return 'event';
    if (t.kind === 'compare') return 'compare';
    if (t.kind === 'debug') return 'bug';
    if (t.kind === 'history') return 'history';
    if (t.kind === 'git') return 'undo';
    if (t.kind === 'builder') return 'group';
    if (t.kind === 'dashboard') return 'chart';
    if (t.kind === 'report') return 'report';
    return t.objKind === 'system' ? 'table' : t.objKind;
  }

  let dragging = $state<string | null>(null);
  function dropOn(id: string) {
    if (!dragging || dragging === id) return;
    const from = app.tabs.findIndex((t) => t.id === dragging);
    const to = app.tabs.findIndex((t) => t.id === id);
    const [t] = app.tabs.splice(from, 1);
    app.tabs.splice(to, 0, t);
    dragging = null;
  }
</script>

<svelte:window onkeydowncapture={shortcuts} />

<div class="shell" class:withai={!!app.shownPanel} class:prod={activeConn?.environment === 'production'} style:--side="{sideW}px" style:--ai="{app.shownPanel === 'details' ? detailsW : aiW}px">
  <header class="top">
    <div class="brand">
      <img src={logo} width="22" height="22" alt="" draggable="false" />
      <span>Sonda</span>
      {#if isDemo}<span class="demo">{tr('protótipo', 'prototype')}</span>{/if}
    </div>

    <div class="where">
      {#if activeConn}
        <span class="chip" style:--c={activeConn.color ?? 'var(--faint)'}>
          <span class="led" class:live={!!server}></span>
          <b>{activeConn.name}</b>
          {#if server && schemaHere}<span class="crumb">›</span><span class="schemahere">{schemaHere}</span>{/if}
          {#if server}<span class="ver">{server.version.split(/[ ,(]/).slice(0, 2).join(' ')}</span>{/if}
          {#if env}<span class="env" style:--e={env.color}>{env.label}</span>{/if}
          {#if activeConn.readOnly}<span class="ro" title={tr('Somente leitura', 'Read-only')}><Icon name="lock" size={12} />{tr('leitura', 'read')}</span>{/if}
        </span>
      {/if}
    </div>

    {#if unsavedCount}<button class="unsavedpill" onclick={toUnsaved} title={tr('Ir para o que falta salvar', 'Go to what is not saved')}>{unsavedCount} {unsavedCount === 1 ? tr('alteração por salvar', 'unsaved change') : tr('alterações por salvar', 'unsaved changes')}</button>{/if}
    <button class="goto" onclick={() => (app.palette = true)} title={tr('Ir para tabela, script ou ação', 'Go to a table, script or action') + app.hint('palette')}>
      <Icon name="search" size={14} /><span>{tr('Ir para…', 'Go to…')}</span>{#if app.keys('palette')}<kbd>{app.keys('palette')}</kbd>{/if}
    </button>

    <div class="tools">
      <button class="btn icon ghost" onclick={() => app.openHistory()} title={tr('Histórico de comandos', 'Command history') + app.hint('history')} aria-label={tr('Histórico de comandos', 'Command history')}><Icon name="history" size={15} /></button>
      <button class="btn sm ghost" onclick={() => app.openTasks()} title={tr('Exportações, backups e cópias guardados', 'Saved exports, backups and copies')}><Icon name="event" size={14} /><span class="tl">{tr('Tarefas', 'Tasks')}</span>{#if app.tasks.some((t) => t.runs[0] && !t.runs[0].ok)}<span class="taskbad" title={tr('A última execução de uma tarefa falhou', 'The last run of a task failed')}></span>{/if}</button>
      <button class="btn sm ghost" onclick={() => app.newSqlTab()} title={tr('Novo editor SQL', 'New SQL editor') + app.hint('new_editor')}><Icon name="plus" size={14} />{tr('Editor SQL', 'SQL editor')}</button>
      <button class="btn icon ghost aibtn" class:on={app.shownPanel === 'details'} disabled={!['sql', 'table'].includes(active?.kind ?? '')} onclick={() => app.toggleDetails()} title={tr('Detalhes da linha ou da tabela', 'Details of the row or table') + app.hint('details')} aria-label={tr('Detalhes', 'Details')} aria-pressed={app.shownPanel === 'details'}><Icon name="record" size={15} /></button>
      <button class="btn sm ghost aibtn" class:on={app.aiOpen} onclick={() => app.toggleAi()} title={tr('Assistente com o Claude', 'Assistant with Claude') + app.hint('assistant')} aria-pressed={app.aiOpen}><Icon name="sparkle" size={14} /><span class="tl">{tr('Assistente', 'Assistant')}</span></button>
      {#if isTauri && !isDemo}<McpButton />{/if}
      <button class="btn icon ghost" aria-label={tr('Tema e preferências', 'Theme and preferences')} title={tr('Tema e preferências', 'Theme and preferences') + app.hint('settings')} onclick={() => (app.dialog = { kind: 'settings' })}>
        <Icon name="gear" />
      </button>
    </div>
  </header>

  <aside class="side">
    <Sidebar />
  </aside>
  <div class="sidedrag" role="separator" aria-orientation="vertical" onpointerdown={dragSide}></div>

  <main class="main">
    {#if app.shownTabs.length > 0}
      {#if several}<InUseBar list={inUse} />{/if}
      <div class="tabs scroll-thin" class:several role="tablist">
        {#each app.shownTabs as t (t.id)}
          {@const c = app.conn(t.connId)}
          <div
            class="tab"
            class:active={t.id === app.activeTabId}
            role="tab"
            tabindex="0"
            aria-selected={t.id === app.activeTabId}
            draggable="true"
            ondragstart={() => (dragging = t.id)}
            ondragover={(e) => e.preventDefault()}
            ondrop={() => dropOn(t.id)}
            onclick={() => (app.activeTabId = t.id)}
            onkeydown={(e) => e.key === 'Enter' && (app.activeTabId = t.id)}
            onauxclick={(e) => e.button === 1 && app.requestClose(t.id)}
            style:--c={c?.color ?? 'var(--faint)'}
            title={c ? `${c.name}${t.kind === 'table' ? ' · ' + t.schema + '.' + t.name : t.kind === 'sql' && t.filePath ? ' · ' + t.filePath : ''}` : ''}
          >
            <span class="ticon"><Icon name={tabIcon(t)} size={14} /></span>
            {#if several && c}<span class="tdb" style:--b={colorOf(c.jdbc?.driver, c.driver)}>{badge(c)}</span>{/if}
            <span class="tname">{t.title}</span>
            {#if several && c}<span class="tconn" class:prod={c.environment === 'production'}>{c.name}</span>{/if}
            {#if t.kind === 'sql' && t.running}<span class="spin"></span>{/if}
            {#if (t.kind === 'sql' && t.inTransaction) || (t.kind === 'table' && (Object.keys(t.edits.changed).length || t.edits.deleted.length || t.edits.added.length)) || (t.kind === 'design' && !!t.design && JSON.stringify(t.design) !== t.saved)}<span class="unsaved" title={tr('Alterações pendentes', 'Pending changes')}></span>{:else if t.kind === 'sql' && t.dirty && t.filePath}<span class="unsaved file" title={tr('Arquivo não salvo', 'Unsaved file')}></span>{/if}
            <button class="x" aria-label={tr('Fechar aba', 'Close tab')} onclick={(e) => (e.stopPropagation(), app.requestClose(t.id))}><Icon name="close" size={12} /></button>
          </div>
        {/each}
        <button class="newtab" aria-label={tr('Novo editor', 'New editor')} title={tr('Novo editor SQL', 'New SQL editor') + app.hint('new_editor')} onclick={() => app.newSqlTab()}><Icon name="plus" size={15} /></button>
      </div>
      <div class="view">
        {#each app.tabs as t (t.id)}
          <div class="pane" hidden={t.id !== app.activeTabId}>
            {#if t.kind === 'sql'}<SqlTabView tab={t} />{:else if t.kind === 'table'}<TableTabView tab={t} />{:else if t.kind === 'design'}<TableDesignView tab={t} />{:else if t.kind === 'er'}<ErTabView tab={t} />{:else if t.kind === 'search'}<SearchTabView tab={t} />{:else if t.kind === 'tasks'}<TasksTabView tab={t} />{:else if t.kind === 'compare'}<CompareTabView tab={t} />{:else if t.kind === 'builder'}<BuilderTabView tab={t} />{:else if t.kind === 'dashboard'}<DashboardTabView tab={t} visible={t.id === app.activeTabId} />{:else if t.kind === 'report'}<ReportTabView tab={t} />{:else if t.kind === 'history'}<HistoryTabView tab={t} />{:else if t.kind === 'git'}<GitTabView tab={t} visible={t.id === app.activeTabId} />{:else if t.kind === 'debug'}<DebugTabView tab={t} />{:else}<AdminTabView tab={t} />{/if}
          </div>
        {/each}
      </div>
    {:else if ready}
      {#if loadError}
        <div class="welcome">
          <h1>{tr('Não consegui iniciar', "Couldn't start")}</h1>
          <p>{loadError}</p>
        </div>
      {:else}<Welcome />{/if}
    {/if}
  </main>
  {#if app.shownPanel}
    <div class="aidrag" role="separator" aria-orientation="vertical" aria-label={tr('Largura do painel', 'Panel width')} onpointerdown={dragAi}></div>
    <aside class="assist">
      <div class="ptabs" role="tablist">
        {#if ['sql', 'table'].includes(active?.kind ?? '')}<button role="tab" aria-selected={app.shownPanel === 'details'} onclick={() => app.showPanel('details')}>{tr('Detalhes', 'Details')}</button>{/if}
        <button role="tab" aria-selected={app.shownPanel === 'assistant'} onclick={() => app.showPanel('assistant')}>{tr('Assistente', 'Assistant')}</button>
        <button class="close" aria-label={tr('Fechar o painel', 'Close the panel')} title={tr('Fechar', 'Close') + app.hint(app.shownPanel)} onclick={() => app.showPanel(null)}><Icon name="close" size={13} /></button>
      </div>
      <div class="pbody">{#if app.shownPanel === 'details'}<DetailsPanel />{:else}<AiPanel />{/if}</div>
    </aside>
  {/if}
</div>

{#if app.palette}<CommandPalette />{/if}
{#if app.dialog?.kind === 'connection'}
  {#key app.dialog}<ConnectionDialog config={app.dialog.config} />{/key}
{:else if app.dialog?.kind === 'drivers'}
  {#key app.dialog}<DriversDialog add={app.dialog.add} name={app.dialog.name} />{/key}
{:else if app.dialog?.kind === 'mock'}
  <MockDialog connId={app.dialog.connId} schema={app.dialog.schema} table={app.dialog.table} />
{:else if app.dialog?.kind === 'newObject'}
  {#key app.dialog}<NewObjectDialog connId={app.dialog.connId} schema={app.dialog.schema} kind={app.dialog.what} values={app.dialog.values} done={app.dialog.done} />{/key}
{:else if app.dialog?.kind === 'rowSecurity'}
  {#key app.dialog}<RowSecurityDialog connId={app.dialog.connId} schema={app.dialog.schema} table={app.dialog.table} />{/key}
{:else if app.dialog?.kind === 'maintenance'}
  {#key app.dialog}<MaintenanceDialog connId={app.dialog.connId} schema={app.dialog.schema} tables={app.dialog.tables} />{/key}
{:else if app.dialog?.kind === 'importConnections'}
  <ImportConnectionsDialog />
{:else if app.dialog?.kind === 'password'}
  <PasswordDialog connId={app.dialog.connId} />
{:else if app.dialog?.kind === 'confirm'}
  {#key app.dialog}<ConfirmDialog d={app.dialog} />{/key}
{:else if app.dialog?.kind === 'report'}
  {#key app.dialog}<ReportDialog connId={app.dialog.connId} picks={app.dialog.picks} />{/key}
{:else if app.dialog?.kind === 'reportQueries'}
  <ReportQueries id={app.dialog.report} />
{:else if app.dialog?.kind === 'variables'}
  <VariablesDialog names={app.dialog.names} values={app.dialog.values} resolve={app.dialog.resolve} />
{:else if app.dialog?.kind === 'settings'}
  <SettingsDialog start={app.dialog.pane} />
{:else if app.dialog?.kind === 'import'}
  {#key app.dialog}<ImportDialog connId={app.dialog.connId} schema={app.dialog.schema} table={app.dialog.table} />{/key}
{:else if app.dialog?.kind === 'copy'}
  {#key app.dialog}<CopyDialog connId={app.dialog.connId} schema={app.dialog.schema} tables={app.dialog.tables} />{/key}
{/if}

{#if isTauri && !isDemo && ready}<McpHost />{/if}

{#if app.toast}
  {#key app.toast.id}
    <div class="toast {app.toast.tone}" role="status">
      <Icon name={app.toast.tone === 'error' ? 'warn' : 'info'} size={15} />
      <span>{app.toast.text}</span>
      <button class="x" aria-label={tr('Fechar aviso', 'Close notice')} onclick={() => (app.toast = null)}><Icon name="close" size={12} /></button>
    </div>
  {/key}
{/if}

<style>
  .chip > :not(.ver) {
    flex-shrink: 0;
  }
  .chip > .ver {
    flex-shrink: 1;
    min-width: 0;
  }
  .taskbad {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--red);
    margin-left: 2px;
  }
  .unsavedpill {
    all: unset;
    flex: none;
    padding: 3px 10px;
    border-radius: 7px;
    font-size: 12px;
    white-space: nowrap;
    color: var(--yellow);
    background: color-mix(in srgb, var(--yellow) 14%, transparent);
    cursor: pointer;
  }
  .unsavedpill:focus-visible {
    outline: 2px solid var(--accent);
  }
  .crumb,
  .schemahere {
    color: var(--muted);
  }
  .unsaved {
    width: 7px;
    height: 7px;
    flex: none;
    border-radius: 50%;
    background: var(--yellow);
  }
  .unsaved.file {
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--muted);
  }
  .shell.withai {
    grid-template-columns: var(--side) 0 minmax(0, 1fr) 0 var(--ai);
  }
  .assist {
    min-height: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    border-left: 1px solid var(--line);
    background: var(--panel);
  }
  .pbody {
    flex: 1;
    min-height: 0;
  }
  .ptabs {
    display: flex;
    gap: 14px;
    flex: none;
    height: 34px;
    padding: 0 8px 0 14px;
    border-bottom: 1px solid var(--line);
  }
  .ptabs button {
    all: unset;
    display: grid;
    align-items: center;
    font-size: 12.5px;
    color: var(--muted);
    border-bottom: 2px solid transparent;
    cursor: pointer;
  }
  .ptabs button:hover,
  .ptabs [aria-selected='true'] {
    color: var(--ink);
  }
  .ptabs [aria-selected='true'] {
    font-weight: 600;
    border-bottom-color: var(--accent);
  }
  .ptabs button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .ptabs .close {
    margin-left: auto;
    padding: 0 6px;
  }
  .aidrag {
    position: relative;
    z-index: 5;
    cursor: col-resize;
  }
  .aidrag::after {
    content: '';
    position: absolute;
    inset: 0 -3px;
  }
  .aibtn.on {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .shell {
    display: grid;
    grid-template-columns: var(--side) 0 1fr;
    grid-template-rows: 44px 1fr;
    height: 100vh;
    background: var(--bg);
  }
  .top {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 0 10px 0 14px;
    border-bottom: 1px solid var(--line);
    background: var(--bg);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--accent);
    width: calc(var(--side) - 24px);
    flex: none;
  }
  .brand span:first-of-type {
    font: 700 17px var(--display);
    letter-spacing: -0.015em;
    color: var(--ink);
  }
  .demo {
    font-size: 10.5px;
    font-weight: 600;
    letter-spacing: 0.05em;
    text-transform: uppercase;
    padding: 2px 7px;
    border-radius: 99px;
    color: var(--yellow);
    background: color-mix(in srgb, var(--yellow) 14%, transparent);
  }
  .where {
    flex: 1 1 0;
    min-width: 0;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    height: 28px;
    padding: 0 12px 0 10px;
    border-radius: 99px;
    background: var(--panel-2);
    border: 1px solid var(--line);
    box-shadow: inset 3px 0 0 var(--c);
    font-size: 12.5px;
    max-width: 100%;
    white-space: nowrap;
    overflow: hidden;
  }
  .chip b {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .led {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--faint);
    flex: none;
  }
  .led.live {
    background: var(--green);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--green) 22%, transparent);
  }
  .ver {
    /* The first to give way when the bar is short. */
    flex: 0 100 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--muted);
    font-family: var(--mono);
    font-size: 11.5px;
  }
  .ro {
    display: inline-flex;
    gap: 4px;
    align-items: center;
    color: var(--red);
    font-size: 11.5px;
    font-weight: 600;
  }
  .goto {
    display: flex;
    align-items: center;
    gap: 9px;
    width: clamp(150px, 24vw, 330px);
    height: 28px;
    padding: 0 7px 0 10px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--panel);
    color: var(--muted);
    font-size: 12.5px;
  }
  .goto span {
    flex: 1;
    text-align: left;
  }
  .goto:hover {
    border-color: var(--faint);
    color: var(--ink);
  }
  .env {
    padding: 0 6px;
    border-radius: 5px;
    font-size: 11.5px;
    font-weight: 600;
    color: color-mix(in srgb, var(--e) 80%, var(--ink));
    background: color-mix(in srgb, var(--e) 18%, transparent);
  }
  .shell.prod .top {
    box-shadow: inset 0 2px 0 #ef5a3c;
  }
  .tools {
    display: flex;
    gap: 4px;
    align-items: center;
  }
  .side {
    min-height: 0;
    border-right: 1px solid var(--line);
    background: var(--bg);
  }
  .sidedrag {
    position: relative;
    z-index: 5;
    cursor: col-resize;
    touch-action: none;
  }
  .sidedrag::after {
    content: '';
    position: absolute;
    left: -3px;
    width: 6px;
    top: 0;
    bottom: 0;
  }
  .sidedrag:hover::after {
    background: color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .main {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
  }
  .tabs {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    padding: 6px 8px 0;
    overflow-x: auto;
    overflow-y: hidden;
    background: var(--bg);
    border-bottom: 1px solid var(--line);
    flex: none;
  }
  .tab {
    position: relative;
    display: flex;
    align-items: center;
    gap: 7px;
    height: 33px;
    padding: 0 6px 0 11px;
    border-radius: 8px 8px 0 0;
    cursor: pointer;
    color: var(--muted);
    font-size: 12.5px;
    max-width: 220px;
    flex: none;
    user-select: none;
    outline: none;
  }
  .tab:hover {
    background: var(--panel-2);
    color: var(--ink);
  }
  .tab:focus-visible {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .tab.active {
    background: var(--panel);
    color: var(--ink);
    box-shadow:
      inset 0 2px 0 var(--c),
      1px 0 0 var(--line),
      -1px 0 0 var(--line);
  }
  .tab.active::after {
    content: '';
    position: absolute;
    left: 0;
    right: 0;
    bottom: -1px;
    height: 1px;
    background: var(--panel);
  }
  .ticon {
    color: var(--c);
    display: flex;
    flex: none;
  }
  .several .tab {
    max-width: 290px;
  }
  .several .tname {
    flex: 0 1 auto;
  }
  .tdb {
    display: grid;
    place-items: center;
    flex: none;
    width: 22px;
    height: 16px;
    border-radius: 4px;
    font: 600 9px/1 var(--mono);
    color: color-mix(in srgb, var(--b) 70%, var(--ink));
    background: color-mix(in srgb, var(--b) 24%, var(--panel));
  }
  .tconn {
    flex: 0 2 auto;
    min-width: 30px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11.5px;
    color: var(--muted);
  }
  .tconn.prod {
    color: var(--red);
  }
  .tname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .spin {
    width: 10px;
    height: 10px;
    border: 2px solid var(--teal);
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
    flex: none;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  .x {
    all: unset;
    width: 20px;
    height: 20px;
    border-radius: 5px;
    display: grid;
    place-items: center;
    color: var(--faint);
    opacity: 0;
    flex: none;
  }
  .tab:hover .x,
  .tab.active .x,
  .x:focus-visible {
    opacity: 1;
  }
  .x:hover {
    background: var(--panel-3);
    color: var(--ink);
  }
  .x:focus-visible {
    outline: 2px solid var(--accent);
  }
  .newtab {
    all: unset;
    width: 28px;
    height: 28px;
    margin: 0 0 3px 4px;
    border-radius: 6px;
    display: grid;
    place-items: center;
    color: var(--muted);
    cursor: pointer;
    flex: none;
  }
  .newtab:hover {
    background: var(--panel-2);
    color: var(--ink);
  }
  .newtab:focus-visible {
    outline: 2px solid var(--accent);
  }
  .view {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .pane {
    position: absolute;
    inset: 0;
  }
  .pane[hidden] {
    display: none;
  }
  .welcome {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 24px;
    gap: 6px;
  }
  h1 {
    margin: 0;
    font: 700 24px var(--display);
    letter-spacing: -0.02em;
  }
  .welcome p {
    margin: 0 0 14px;
    color: var(--muted);
    max-width: 420px;
  }
  .toast {
    position: fixed;
    right: 16px;
    bottom: 52px;
    z-index: 60;
    display: flex;
    align-items: flex-start;
    gap: 9px;
    max-width: min(440px, calc(100vw - 32px));
    padding: 11px 10px 11px 14px;
    border-radius: 10px;
    background: var(--panel-3);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    font-size: 13px;
    animation: rise 0.2s ease-out;
  }
  .toast :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .toast.error {
    border-color: color-mix(in srgb, var(--red) 50%, var(--line));
  }
  .toast.error > :global(svg) {
    color: var(--red);
  }
  .toast.ok > :global(svg) {
    color: var(--green);
  }
  .toast .x {
    opacity: 1;
  }
  @keyframes rise {
    from {
      transform: translateY(8px);
      opacity: 0;
    }
  }
  /* A narrow window keeps the connection readable and drops the words of the buttons. */
  @media (max-width: 1180px) {
    .tl,
    .ver {
      display: none;
    }
    .goto {
      width: 150px;
    }
  }
  .env,
  .ro {
    flex: none;
  }
  .chip b {
    min-width: 0;
  }
  @media (max-width: 720px) {
    .shell {
      grid-template-columns: 0 0 1fr;
    }
    .side {
      display: none;
    }
    .brand {
      width: auto;
    }
  }
</style>
