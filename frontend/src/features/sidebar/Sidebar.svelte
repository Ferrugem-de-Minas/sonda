<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { projects } from '../../state/projects.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { connectionRows } from './connectionTree';
  import { folderMenu, projectMenu } from './connectionMenu';
  import { idOf } from './objects';
  import { tree } from './tree.svelte';
  import ContextMenu from '../../components/ContextMenu.svelte';
  import Icon from '../../components/Icon.svelte';
  import ConnectionBranch from './ConnectionBranch.svelte';
  import ScriptsPanel from './ScriptsPanel.svelte';
  import './tree.css';

  const openTab = $derived(workspace.activeTab?.kind === 'table' ? idOf(workspace.activeTab.connId, workspace.activeTab.schema, workspace.activeTab.objKind, workspace.activeTab.name) : '');
  $effect(() => {
    if (openTab) tree.picked = openTab;
  });
  const rows = $derived(connectionRows(projects.mine, (f) => catalog.expanded[`d:${f}`] === false));
</script>

<aside class="side">
  <button class="project" onclick={projectMenu} aria-haspopup="menu" title={tr('Trocar de projeto', 'Switch project')}>
    <Icon name="folder" size={14} /><span>{projects.current || tr('Todos os projetos', 'Every project')}</span><i><Icon name="chevron" size={11} /></i>
  </button>
  <div class="views" role="tablist" aria-label={tr('Painel lateral', 'Side panel')}>
    <button role="tab" aria-selected={ui.sideView === 'tree'} class:on={ui.sideView === 'tree'} onclick={() => ui.setSideView('tree')}><Icon name="db" size={13} />{tr('Conexões', 'Connections')}</button>
    <button role="tab" aria-selected={ui.sideView === 'scripts'} class:on={ui.sideView === 'scripts'} onclick={() => ui.setSideView('scripts')}><Icon name="script" size={13} />Scripts</button>
  </div>
  <div class="top">
    <div class="search">
      <Icon name="search" size={14} />
      <input class="input" placeholder={ui.sideView === 'scripts' ? tr('Filtrar scripts', 'Filter scripts') : tr('Filtrar objetos', 'Filter objects')} bind:value={catalog.filter} aria-label={ui.sideView === 'scripts' ? tr('Filtrar scripts', 'Filter scripts') : tr('Filtrar objetos', 'Filter objects')} />
      {#if catalog.filter}<button class="clear" aria-label={tr('Limpar filtro', 'Clear filter')} onclick={() => (catalog.filter = '')}><Icon name="close" size={12} /></button>{/if}
    </div>
    {#if ui.sideView === 'tree'}<button class="btn icon ghost" title={tr('Nova conexão', 'New connection')} aria-label={tr('Nova conexão', 'New connection')} onclick={() => (ui.dialog = { kind: 'connection', config: null })}><Icon name="plus" /></button>{/if}
  </div>

  {#if ui.sideView === 'scripts'}
    <ScriptsPanel />
  {:else}
  <div class="tree sidetree scroll-thin" role="tree" tabindex="-1" ondragover={(e) => tree.dragged && e.preventDefault()} ondrop={(e) => tree.dropIn(e, '')}>
    {#if projects.mine.length === 0}
      <div class="first">
        <p>{tr('Nenhuma conexão ainda.', 'No connections yet.')}</p>
        <button class="btn primary" onclick={() => (ui.dialog = { kind: 'connection', config: null })}><Icon name="plus" />{tr('Nova conexão', 'New connection')}</button>
      </div>
    {/if}

    {#each rows as r ('folder' in r ? `d:${r.folder}` : r.conn.id)}
      {#if 'folder' in r}
        {@const fOpen = catalog.expanded[`d:${r.folder}`] !== false}
        <div class="node lvl0 folder" class:over={tree.over === r.folder} style:--d={r.depth} role="treeitem" aria-selected="false" aria-expanded={fOpen} tabindex="-1" ondragover={(e) => tree.dragged && (e.preventDefault(), (tree.over = r.folder))} ondragleave={() => (tree.over = null)} ondrop={(e) => tree.dropIn(e, r.folder)}>
          <button class="row" onclick={() => (catalog.expanded[`d:${r.folder}`] = !fOpen)} oncontextmenu={(e) => folderMenu(e, r.folder)}>
            <span class="chev" class:open={fOpen}><Icon name="chevron" size={12} /></span>
            <span class="ico"><Icon name="folder" size={15} /></span>
            <span class="name">{r.label}</span>
            <span class="count">{r.count}</span>
          </button>
        </div>
      {:else}
        <ConnectionBranch c={r.conn} depth={r.depth} />
      {/if}
    {/each}
  </div>
  {#if tree.chosenOnes.length}
    <div class="chosenbar">
      <span>{tree.chosenOnes.length === 1 ? tr('Ctrl+clique em outra conexão', 'Ctrl+click another connection') : tr(`${tree.chosenOnes.length} conexões escolhidas`, `${tree.chosenOnes.length} connections picked`)}</span>
      {#if tree.chosenOnes.length > 1}<button class="btn sm primary" onclick={() => tree.together()}><Icon name="link" size={13} />{tr('Consultar juntos', 'Query together')}</button>{/if}
      <button class="btn sm icon ghost" aria-label={tr('Desmarcar', 'Clear the selection')} title={tr('Desmarcar', 'Clear the selection')} onclick={() => (tree.chosen = [])}><Icon name="close" size={12} /></button>
    </div>
  {/if}
  {/if}
</aside>

{#if tree.menu}<ContextMenu x={tree.menu.x} y={tree.menu.y} items={tree.menu.items} onClose={() => (tree.menu = null)} />{/if}

<style>
  .project {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 8px 10px 0;
    padding: 6px 9px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--ink);
    font: 600 13px var(--font);
    text-align: left;
    cursor: pointer;
  }
  .project:hover {
    border-color: var(--line);
    background: var(--panel-2);
  }
  .project:focus-visible {
    outline: 2px solid var(--accent);
  }
  .project span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .project i {
    display: flex;
    color: var(--faint);
    transform: rotate(90deg);
  }
  .side {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--panel);
    border-right: 1px solid var(--line);
  }
  .views {
    display: flex;
    gap: 2px;
    margin: 10px 10px 0;
    padding: 2px;
    border-radius: 8px;
    background: var(--panel-2);
    border: 1px solid var(--line-soft);
  }
  .views button {
    all: unset;
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 24px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--muted);
    cursor: pointer;
    transition: background 0.12s, color 0.12s;
  }
  .views button:hover {
    color: var(--ink-2);
  }
  .views button.on {
    background: var(--panel-3);
    color: var(--ink);
    box-shadow: 0 1px 0 var(--line);
  }
  .views button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  @media (prefers-reduced-motion: reduce) {
    .views button {
      transition: none;
    }
  }
  .top {
    display: flex;
    gap: 6px;
    padding: 10px 10px 8px;
    align-items: center;
  }
  .search {
    position: relative;
    flex: 1;
    display: flex;
    align-items: center;
    color: var(--faint);
  }
  .search :global(svg) {
    position: absolute;
    left: 9px;
  }
  .search .input {
    width: 100%;
    padding-left: 29px;
    height: 30px;
    font-size: 13px;
  }
  .clear {
    all: unset;
    position: absolute;
    right: 7px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 4px;
    cursor: pointer;
  }
  .clear :global(svg) {
    position: static;
  }
  .clear:hover {
    color: var(--ink);
    background: var(--panel-3);
  }
  .tree {
    flex: 1;
    overflow: auto;
    padding: 2px 6px 16px;
    font-size: 13px;
  }
  .chosenbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 8px 8px 12px;
    border-top: 1px solid var(--line);
    background: var(--panel-2);
    font-size: 12.5px;
  }
  .chosenbar span {
    flex: 1;
    min-width: 0;
  }
</style>
