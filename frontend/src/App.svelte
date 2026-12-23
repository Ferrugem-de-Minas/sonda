<script lang="ts">
  import { tr } from './lib/i18n';
  import logo from './assets/logo.svg';
  import { onMount } from 'svelte';
  import { app } from './state/app.svelte';
  import { isDemo, isTauri } from './api';
  import Sidebar from './features/sidebar/Sidebar.svelte';
  import SqlTabView from './features/sql/SqlTabView.svelte';
  import TableTabView from './features/table/TableTabView.svelte';
  import ConnectionDialog from './features/connections/ConnectionDialog.svelte';
  import DriversDialog from './features/connections/DriversDialog.svelte';
  import ImportConnectionsDialog from './features/connections/ImportConnectionsDialog.svelte';
  import PasswordDialog from './features/connections/PasswordDialog.svelte';
  import ConfirmDialog from './components/ConfirmDialog.svelte';
  import VariablesDialog from './features/sql/VariablesDialog.svelte';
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
  import AiPanel from './features/assistant/AiPanel.svelte';
  import { applyTheme } from './lib/themes';
  import Icon from './components/Icon.svelte';
  import McpButton from './mcp/McpButton.svelte';
  import McpHost from './mcp/McpHost.svelte';

  let sideW = $state(Number(localStorage.getItem('sonda.side') ?? 280));
  let aiW = $state(Number(localStorage.getItem('sonda.aiWidth') ?? 420));

  function dragAi(e: PointerEvent) {
    const start = e.clientX;
    const w0 = aiW;
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const move = (ev: PointerEvent) => (aiW = Math.max(320, Math.min(760, w0 + start - ev.clientX)));
    const up = () => {
      el.removeEventListener('pointermove', move);
      el.removeEventListener('pointerup', up);
      localStorage.setItem('sonda.aiWidth', String(aiW));
    };
    el.addEventListener('pointermove', move);
    el.addEventListener('pointerup', up);
  }
  let ready = $state(false);
  let loadError = $state<string | null>(null);

  const active = $derived(app.activeTab);
  const activeConn = $derived(app.conn(active?.connId ?? app.activeConnId));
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
    if (app.dialog?.kind !== 'settings') applyTheme(app.settings.theme, systemDark);
  });
  $effect(() => {
    const root = document.documentElement.style;
    root.setProperty('--editor-font', `${app.settings.editorFont}px`);
    root.setProperty('--grid-font', `${app.settings.gridFont}px`);
  });

  let taskTimer: ReturnType<typeof setInterval> | undefined;
  $effect(() => () => clearInterval(taskTimer));

  onMount(async () => {
    try {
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

  function shortcuts(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if (!mod || app.dialog) return;
    const k = e.key.toLowerCase();
    if (k === 'f' && e.shiftKey) {
      // Inside the SQL editor the same keys format the script.
      if (e.defaultPrevented) return;
      const id = app.activeConnId ?? app.connections.find((c) => app.servers[c.id])?.id ?? app.connections[0]?.id;
      if (!id) return;
      e.preventDefault();
      app.openSearch(id);
    } else if (k === 't' && !e.shiftKey) {
      e.preventDefault();
      app.newSqlTab();
    } else if (k === 'w' && app.activeTabId) {
      e.preventDefault();
      app.requestClose(app.activeTabId);
    } else if (k === 'j' && !e.shiftKey) {
      e.preventDefault();
      app.toggleAi();
    } else if (k === ',') {
      e.preventDefault();
      app.dialog = { kind: 'settings' };
    } else if (e.key === 'Tab' && app.tabs.length > 1) {
      e.preventDefault();
      const i = app.tabs.findIndex((t) => t.id === app.activeTabId);
      const n = (i + (e.shiftKey ? -1 : 1) + app.tabs.length) % app.tabs.length;
      app.activeTabId = app.tabs[n].id;
    }
  }

  function tabIcon(t: (typeof app.tabs)[number]) {
    if (t.kind === 'sql') return t.filePath ? 'snippet' : 'sql';
    if (t.kind === 'sessions') return 'gear';
    if (t.kind === 'design') return 'edit';
    if (t.kind === 'er') return 'diagram';
    if (t.kind === 'search') return 'search';
    if (t.kind === 'tasks') return 'event';
    if (t.kind === 'compare') return 'compare';
    if (t.kind === 'debug') return 'bug';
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

<svelte:window onkeydown={shortcuts} />

<div class="shell" class:withai={app.aiOpen} style:--side="{sideW}px" style:--ai="{aiW}px">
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
          {#if server}<span class="ver">{server.version.split(/[ ,(]/).slice(0, 2).join(' ')}</span>{/if}
          {#if activeConn.readOnly}<span class="ro" title={tr('Somente leitura', 'Read-only')}><Icon name="lock" size={12} />{tr('leitura', 'read')}</span>{/if}
        </span>
      {/if}
    </div>

    <div class="tools">
      <button class="btn sm ghost" onclick={() => app.openTasks()} title={tr('Exportações, backups e cópias guardados', 'Saved exports, backups and copies')}><Icon name="event" size={14} />{tr('Tarefas', 'Tasks')}{#if app.tasks.some((t) => t.runs[0] && !t.runs[0].ok)}<span class="taskbad" title={tr('A última execução de uma tarefa falhou', 'The last run of a task failed')}></span>{/if}</button>
      <button class="btn sm ghost" onclick={() => app.newSqlTab()} title={tr('Novo editor SQL (Ctrl+T)', 'New SQL editor (Ctrl+T)')}><Icon name="plus" size={14} />{tr('Editor SQL', 'SQL editor')}</button>
      <button class="btn sm ghost aibtn" class:on={app.aiOpen} onclick={() => app.toggleAi()} title={tr('Assistente com o Claude (Ctrl+J)', 'Assistant with Claude (Ctrl+J)')} aria-pressed={app.aiOpen}><Icon name="sparkle" size={14} />{tr('Assistente', 'Assistant')}</button>
      {#if isTauri && !isDemo}<McpButton />{/if}
      <button class="btn icon ghost" aria-label={tr('Tema e preferências', 'Theme and preferences')} title={tr('Tema e preferências (Ctrl+,)', 'Theme and preferences (Ctrl+,)')} onclick={() => (app.dialog = { kind: 'settings' })}>
        <Icon name="gear" />
      </button>
    </div>
  </header>

  <aside class="side">
    <Sidebar />
  </aside>
  <div class="sidedrag" role="separator" aria-orientation="vertical" onpointerdown={dragSide}></div>

  <main class="main">
    {#if app.tabs.length > 0}
      <div class="tabs scroll-thin" role="tablist">
        {#each app.tabs as t (t.id)}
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
            <span class="tname">{t.title}</span>
            {#if t.kind === 'sql' && t.running}<span class="spin"></span>{/if}
            {#if (t.kind === 'sql' && t.inTransaction) || (t.kind === 'table' && (Object.keys(t.edits.changed).length || t.edits.deleted.length || t.edits.added.length)) || (t.kind === 'design' && !!t.design && JSON.stringify(t.design) !== t.saved)}<span class="unsaved" title={tr('Alterações pendentes', 'Pending changes')}></span>{:else if t.kind === 'sql' && t.dirty && t.filePath}<span class="unsaved file" title={tr('Arquivo não salvo', 'Unsaved file')}></span>{/if}
            <button class="x" aria-label={tr('Fechar aba', 'Close tab')} onclick={(e) => (e.stopPropagation(), app.requestClose(t.id))}><Icon name="close" size={12} /></button>
          </div>
        {/each}
        <button class="newtab" aria-label={tr('Novo editor', 'New editor')} title={tr('Novo editor SQL (Ctrl+T)', 'New SQL editor (Ctrl+T)')} onclick={() => app.newSqlTab()}><Icon name="plus" size={15} /></button>
      </div>
      <div class="view">
        {#each app.tabs as t (t.id)}
          <div class="pane" hidden={t.id !== app.activeTabId}>
            {#if t.kind === 'sql'}<SqlTabView tab={t} />{:else if t.kind === 'table'}<TableTabView tab={t} />{:else if t.kind === 'design'}<TableDesignView tab={t} />{:else if t.kind === 'er'}<ErTabView tab={t} />{:else if t.kind === 'search'}<SearchTabView tab={t} />{:else if t.kind === 'tasks'}<TasksTabView tab={t} />{:else if t.kind === 'compare'}<CompareTabView tab={t} />{:else if t.kind === 'debug'}<DebugTabView tab={t} />{:else}<AdminTabView tab={t} />{/if}
          </div>
        {/each}
      </div>
    {:else if ready}
      <div class="welcome">
        <div class="rings" aria-hidden="true"><span></span><span></span><span></span></div>
        {#if loadError}
          <h1>{tr('Não consegui iniciar', "Couldn't start")}</h1>
          <p>{loadError}</p>
        {:else if app.connections.length === 0}
          <h1>{tr('Conecte seu primeiro banco', 'Connect your first database')}</h1>
          <p>{tr('PostgreSQL, MySQL, SQLite ou ClickHouse. Cole um endereço de conexão ou preencha os campos.', 'PostgreSQL, MySQL, SQLite or ClickHouse. Paste a connection address or fill in the fields.')}</p>
          <button class="btn primary lg" onclick={() => (app.dialog = { kind: 'connection', config: null })}><Icon name="plus" />{tr('Nova conexão', 'New connection')}</button>
        {:else}
          <h1>{tr('Escolha uma conexão', 'Choose a connection')}</h1>
          <p>{tr('Clique duas vezes numa tabela para ver os dados, ou abra um editor SQL.', 'Double-click a table to see its data, or open an SQL editor.')}</p>
          <button class="btn primary lg" onclick={() => app.newSqlTab()}><Icon name="sql" />{tr('Novo editor SQL', 'New SQL editor')}</button>
        {/if}
        <div class="hints">
          <span><kbd>Ctrl</kbd> <kbd>T</kbd> {tr('novo editor', 'new editor')}</span>
          <span><kbd>Ctrl</kbd> <kbd>W</kbd> {tr('fecha a aba', 'closes the tab')}</span>
          <span><kbd>Ctrl</kbd> <kbd>Tab</kbd> {tr('próxima aba', 'next tab')}</span>
          <span><kbd>Ctrl</kbd> <kbd>,</kbd> {tr('tema e preferências', 'theme and preferences')}</span>
        </div>
      </div>
    {/if}
  </main>
  {#if app.aiOpen}
    <div class="aidrag" role="separator" aria-orientation="vertical" aria-label={tr('Largura do assistente', 'Assistant width')} onpointerdown={dragAi}></div>
    <aside class="assist"><AiPanel /></aside>
  {/if}
</div>

{#if app.dialog?.kind === 'connection'}
  {#key app.dialog}<ConnectionDialog config={app.dialog.config} />{/key}
{:else if app.dialog?.kind === 'drivers'}
  {#key app.dialog}<DriversDialog add={app.dialog.add} name={app.dialog.name} />{/key}
{:else if app.dialog?.kind === 'importConnections'}
  <ImportConnectionsDialog />
{:else if app.dialog?.kind === 'password'}
  <PasswordDialog connId={app.dialog.connId} />
{:else if app.dialog?.kind === 'confirm'}
  {#key app.dialog}<ConfirmDialog d={app.dialog} />{/key}
{:else if app.dialog?.kind === 'variables'}
  <VariablesDialog names={app.dialog.names} values={app.dialog.values} resolve={app.dialog.resolve} />
{:else if app.dialog?.kind === 'settings'}
  <SettingsDialog />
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
  .taskbad {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--red);
    margin-left: 2px;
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
    flex: 1;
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
  .rings {
    position: relative;
    width: 120px;
    height: 120px;
    margin-bottom: 18px;
  }
  .rings span {
    position: absolute;
    inset: 0;
    border-radius: 50%;
    border: 1.5px solid var(--accent);
    opacity: 0;
    animation: ping 3.6s cubic-bezier(0.2, 0.6, 0.3, 1) infinite;
  }
  .rings span:nth-child(2) {
    animation-delay: 1.2s;
  }
  .rings span:nth-child(3) {
    animation-delay: 2.4s;
  }
  .rings::after {
    content: '';
    position: absolute;
    left: 50%;
    top: 50%;
    width: 14px;
    height: 14px;
    margin: -7px;
    border-radius: 50%;
    background: var(--teal);
    box-shadow: 0 0 24px var(--teal);
  }
  @keyframes ping {
    0% {
      transform: scale(0.15);
      opacity: 0.9;
    }
    100% {
      transform: scale(1);
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .rings span {
      animation: none;
      opacity: 0.25;
    }
    .rings span:nth-child(1) {
      transform: scale(0.4);
    }
    .rings span:nth-child(2) {
      transform: scale(0.7);
    }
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
  .lg {
    height: 38px;
    padding: 0 18px;
    font-size: 14px;
  }
  .hints {
    display: flex;
    gap: 18px;
    margin-top: 26px;
    color: var(--faint);
    font-size: 12px;
    flex-wrap: wrap;
    justify-content: center;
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
