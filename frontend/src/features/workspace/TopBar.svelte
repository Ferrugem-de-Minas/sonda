<script lang="ts">
  /** The bar at the top: the connection in use and the ways to the rest of the app. */
  import { pressed } from '../../lib/shortcuts';
  import { tr } from '../../lib/i18n';
  import logo from '../../assets/logo.svg';
  import { assistant } from '../../state/assistant.svelte';
  import { connections } from '../../state/connections.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import { runner } from '../../state/runner.svelte';
  import { tasks } from '../../state/tasks.svelte';
  import { editCount } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { isDemo, isTauri } from '../../api';
  import { environmentOf } from '../connections/environments';
  import Icon from '../../components/Icon.svelte';
  import McpButton from '../../mcp/McpButton.svelte';
  import type { SavedConnection } from '../../api/types';

  let { conn }: { conn: SavedConnection | null } = $props();

  const active = $derived(workspace.activeTab);
  const env = $derived(environmentOf(conn?.environment));
  const server = $derived(conn ? connections.servers[conn.id] : undefined);
  const schemaHere = $derived(active && 'schema' in active && active.schema ? active.schema : active?.kind === 'sql' ? runner.sqlSchema(active) : null);

  // Rows changed in any tab that aren't in the database yet.
  const unsaved = $derived(workspace.tabs.flatMap((t) => (t.kind === 'table' && editCount(t.edits) ? [{ id: t.id, n: editCount(t.edits) }] : [])));
  const unsavedCount = $derived(unsaved.reduce((a, t) => a + t.n, 0));
  function toUnsaved() {
    const i = unsaved.findIndex((t) => t.id === workspace.activeTabId);
    workspace.activeTabId = unsaved[(i + 1) % unsaved.length].id;
  }
</script>

<header class="top" class:prod={conn?.environment === 'production'}>
  <div class="brand">
    <img src={logo} width="22" height="22" alt="" draggable="false" />
    <span>Sonda</span>
    {#if isDemo}<span class="demo">{tr('protótipo', 'prototype')}</span>{/if}
  </div>

  <div class="where">
    {#if conn}
      <span class="chip" style:--c={conn.color ?? 'var(--faint)'}>
        <span class="led" class:live={!!server}></span>
        <b>{conn.name}</b>
        {#if server && schemaHere}<span class="crumb">›</span><span class="schemahere">{schemaHere}</span>{/if}
        {#if server}<span class="ver">{server.version.split(/[ ,(]/).slice(0, 2).join(' ')}</span>{/if}
        {#if env}<span class="env" style:--e={env.color}>{env.label}</span>{/if}
        {#if conn.readOnly}<span class="ro" title={tr('Somente leitura', 'Read-only')}><Icon name="lock" size={12} />{tr('leitura', 'read')}</span>{/if}
      </span>
    {/if}
  </div>

  {#if unsavedCount}<button class="unsavedpill" onclick={toUnsaved} title={tr('Ir para o que falta salvar', 'Go to what is not saved')}>{unsavedCount} {unsavedCount === 1 ? tr('alteração por salvar', 'unsaved change') : tr('alterações por salvar', 'unsaved changes')}</button>{/if}
  <button class="goto" onclick={() => (ui.palette = true)} title={tr('Ir para tabela, script ou ação', 'Go to a table, script or action') + prefs.hint('palette')}>
    <Icon name="search" size={14} /><span>{tr('Ir para…', 'Go to…')}</span>{#if prefs.keys('palette')}<kbd>{prefs.keys('palette')}</kbd>{/if}
  </button>

  <div class="tools">
    <button class="btn icon ghost" onclick={() => workspace.openHistory()} title={tr('Histórico de comandos', 'Command history') + prefs.hint('history')} aria-label={tr('Histórico de comandos', 'Command history')}><Icon name="history" size={15} /></button>
    <button class="btn sm ghost" onclick={() => workspace.openTasks()} title={tr('Exportações, backups e cópias guardados', 'Saved exports, backups and copies')}><Icon name="event" size={14} /><span class="tl">{tr('Tarefas', 'Tasks')}</span>{#if tasks.all.some((t) => t.runs[0] && !t.runs[0].ok)}<span class="taskbad" title={tr('A última execução de uma tarefa falhou', 'The last run of a task failed')}></span>{/if}</button>
    <button class="btn sm ghost" onclick={() => workspace.newSqlTab()} title={tr('Novo editor SQL', 'New SQL editor') + prefs.hint('new_editor')}><Icon name="plus" size={14} />{tr('Editor SQL', 'SQL editor')}</button>
    <button class="btn icon ghost aibtn" class:on={ui.shownPanel === 'details'} disabled={!['sql', 'table'].includes(active?.kind ?? '')} onclick={() => ui.toggleDetails()} title={tr('Detalhes da linha ou da tabela', 'Details of the row or table') + prefs.hint('details')} aria-label={tr('Detalhes', 'Details')} aria-pressed={ui.shownPanel === 'details'}><Icon name="record" size={15} /></button>
    <button class="btn sm ghost aibtn" class:on={ui.aiOpen} onclick={() => ui.toggleAi()} title={tr('Assistente com o Claude', 'Assistant with Claude') + prefs.hint('assistant')} aria-pressed={ui.aiOpen}><Icon name="sparkle" size={14} /><span class="tl">{tr('Assistente', 'Assistant')}</span></button>
    {#if isTauri && !isDemo}<McpButton />{/if}
    <button class="btn icon ghost" aria-label={tr('Tema e preferências', 'Theme and preferences')} title={tr('Tema e preferências', 'Theme and preferences') + prefs.hint('settings')} onclick={() => (ui.dialog = { kind: 'settings' })}>
      <Icon name="gear" />
    </button>
  </div>
</header>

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
  .aibtn.on {
    color: var(--accent);
    background: var(--accent-soft);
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
  .top.prod {
    box-shadow: inset 0 2px 0 #ef5a3c;
  }
  .tools {
    display: flex;
    gap: 4px;
    align-items: center;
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
    .brand {
      width: auto;
    }
  }
</style>
