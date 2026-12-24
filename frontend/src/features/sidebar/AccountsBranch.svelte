<script lang="ts">
  /** The accounts of a server, at the end of its connection. */
  import { type SavedConnection } from '../../api/types';
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { accountKey } from './objects';
  import { tree } from './tree.svelte';
  import Icon from '../../components/Icon.svelte';

  let { c }: { c: SavedConnection } = $props();

  const aOpen = $derived(!!catalog.expanded[`a:${c.id}`]);
  const acc = $derived(tree.accounts[c.id]);
</script>

<div class="node lvl1" role="treeitem" aria-selected="false" aria-expanded={aOpen}>
  <button class="row" onclick={() => tree.clickAccounts(c.id)} oncontextmenu={(e) => { e.preventDefault(); tree.open({ x: e.clientX, y: e.clientY }, [{ label: tr('Abrir contas e permissões', 'Open accounts and permissions'), icon: 'users', action: () => workspace.openAdmin(c.id, 'usuarios') }, { label: tr('Atualizar', 'Refresh'), icon: 'refresh', action: () => tree.loadAccounts(c.id, true) }]); }}>
    <span class="chev" class:open={aOpen}><Icon name="chevron" size={12} /></span>
    <span class="ico acc"><Icon name="users" size={15} /></span>
    <span class="name">{tr('Contas', 'Accounts')}</span>
    {#if Array.isArray(acc)}<span class="count">{acc.length}</span>{/if}
  </button>
</div>
{#if aOpen}
  {#if acc === 'loading'}
    <div class="hint lvl2"><span class="spin"></span>{tr('Carregando', 'Loading')}</div>
  {:else if acc && !Array.isArray(acc)}
    <div class="hint lvl2 err">{acc.error}</div>
  {:else if Array.isArray(acc)}
    {#each acc.filter((u) => tree.matches(u.name)) as u (accountKey(u))}
      <div class="node lvl2" role="treeitem" aria-selected="false">
        <button class="row" onclick={() => workspace.openAdmin(c.id, 'usuarios', null, accountKey(u))} title={[accountKey(u), u.superuser ? tr('superusuário', 'superuser') : '', u.canLogin ? '' : tr('papel (não entra)', "role (can't log in)"), ...u.flags].filter(Boolean).join('\n')}>
          <span class="chev hide"><Icon name="chevron" size={12} /></span>
          <span class="ico" class:acc={u.canLogin}><Icon name={u.canLogin ? 'user' : 'users'} size={14} /></span>
          <span class="name">{u.name}{#if u.host}<span class="args">@{u.host}</span>{/if}</span>
          {#if u.current}<span class="tag">{tr('você', 'you')}</span>{:else if u.superuser}<span class="tag">super</span>{/if}
        </button>
      </div>
    {/each}
  {/if}
{/if}
