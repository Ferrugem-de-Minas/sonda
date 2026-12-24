<script lang="ts">
  /** What the open object is and what can be done with it. */
  import { tr } from '../../lib/i18n';
  import { formatBytes, formatCount } from '../../lib/units';
  import { connections } from '../../state/connections.svelte';
  import { library } from '../../state/library.svelte';
  import { loader } from '../../state/loader.svelte';
  import { type TableTab } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import Icon from '../../components/Icon.svelte';

  let { tab, onOpen }: { tab: TableTab; onOpen: () => void } = $props();

  const conn = $derived(connections.get(tab.connId));
  const d = $derived(tab.details);
  const pinned = $derived(library.isFavorite(tab.connId, tab.schema, tab.name));
  const KIND: Record<string, string> = {
    table: tr('Tabela', 'Table'),
    partitioned: tr('Tabela particionada', 'Partitioned table'),
    view: 'View',
    matview: tr('View materializada', 'Materialized view'),
    dictionary: tr('Dicionário', 'Dictionary'),
    foreign: tr('Tabela estrangeira', 'Foreign table'),
    function: tr('Função', 'Function'),
    procedure: tr('Procedimento', 'Procedure'),
    sequence: tr('Sequência', 'Sequence'),
    trigger: 'Trigger',
    package: tr('Pacote', 'Package'),
    synonym: tr('Sinônimo', 'Synonym'),
    type: tr('Tipo', 'Type'),
    event: tr('Evento agendado', 'Scheduled event'),
    extension: tr('Extensão', 'Extension'),
    system: tr('Tabela do sistema', 'System table'),
  };
</script>

<header class="head">
  <div class="title">
    <span class="kindicon"><Icon name={tab.objKind === 'system' ? 'table' : tab.objKind} size={18} /></span>
    <div>
      <h2><span class="schema">{tab.schema}.</span>{tab.name}</h2>
      <p>
        {KIND[tab.objKind] ?? tab.objKind}
        {#if d?.engine && d.engine !== 'View' && d.engine !== 'Dictionary'}· {d.engine}{/if}
        {#if d?.rowEstimate != null}· ~{formatCount(d.rowEstimate)} {tr('linhas', 'rows')}{/if}
        {#if d?.sizeBytes != null}· {formatBytes(d.sizeBytes)}{/if}
        {#if conn}· <span class="connname" style:--c={conn.color ?? 'var(--faint)'}>{conn.name}</span>{/if}
        {#if d?.comment}<span class="comment">— {d.comment}</span>{/if}
      </p>
    </div>
  </div>
  <div class="actions">
    {#if ['table', 'partitioned'].includes(tab.objKind) && !conn?.readOnly}
      <button class="btn sm" onclick={() => workspace.openDesign(tab.connId, tab.schema, tab.name)}><Icon name="edit" size={14} />{tr('Editar estrutura', 'Edit structure')}</button>
    {/if}
    <button class="btn sm" onclick={onOpen}><Icon name="sql" size={14} />{tr('Abrir no editor', 'Open in editor')}</button>
    <button class="btn sm icon ghost" class:on={pinned} aria-pressed={pinned} title={pinned ? tr('Soltar do alto da árvore', 'Unpin from the top of the tree') : tr('Fixar no alto da árvore', 'Pin to the top of the tree')} aria-label={tr('Fixar', 'Pin')} onclick={() => library.toggleFavorite(tab.connId, tab.schema, tab.name, tab.objKind)}><Icon name="pin" size={15} /></button>
    <button class="btn sm icon ghost" title={tr('Atualizar', 'Refresh')} aria-label={tr('Atualizar', 'Refresh')} onclick={() => loader.refreshTable(tab, tab.view === 'data')}><Icon name="refresh" size={15} /></button>
  </div>
</header>

<style>
  .btn.on {
    color: var(--accent);
    border-color: var(--accent);
  }
  .head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    padding: 14px 18px 10px;
  }
  .title {
    display: flex;
    gap: 12px;
    align-items: center;
    min-width: 0;
  }
  .kindicon {
    width: 36px;
    height: 36px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h2 {
    margin: 0;
    font: 600 18px/1.2 var(--display);
    letter-spacing: -0.01em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .schema {
    color: var(--faint);
    font-weight: 500;
  }
  .head p {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .connname::before {
    content: '';
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--c);
    margin-right: 5px;
    vertical-align: 1px;
  }
  .comment {
    font-style: italic;
  }
  .actions {
    display: flex;
    gap: 6px;
    flex: none;
  }
</style>
