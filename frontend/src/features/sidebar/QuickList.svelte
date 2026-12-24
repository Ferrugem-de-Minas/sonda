<script lang="ts">
  /** The pinned or the recent objects of a connection. */
  import { type Favorite } from '../../api/generated/Favorite';
  import { type SavedConnection } from '../../api/types';
  import { catalog } from '../../state/catalog.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { objectMenu } from './objectMenu';
  import { hasColumns, idOf } from './objects';
  import { tree } from './tree.svelte';
  import Icon from '../../components/Icon.svelte';
  import PinButton from './PinButton.svelte';

  let { c, id, label, icon, list }: { c: SavedConnection; id: string; label: string; icon: string; list: Favorite[] } = $props();
</script>

{#if list.length}
  {@const key = `${id}:${c.id}`}
  {@const open = catalog.expanded[key] ?? true}
  <div class="node lvl1" role="treeitem" aria-selected="false" aria-expanded={open}>
    <button class="row" onclick={() => tree.toggle(key, !open)}>
      <span class="chev" class:open><Icon name="chevron" size={12} /></span>
      <span class="ico"><Icon name={icon} size={14} /></span>
      <span class="name">{label}</span>
      <span class="count">{list.length}</span>
    </button>
  </div>
  {#if open}
    {#each list as f (f.schema + '.' + f.name)}
      {@const o = tree.objects(c.id, f.schema)?.find((x) => x.name === f.name)}
      {@const on = tree.picked === idOf(c.id, f.schema, f.kind, f.name)}
      <div class="node lvl2" class:picked={on} role="treeitem" aria-selected={on}>
        <button class="row" draggable={hasColumns(f.kind)} ondragstart={(e) => tree.dragTable(e, c.id, f.schema, f.name)} ondragend={() => (catalog.draggedTable = null)} onclick={() => workspace.openTable(c.id, f.schema, f.name, f.kind)} oncontextmenu={(e) => objectMenu(e, c, f.schema, o ?? { name: f.name, kind: f.kind, comment: null, rowEstimate: null, detail: null })} title="{f.schema}.{f.name}">
          <span class="chev hide"><Icon name="chevron" size={12} /></span>
          <span class="ico k-{f.kind}"><Icon name={f.kind === 'system' ? 'table' : f.kind} size={14} /></span>
          <span class="name">{f.name}<span class="note">{f.schema}</span></span>
        </button>
        <PinButton connId={c.id} schema={f.schema} name={f.name} kind={f.kind} />
      </div>
    {/each}
  {/if}
{/if}
