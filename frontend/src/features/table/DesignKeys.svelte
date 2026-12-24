<script lang="ts">
  /** The foreign keys of a table being designed. */
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import type { DesignTab } from '../../state/types';
  import type { ForeignKeyDesign } from '../../api/generated/ForeignKeyDesign';
  import type { TableDesign } from '../../api/generated/TableDesign';
  import Icon from '../../components/Icon.svelte';
  import ColumnPicker from './ColumnPicker.svelte';

  let { d, tab }: { d: TableDesign; tab: DesignTab } = $props();

  const ACTIONS = ['NO ACTION', 'RESTRICT', 'CASCADE', 'SET NULL', 'SET DEFAULT'];
  const ACTION_LABEL: Record<string, string> = {
    'NO ACTION': tr('Não fazer nada', 'Do nothing'),
    RESTRICT: tr('Impedir', 'Prevent'),
    CASCADE: tr('Em cascata', 'Cascade'),
    'SET NULL': tr('Deixar nulo', 'Set null'),
    'SET DEFAULT': tr('Usar o padrão', 'Set default'),
  };

  // Tables of the schema, for foreign keys.
  $effect(() => {
    void catalog.loadObjects(tab.connId, tab.schema);
  });
  const tables = $derived.by(() => {
    const list = catalog.objects[`${tab.connId}|${tab.schema}`];
    const names = Array.isArray(list) ? list.filter((o) => o.kind === 'table' || o.kind === 'partitioned').map((o) => o.name) : [];
    if (d.name && !names.includes(d.name)) names.unshift(d.name);
    return names;
  });
  let refColumns = $state<Record<string, string[]>>({});
  async function refCols(table: string) {
    if (!table || refColumns[table]) return;
    if (table === d.name) return;
    try {
      const t = await catalog.tableDetails(tab.connId, tab.schema, table);
      refColumns[table] = t.columns.map((c) => c.name);
    } catch {
      refColumns[table] = [];
    }
  }
  const colsOf = (table: string) => (table === d.name ? d.columns.map((c) => c.name) : (refColumns[table] ?? []));

  function addFk() {
    const other = tables.find((t) => t !== d.name) ?? '';
    const fk: ForeignKeyDesign = { original: null, name: '', columns: [], refSchema: tab.schema, refTable: other, refColumns: [], onDelete: 'NO ACTION', onUpdate: 'NO ACTION' };
    d.foreignKeys.push(fk);
    void pickRef(d.foreignKeys[d.foreignKeys.length - 1], other);
  }
  async function pickRef(f: ForeignKeyDesign, table: string) {
    f.refTable = table;
    f.refSchema = tab.schema;
    await refCols(table);
    let pk: string[] = [];
    if (table === d.name) pk = [...d.primaryKey];
    else {
      try {
        const t = await catalog.tableDetails(tab.connId, tab.schema, table);
        pk = t.columns.filter((c) => c.primaryKey).map((c) => c.name);
      } catch {
        /* no key to suggest */
      }
    }
    f.refColumns = pk.slice(0, Math.max(1, f.columns.length || pk.length));
  }
  $effect(() => {
    for (const f of d.foreignKeys) void refCols(f.refTable);
  });
</script>

<section>
  <header>
    <h3>{tr('Chaves estrangeiras', 'Foreign keys')} <small>{d.foreignKeys.length}</small></h3>
    <button class="btn sm" onclick={addFk} disabled={!d.columns.length}><Icon name="plus" size={13} />{tr('Chave estrangeira', 'Foreign key')}</button>
  </header>
  {#if !d.foreignKeys.length}<p class="none">{tr('Nenhuma coluna aponta para outra tabela.', 'No column points to another table.')}</p>{/if}
  {#each d.foreignKeys as f, i (f)}
    <div class="fk" class:new={!f.original}>
      <div class="line">
        <input class="input mono iname" bind:value={f.name} placeholder={tr('nome gerado sozinho', 'name generated automatically')} aria-label={tr('Nome da chave estrangeira', 'Foreign key name')} spellcheck="false" />
        <button class="btn icon ghost sm del" title={tr('Excluir chave estrangeira', 'Delete foreign key')} aria-label={tr(`Excluir chave ${f.name}`, `Delete key ${f.name}`)} onclick={() => d.foreignKeys.splice(i, 1)}><Icon name="trash" size={13} /></button>
      </div>
      <div class="link">
        <div class="side">
          <span class="lbl">{tr('Colunas desta tabela', 'Columns of this table')}</span>
          <ColumnPicker list={f.columns} options={d.columns.map((c) => c.name)} label={tr('Adicionar coluna à chave', 'Add column to the key')} />
        </div>
        <span class="arrow"><Icon name="link" size={14} /></span>
        <div class="side">
          <span class="lbl">{tr('Apontam para', 'Point to')}</span>
          <select class="input mono" value={f.refTable} onchange={(e) => pickRef(f, e.currentTarget.value)} aria-label={tr('Tabela de destino', 'Target table')}>
            {#if !tables.includes(f.refTable)}<option value={f.refTable}>{f.refTable || tr('escolha a tabela', 'choose the table')}</option>{/if}
            {#each tables as t (t)}<option value={t}>{t}</option>{/each}
          </select>
          <ColumnPicker list={f.refColumns} options={colsOf(f.refTable)} label={tr('Adicionar coluna de destino', 'Add target column')} />
        </div>
      </div>
      <div class="actions">
        <label>{tr('Ao excluir a linha de destino', 'When the target row is deleted')}
          <select class="input" value={f.onDelete ?? 'NO ACTION'} onchange={(e) => (f.onDelete = e.currentTarget.value)}>
            {#each ACTIONS as a (a)}<option value={a}>{ACTION_LABEL[a]}</option>{/each}
          </select>
        </label>
        <label>{tr('Ao mudar a chave de destino', 'When the target key changes')}
          <select class="input" value={f.onUpdate ?? 'NO ACTION'} onchange={(e) => (f.onUpdate = e.currentTarget.value)}>
            {#each ACTIONS as a (a)}<option value={a}>{ACTION_LABEL[a]}</option>{/each}
          </select>
        </label>
      </div>
    </div>
  {/each}
</section>

<style>
  section header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 8px;
  }
  h3 {
    margin: 0;
    font: 600 12px var(--display);
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
  }
  h3 small {
    margin-left: 6px;
    color: var(--faint);
    font-weight: 500;
  }
  .fk.new {
    box-shadow: inset 2px 0 0 var(--green);
  }
  .del {
    color: var(--muted);
  }
  .del:hover {
    color: var(--red);
  }
  .iname {
    height: 28px;
    font-size: 12.5px;
  }
  .fk {
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 10px 10px 12px;
    margin-bottom: 8px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .line {
    display: flex;
    gap: 8px;
    justify-content: space-between;
  }
  .line .iname {
    max-width: 280px;
  }
  .link {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 28px minmax(0, 1fr);
    gap: 8px;
    align-items: start;
  }
  .side {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .side select.input {
    height: 28px;
    font-size: 12.5px;
  }
  .lbl {
    font-size: 11.5px;
    color: var(--muted);
  }
  .arrow {
    color: var(--faint);
    padding-top: 26px;
    display: grid;
    place-items: center;
  }
  .actions {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .actions label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 11.5px;
    color: var(--muted);
  }
  .actions select {
    height: 28px;
    font-size: 12.5px;
  }
  .none {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--muted);
  }
</style>
