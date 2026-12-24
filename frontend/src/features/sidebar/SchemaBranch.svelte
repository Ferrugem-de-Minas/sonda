<script lang="ts">
  /** A schema of the tree, with its objects by kind and the columns of each table. */
  import { type SavedConnection, type SchemaInfo } from '../../api/types';
  import { tr } from '../../lib/i18n';
  import { formatCount } from '../../lib/units';
  import { catalog } from '../../state/catalog.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { objectMenu, schemaMenu } from './objectMenu';
  import { GROUPS, hasColumns, idOf, isNote } from './objects';
  import { tree } from './tree.svelte';
  import Icon from '../../components/Icon.svelte';
  import PinButton from './PinButton.svelte';

  let { c, s }: { c: SavedConnection; s: SchemaInfo } = $props();

  const sOpen = $derived(catalog.expanded[`s:${c.id}|${s.name}`] || (!!tree.filter && !!tree.objects(c.id, s.name)));
</script>

<div class="node lvl1" role="treeitem" aria-selected="false" aria-expanded={sOpen}>
  <button class="row" onclick={() => tree.clickSchema(c.id, s.name)} oncontextmenu={(e) => schemaMenu(e, c, s.name)} title={s.comment ?? s.name}>
    <span class="chev" class:open={sOpen}><Icon name="chevron" size={12} /></span>
    <span class="ico schema"><Icon name="schema" size={15} /></span>
    <span class="name">{s.name}</span>
    {#if s.system}<span class="tag">{tr('sistema', 'system')}</span>{/if}
  </button>
</div>
{#if sOpen}
  {@const objs = catalog.objects[`${c.id}|${s.name}`]}
  {#if objs === 'loading'}
    <div class="hint lvl2"><span class="spin"></span>{tr('Carregando', 'Loading')}</div>
  {:else if objs && !Array.isArray(objs)}
    <div class="hint lvl2 err">{objs.error}</div>
  {:else if Array.isArray(objs)}
    {#if objs.length === 0}<div class="hint lvl2">{tr('Esquema vazio', 'Empty schema')}</div>{/if}
    {#each GROUPS as g (g.label)}
      {@const items = objs.filter((o) => g.kinds.includes(o.kind) && tree.matches(o.name))}
      {#if items.length}
        {@const gk = `g:${c.id}|${s.name}|${g.label}`}
        {@const gOpen = catalog.expanded[gk] ?? (g.kinds.includes('table') || !!tree.filter)}
        <div class="node lvl2" role="treeitem" aria-selected="false" aria-expanded={gOpen}>
          <button class="row group" onclick={() => tree.toggle(gk, !gOpen)}>
            <span class="chev" class:open={gOpen}><Icon name="chevron" size={12} /></span>
            <span class="name">{g.label}</span>
            <span class="count">{items.length}</span>
          </button>
        </div>
        {#if gOpen}
          {#each items as o (o.kind + o.name + (o.detail ?? ''))}
            {@const ok = `o:${c.id}|${s.name}|${o.kind}|${o.name}`}
            {@const oOpen = catalog.expanded[ok]}
            {@const on = tree.picked === idOf(c.id, s.name, o.kind, o.name)}
            <div class="node lvl3" class:picked={on} role="treeitem" aria-selected={on} aria-expanded={hasColumns(o.kind) ? !!oOpen : undefined}>
              <button
                class="row"
                draggable={hasColumns(o.kind)}
                ondragstart={(e) => tree.dragTable(e, c.id, s.name, o.name)}
                ondragend={() => (catalog.draggedTable = null)}
                onclick={() => tree.clickObject(c.id, s.name, o)}
                ondblclick={() => workspace.openTable(c.id, s.name, o.name, o.kind)}
                oncontextmenu={(e) => objectMenu(e, c, s.name, o)}
                title={[o.name + (o.detail ? (isNote(o.kind) ? ` · ${o.detail}` : `(${o.detail})`) : ''), o.comment].filter(Boolean).join('\n')}
              >
                <span class="chev" class:open={oOpen} class:hide={!hasColumns(o.kind)}><Icon name="chevron" size={12} /></span>
                <span class="ico k-{o.kind}"><Icon name={o.kind === 'system' ? 'table' : o.kind} size={15} /></span>
                <span class="name">{o.name}{#if o.detail && isNote(o.kind)}<span class="note">{o.detail}</span>{:else if o.detail}<span class="args">({o.detail})</span>{/if}</span>
                {#if o.rowEstimate}<span class="count" title={tr('Linhas (estimativa)', 'Rows (estimate)')}>{formatCount(o.rowEstimate)}</span>{/if}
              </button>
              <PinButton connId={c.id} schema={s.name} name={o.name} kind={o.kind} />
            </div>
            {#if oOpen && hasColumns(o.kind)}
              {@const d = catalog.tableCache[`${c.id}|${s.name}|${o.name}`]}
              {#if !d}
                <div class="hint lvl4"><span class="spin"></span>{tr('Carregando', 'Loading')}</div>
              {:else}
                {#each d.columns as col (col.name)}
                  {@const fk = d.constraints.find((k) => k.kind === 'foreign' && k.columns.includes(col.name))}
                  <div class="node lvl4 col" role="treeitem" aria-selected="false" title={[col.name + ' ' + col.dataType, col.nullable ? '' : 'NOT NULL', col.default ? 'DEFAULT ' + col.default : '', col.comment ?? '', fk ? `→ ${fk.refTable}(${fk.refColumns.join(', ')})` : ''].filter(Boolean).join('\n')}>
                    <span class="ico" class:pk={col.primaryKey} class:fk={!!fk}><Icon name={col.primaryKey ? 'key' : fk ? 'link' : 'column'} size={13} /></span>
                    <span class="name">{col.name}</span>
                    <span class="type">{col.dataType}</span>
                  </div>
                {/each}
              {/if}
            {/if}
          {/each}
        {/if}
      {/if}
    {/each}
  {/if}
{/if}
