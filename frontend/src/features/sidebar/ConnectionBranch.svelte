<script lang="ts">
  /** A connection of the tree and, once connected, what it has inside. */
  import { type SavedConnection } from '../../api/types';
  import { badge } from '../../lib/dialects.svelte';
  import { tr } from '../../lib/i18n';
  import { hasAccounts } from '../../lib/sql/serverSql';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { library } from '../../state/library.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { colorOf } from '../connections/databases';
  import { environmentOf } from '../connections/environments';
  import { connectionMenu } from './connectionMenu';
  import { tree } from './tree.svelte';
  import Icon from '../../components/Icon.svelte';
  import AccountsBranch from './AccountsBranch.svelte';
  import QuickList from './QuickList.svelte';
  import SchemaBranch from './SchemaBranch.svelte';

  let { c, depth }: { c: SavedConnection; depth: number } = $props();

  const env = $derived(environmentOf(c.environment));
  const on = $derived(!!connections.servers[c.id]);
  const open = $derived(on && catalog.expanded[`c:${c.id}`]);
</script>

<div class="branch" style:--d={depth}>
<div class="node lvl0" class:active={connections.activeId === c.id} class:chosen={tree.chosen.includes(c.id)} role="treeitem" aria-selected={connections.activeId === c.id} aria-expanded={open}>
  <button class="row" draggable="true" ondragstart={() => (tree.dragged = c)} ondragend={() => (tree.dragged = tree.over = null)} onclick={(e) => tree.click(c, e)} ondblclick={(e) => on && !e.ctrlKey && !e.metaKey && workspace.newSqlTab(c.id)} oncontextmenu={(e) => connectionMenu(e, c)}>
    <span class="chev" class:open><Icon name="chevron" size={12} /></span>
    <span class="badge" style:--b={colorOf(c.jdbc?.driver, c.driver)} style:--tag={c.color ?? 'transparent'}>{badge(c)}</span>
    <span class="name">{c.name}</span>
    {#if env}<span class="env" style:--e={env.color}>{env.short}</span>{/if}
    {#if c.readOnly}<span class="ro" title={tr('Somente leitura', 'Read-only')}><Icon name="lock" size={12} /></span>{/if}
    {#if connections.connecting[c.id]}<span class="spin"></span>
    {:else if on}<span class="live" title={tr('Conectado', 'Connected')}></span>
    {:else if connections.connectErrors[c.id]}<span class="bad" title={connections.connectErrors[c.id]}>!</span>{/if}
  </button>
  <button class="more" aria-label={tr('Ações da conexão', 'Connection actions')} onclick={(e) => connectionMenu(e, c)}><Icon name="dots" size={14} /></button>
</div>

{#if tree.confirming === c.id}
  <div class="confirm">
    <span>{tr('Excluir “', 'Delete “')}{c.name}”?</span>
    <button class="btn sm danger" onclick={() => { tree.confirming = null; void connections.remove(c.id); }}>{tr('Excluir', 'Delete')}</button>
    <button class="btn sm ghost" onclick={() => (tree.confirming = null)}>{tr('Cancelar', 'Cancel')}</button>
  </div>
{/if}

{#if open}
  <QuickList {c} id="f" label={tr('Fixadas', 'Pinned')} icon="pin" list={library.favorites.filter((f) => f.connId === c.id && tree.matches(f.name))} />
  <QuickList {c} id="r" label={tr('Recentes', 'Recent')} icon="history" list={library.recentOf(c.id).filter((f) => tree.matches(f.name))} />
  {#each (catalog.schemas[c.id] ?? []).filter((s) => catalog.showSystem || !s.system) as s (s.name)}
    <SchemaBranch {c} {s} />
  {/each}
  {#if hasAccounts(c) && catalog.schemas[c.id]}
    <AccountsBranch {c} />
  {/if}
  {#if (catalog.schemas[c.id] ?? []).some((s) => s.system)}
    <button class="sys lvl1" onclick={() => (catalog.showSystem = !catalog.showSystem)}>{catalog.showSystem ? tr('Ocultar', 'Hide') : tr('Mostrar', 'Show')} {tr('esquemas do sistema', 'system schemas')}</button>
  {/if}
{/if}
</div>
