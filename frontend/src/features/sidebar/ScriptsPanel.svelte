<script lang="ts">
  import { focus } from '../../lib/focus';
  import { untrack } from 'svelte';
  import { locale, tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { library } from '../../state/library.svelte';
  import { projects } from '../../state/projects.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { rpc, isDemo } from '../../api';
  import type { ScriptInfo } from '../../api/generated/ScriptInfo';
  import { git } from '../../state/git.svelte';
  import Icon from '../../components/Icon.svelte';
  import ContextMenu, { type MenuItem } from '../../components/ContextMenu.svelte';

  const filter = $derived(catalog.filter.trim().toLowerCase());
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);
  let renaming = $state<string | null>(null);
  let renameText = $state('');
  let confirming = $state<string | null>(null);
  let folded = $state<Record<string, boolean>>({});
  let folder = $state('');

  $effect(() => {
    void library.loadScripts();
    const project = projects.current;
    untrack(() => void git.refresh(project).catch(() => {}));
    if (!isDemo) rpc('scriptsFolder', {}).then((f) => (folder = f), () => {});
  });

  const shown = $derived(
    projects.shownScripts.filter((s) => !filter || s.name.toLowerCase().includes(filter) || s.folder.toLowerCase().includes(filter)),
  );
  const favorites = $derived(shown.filter((s) => s.favorite));
  const groups = $derived.by(() => {
    const m = new Map<string, ScriptInfo[]>();
    for (const s of shown) {
      const k = s.folder;
      if (!m.has(k)) m.set(k, []);
      m.get(k)!.push(s);
    }
    return [...m.entries()].sort((a, b) => a[0].localeCompare(b[0], locale));
  });
  const openPaths = $derived(new Set(workspace.tabs.filter((t) => t.kind === 'sql' && t.scriptPath).map((t) => (t as { scriptPath: string }).scriptPath)));
  const activePath = $derived.by(() => {
    const t = workspace.activeTab;
    return t?.kind === 'sql' ? t.scriptPath : null;
  });

  function ago(ms: number) {
    const s = Math.max(0, (Date.now() - ms) / 1000);
    if (s < 60) return tr('agora', 'now');
    if (s < 3600) return `${Math.floor(s / 60)} min`;
    if (s < 86400) return `${Math.floor(s / 3600)} h`;
    const d = Math.floor(s / 86400);
    if (d < 30) return `${d} d`;
    return new Date(ms).toLocaleDateString(locale, { day: '2-digit', month: 'short' });
  }

  function connOf(s: ScriptInfo) {
    return s.connId ? connections.get(s.connId) : undefined;
  }

  function newScript() {
    const conn = connections.activeId ?? projects.mine[0]?.id;
    if (!conn) {
      ui.dialog = { kind: 'connection', config: null };
      return;
    }
    // The file appears as soon as something is typed.
    workspace.newSqlTab(conn);
  }

  function startRename(s: ScriptInfo) {
    renaming = s.path;
    renameText = s.folder ? `${s.folder}/${s.name}` : s.name;
  }

  async function commitRename(s: ScriptInfo) {
    const to = renameText.trim();
    renaming = null;
    if (!to || to === (s.folder ? `${s.folder}/${s.name}` : s.name)) return;
    await library.renameScript(s, to);
  }

  function scriptMenu(e: MouseEvent, s: ScriptInfo) {
    e.preventDefault();
    const items: (MenuItem | '-')[] = [
      { label: tr('Abrir', 'Open'), icon: 'sql', action: () => library.openScript(s) },
      { label: s.favorite ? tr('Tirar dos favoritos', 'Remove from favorites') : tr('Adicionar aos favoritos', 'Add to favorites'), icon: 'star', action: () => library.setScriptMeta(s, { favorite: !s.favorite }) },
      { label: tr('Renomear ou mover…', 'Rename or move…'), icon: 'edit', action: () => startRename(s) },
      { label: tr('Copiar caminho', 'Copy path'), icon: 'copy', action: () => navigator.clipboard?.writeText(folder ? `${folder}/${s.path}` : s.path).catch(() => {}) },
      '-',
      { label: tr('Excluir…', 'Delete…'), icon: 'trash', danger: true, action: () => (confirming = s.path) },
    ];
    menu = { x: e.clientX, y: e.clientY, items };
  }
</script>

{#snippet row(s: ScriptInfo)}
  {@const c = connOf(s)}
  {#if renaming === s.path}
    <form class="rename" onsubmit={(e) => { e.preventDefault(); void commitRename(s); }}>
      <input class="input sm" bind:value={renameText} use:focus onblur={() => void commitRename(s)} onkeydown={(e) => e.key === 'Escape' && (renaming = null)} aria-label={tr('Novo nome', 'New name')} />
    </form>
  {:else}
    <div class="node" class:active={activePath === s.path} role="treeitem" aria-selected={activePath === s.path}>
      <button class="row" onclick={() => library.openScript(s)} oncontextmenu={(e) => scriptMenu(e, s)} title={[s.path, c ? tr(`Conexão: ${c.name}`, `Connection: ${c.name}`) : tr('Sem conexão', 'No connection'), `${s.size} bytes`].join('\n')}>
        <span class="ico" class:open={openPaths.has(s.path)}><Icon name="script" size={15} /></span>
        <span class="name">{s.name}</span>
        <span class="dot" style:background={c?.color ?? (c ? 'var(--muted)' : 'transparent')} style:border-color={c ? 'transparent' : 'var(--faint)'} title={c ? c.name : tr('Sem conexão', 'No connection')}></span>
        <span class="when">{ago(s.modified)}</span>
      </button>
      <button class="star" class:on={s.favorite} aria-label={s.favorite ? tr('Tirar dos favoritos', 'Remove from favorites') : tr('Adicionar aos favoritos', 'Add to favorites')} aria-pressed={s.favorite} onclick={() => library.setScriptMeta(s, { favorite: !s.favorite })}><Icon name="star" size={13} /></button>
    </div>
  {/if}
  {#if confirming === s.path}
    <div class="confirm">
      <span>{tr('Excluir “', 'Delete “')}{s.name}”?</span>
      <button class="btn sm danger" onclick={() => { confirming = null; void library.deleteScript(s); }}>{tr('Excluir', 'Delete')}</button>
      <button class="btn sm ghost" onclick={() => (confirming = null)}>{tr('Cancelar', 'Cancel')}</button>
    </div>
  {/if}
{/snippet}

<div class="panel">
  <div class="bar">
    <button class="btn sm" onclick={newScript} title={tr('Novo editor SQL; vira script ao digitar', 'New SQL editor; becomes a script as you type')}><Icon name="plus" size={13} />{tr('Novo script', 'New script')}</button>
    <button class="btn sm ghost" title={tr('Versões dos scripts, com o Git', 'Versions of the scripts, with Git')} onclick={() => workspace.openGit()}>{tr('Versões', 'Versions')}{#if git.status[projects.current]?.files.length}<span class="n">{git.status[projects.current]!.files.length}</span>{/if}</button>
    <button class="btn icon sm ghost" title={tr('Atualizar', 'Refresh')} aria-label={tr('Atualizar lista de scripts', 'Refresh script list')} onclick={() => library.loadScripts()}><Icon name="refresh" size={14} /></button>
  </div>

  <div class="list scroll-thin" role="tree">
    {#if projects.shownScripts.length === 0}
      <div class="empty">
        <Icon name="script" size={22} />
        <p>{tr('Tudo o que você digita no editor SQL fica salvo aqui, numa pasta por conexão.', 'Everything you type in the SQL editor is saved here, in one folder per connection.')}</p>
        <p class="sub">{tr('Feche e abra o Sonda à vontade: os scripts abertos voltam.', 'Close and open Sonda as you like: open scripts come back.')}</p>
      </div>
    {:else if shown.length === 0}
      <p class="none">{tr('Nenhum script com “', 'No scripts with “')}{catalog.filter}”.</p>
    {/if}

    {#if favorites.length}
      <div class="head"><Icon name="star" size={12} />{tr('Favoritos', 'Favorites')}<span class="n">{favorites.length}</span></div>
      {#each favorites as s (s.path)}{@render row(s)}{/each}
    {/if}

    {#each groups as [name, list] (name)}
      {@const shut = !!folded[name] && !filter}
      <button class="head fold" onclick={() => (folded[name] = !folded[name])} aria-expanded={!shut}>
        <span class="chev" class:open={!shut}><Icon name="chevron" size={11} /></span>
        <Icon name="folder" size={13} /><span class="fname">{name || tr('Sem pasta', 'No folder')}</span><span class="n">{list.length}</span>
      </button>
      {#if !shut}{#each list as s (s.path)}{@render row(s)}{/each}{/if}
    {/each}
  </div>

  {#if folder}<p class="where" title={folder}><span dir="ltr">{folder}</span></p>{/if}
</div>

{#if menu}<ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />{/if}

<style>
  .panel {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 10px 6px;
  }
  .bar .btn:first-child {
    flex: 1;
    justify-content: center;
  }
  .bar .n {
    padding: 0 5px;
    border-radius: 8px;
    background: var(--accent-soft);
    font: 11px var(--mono);
  }
  .list {
    flex: 1;
    overflow: auto;
    padding: 2px 6px 16px;
    font-size: 13px;
  }
  .head {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 10px 4px 3px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--muted);
    letter-spacing: 0.01em;
  }
  .fname {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .head .n {
    margin-left: auto;
    font: 11px var(--mono);
    color: var(--faint);
    font-weight: 400;
  }
  .head.fold {
    all: unset;
    box-sizing: border-box;
    width: calc(100% - 8px);
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 10px 4px 3px;
    font-size: 11.5px;
    font-weight: 600;
    color: var(--muted);
    cursor: pointer;
    border-radius: 5px;
  }
  .head.fold:hover {
    color: var(--ink-2);
  }
  .head.fold:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .chev {
    display: grid;
    transition: transform 0.15s;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .node {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: 6px;
  }
  .node:hover {
    background: var(--row-hover);
  }
  .node.active {
    background: var(--sel);
  }
  .row {
    all: unset;
    box-sizing: border-box;
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 7px;
    height: 28px;
    padding: 0 4px 0 24px;
    cursor: pointer;
    color: var(--ink-2);
    white-space: nowrap;
    border-radius: 6px;
  }
  .row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .node.active .row {
    color: var(--ink);
  }
  .ico {
    display: grid;
    color: var(--faint);
  }
  .ico.open {
    color: var(--accent);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    border: 1px solid transparent;
    flex: none;
  }
  .when {
    font: 10.5px var(--mono);
    color: var(--faint);
    min-width: 34px;
    text-align: right;
  }
  .star {
    all: unset;
    display: grid;
    place-items: center;
    width: 24px;
    height: 24px;
    margin-right: 2px;
    border-radius: 5px;
    color: var(--faint);
    opacity: 0;
    cursor: pointer;
    transition: opacity 0.12s, color 0.12s;
  }
  .node:hover .star,
  .star:focus-visible,
  .star.on {
    opacity: 1;
  }
  .star:hover {
    color: var(--yellow);
    background: var(--panel-3);
  }
  .star.on {
    color: var(--yellow);
  }
  .star.on :global(path) {
    fill: currentColor;
  }
  .star:focus-visible {
    outline: 2px solid var(--accent);
  }
  .rename {
    padding: 2px 4px;
  }
  .rename .input {
    width: 100%;
  }
  .confirm {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 8px 6px 34px;
    font-size: 12px;
    color: var(--ink-2);
  }
  .confirm span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .empty {
    display: grid;
    justify-items: center;
    gap: 6px;
    padding: 28px 16px;
    text-align: center;
    color: var(--faint);
  }
  .empty p {
    margin: 0;
    color: var(--muted);
    font-size: 12.5px;
    line-height: 1.45;
  }
  .empty .sub {
    color: var(--faint);
    font-size: 12px;
  }
  .none {
    padding: 12px;
    color: var(--muted);
    font-size: 12.5px;
  }
  .where {
    margin: 0;
    padding: 6px 12px 8px;
    border-top: 1px solid var(--line-soft);
    font: 10.5px var(--mono);
    color: var(--faint);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }
  @media (prefers-reduced-motion: reduce) {
    .chev,
    .star {
      transition: none;
    }
  }
</style>
