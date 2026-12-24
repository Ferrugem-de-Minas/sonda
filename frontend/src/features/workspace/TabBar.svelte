<script lang="ts">
  /** The open tabs, and the databases they use when there is more than one. */
  import { tr } from '../../lib/i18n';
  import { connections } from '../../state/connections.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import { projects } from '../../state/projects.svelte';
  import { tasks } from '../../state/tasks.svelte';
  import { editCount } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import InUseBar from './InUseBar.svelte';
  import { badge } from '../../lib/dialects.svelte';
  import { colorOf } from '../connections/databases';
  import Icon from '../../components/Icon.svelte';
  import type { Tab } from '../../state/types';

  /** The connections with open tabs. With more than one, each tab says which is its own. */
  const inUse = $derived([...new Set(projects.shownTabs.map((t) => t.connId))].flatMap((id) => connections.get(id) ?? []));
  const several = $derived(inUse.length > 1);

  const ICON: Partial<Record<Tab['kind'], string>> = { sessions: 'gear', design: 'edit', er: 'diagram', search: 'search', tasks: 'event', compare: 'compare', debug: 'bug', history: 'history', git: 'undo', builder: 'group', dashboard: 'chart', report: 'report' };
  function tabIcon(t: Tab) {
    if (t.kind === 'sql') return t.filePath ? 'snippet' : 'sql';
    if (t.kind === 'table') return t.objKind === 'system' ? 'table' : t.objKind;
    return ICON[t.kind] ?? 'gear';
  }

  let dragging = $state<string | null>(null);
  function dropOn(id: string) {
    if (!dragging || dragging === id) return;
    const from = workspace.tabs.findIndex((t) => t.id === dragging);
    const to = workspace.tabs.findIndex((t) => t.id === id);
    const [t] = workspace.tabs.splice(from, 1);
    workspace.tabs.splice(to, 0, t);
    dragging = null;
  }

  /** Something in the tab is not in the database yet. */
  const pending = (t: Tab) => (t.kind === 'sql' && t.inTransaction) || (t.kind === 'table' && editCount(t.edits) > 0) || (t.kind === 'design' && !!t.design && JSON.stringify(t.design) !== t.saved);
</script>

{#if several}<InUseBar list={inUse} />{/if}
<div class="tabs scroll-thin" class:several role="tablist">
  {#each projects.shownTabs as t (t.id)}
    {@const c = connections.get(t.connId)}
    <div
      class="tab"
      class:active={t.id === workspace.activeTabId}
      role="tab"
      tabindex="0"
      aria-selected={t.id === workspace.activeTabId}
      draggable="true"
      ondragstart={() => (dragging = t.id)}
      ondragover={(e) => e.preventDefault()}
      ondrop={() => dropOn(t.id)}
      onclick={() => (workspace.activeTabId = t.id)}
      onkeydown={(e) => e.key === 'Enter' && (workspace.activeTabId = t.id)}
      onauxclick={(e) => e.button === 1 && workspace.requestClose(t.id)}
      style:--c={c?.color ?? 'var(--faint)'}
      title={c ? `${c.name}${t.kind === 'table' ? ' · ' + t.schema + '.' + t.name : t.kind === 'sql' && t.filePath ? ' · ' + t.filePath : ''}` : ''}
    >
      <span class="ticon"><Icon name={tabIcon(t)} size={14} /></span>
      {#if several && c}<span class="tdb" style:--b={colorOf(c.jdbc?.driver, c.driver)}>{badge(c)}</span>{/if}
      <span class="tname">{t.title}</span>
      {#if several && c}<span class="tconn" class:prod={c.environment === 'production'}>{c.name}</span>{/if}
      {#if t.kind === 'sql' && t.running}<span class="spin"></span>{/if}
      {#if pending(t)}<span class="unsaved" title={tr('Alterações pendentes', 'Pending changes')}></span>{:else if t.kind === 'sql' && t.dirty && t.filePath}<span class="unsaved file" title={tr('Arquivo não salvo', 'Unsaved file')}></span>{/if}
      <button class="x" aria-label={tr('Fechar aba', 'Close tab')} onclick={(e) => (e.stopPropagation(), workspace.requestClose(t.id))}><Icon name="close" size={12} /></button>
    </div>
  {/each}
  <button class="newtab" aria-label={tr('Novo editor', 'New editor')} title={tr('Novo editor SQL', 'New SQL editor') + prefs.hint('new_editor')} onclick={() => workspace.newSqlTab()}><Icon name="plus" size={15} /></button>
</div>

<style>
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
</style>
