<script lang="ts">
  import { traits } from '../../lib/traits';
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { loader } from '../../state/loader.svelte';
  import type { DesignTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { rpc } from '../../api';
  import type { DesignResult } from '../../api/generated/DesignResult';
  import type { TableDesign } from '../../api/generated/TableDesign';
  import { COLUMN_TYPES } from '../../lib/columnTypes';
  import Icon from '../../components/Icon.svelte';
  import DesignColumns from './DesignColumns.svelte';
  import DesignIndexes from './DesignIndexes.svelte';
  import DesignKeys from './DesignKeys.svelte';
  import DesignSql from './DesignSql.svelte';
  import { removedColumns } from './designEdits';

  let { tab }: { tab: DesignTab } = $props();

  const conn = $derived(connections.get(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const readOnly = $derived(!!conn?.readOnly);
  const d = $derived(tab.design);
  const original = $derived<TableDesign | null>(tab.saved ? JSON.parse(tab.saved) : null);
  const dirty = $derived(!!d && JSON.stringify(d) !== tab.saved);
  const isNew = $derived(!tab.original);

  // ------------------------------------------------------------ preview

  let preview = $state<DesignResult | null>(null);
  let previewing = $state(false);
  let lastRun = $state<DesignResult | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const snapshot = d ? JSON.stringify(d) : '';
    clearTimeout(timer);
    if (!snapshot) return;
    timer = setTimeout(() => void refresh(snapshot), 300);
    return () => clearTimeout(timer);
  });
  async function refresh(snapshot: string) {
    previewing = true;
    try {
      const r = await rpc('designTable', { id: tab.connId, design: JSON.parse(snapshot), dryRun: true });
      if (d && JSON.stringify(d) === snapshot) {
        preview = r;
        lastRun = null;
      }
    } catch (e) {
      preview = { statements: [], saved: false, error: { message: String((e as Error).message ?? e) }, transactional: false } as DesignResult;
    } finally {
      previewing = false;
    }
  }

  const removedCols = $derived(d ? removedColumns(d, original) : []);

  // ------------------------------------------------------------ save

  async function save() {
    if (!d || !preview || preview.error || !preview.statements.length || readOnly) return;
    const destroys = preview.statements.filter((s) => /\bDROP (COLUMN|TABLE)\b/i.test(s)).length;
    if (destroys) {
      ui.confirm({
        title: tr('Excluir dados?', 'Delete data?'),
        body:
          removedCols.length
            ? tr(`As colunas ${removedCols.map((c) => c.name).join(', ')} e os dados delas serão apagados.`, `The columns ${removedCols.map((c) => c.name).join(', ')} and their data will be deleted.`)
            : tr('O SQLite vai recriar a tabela e copiar as linhas. Confira o SQL antes.', 'SQLite will recreate the table and copy the rows. Check the SQL first.'),
        sql: preview.statements.join(';\n') + ';',
        buttons: [{ label: tr('Salvar estrutura', 'Save structure'), tone: 'danger', action: () => apply() }],
      });
      return;
    }
    await apply();
  }

  let saving = $state(false);
  async function apply() {
    if (!d) return;
    saving = true;
    try {
      const design = $state.snapshot(d) as TableDesign;
      const r = await rpc('designTable', { id: tab.connId, design });
      lastRun = r;
      if (!r.saved) {
        ui.notify(r.error?.message ?? tr('A estrutura não foi salva.', 'The structure was not saved.'), 'error');
        return;
      }
      ui.notify(isNew ? tr(`Tabela ${design.name} criada`, `Table ${design.name} created`) : tr('Estrutura salva', 'Structure saved'), 'ok');
      const before = tab.original;
      tab.original = design.name;
      tab.title = tr(`Estrutura · ${design.name}`, `Structure · ${design.name}`);
      await catalog.loadObjects(tab.connId, tab.schema, true);
      for (const t of workspace.tabs) {
        if (t.kind === 'table' && t.connId === tab.connId && t.schema === tab.schema && (t.name === before || t.name === design.name)) {
          t.name = design.name;
          t.title = design.name;
          void loader.refreshTable(t);
        }
      }
      await loader.loadDesign(tab);
      lastRun = null;
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    } finally {
      saving = false;
    }
  }

  function discard() {
    if (!tab.saved) return;
    tab.design = JSON.parse(tab.saved);
  }

  const shown = $derived(lastRun ?? preview);
  const count = $derived(preview?.statements.length ?? 0);
</script>

<div class="design">
  <div class="bar">
    <div class="title">
      <Icon name="table" size={16} />
      <h2>{isNew ? tr('Nova tabela', 'New table') : tr('Estrutura', 'Structure')}</h2>
      <span class="where">{conn?.name} · {tab.schema}</span>
    </div>
    <span class="grow"></span>
    {#if dirty}<span class="pending">{count ? tr(`${count} ${count === 1 ? 'comando' : 'comandos'} a aplicar`, `${count} ${count === 1 ? 'command' : 'commands'} to apply`) : tr('Mudanças sem efeito', 'Changes without effect')}</span>{/if}
    <button class="btn" onclick={discard} disabled={!dirty || saving}><Icon name="undo" size={14} />{tr('Descartar', 'Discard')}</button>
    <button class="btn primary" onclick={save} disabled={!dirty || saving || readOnly || !preview || !!preview.error || !count}>
      <Icon name="save" size={14} />{isNew ? tr('Criar tabela', 'Create table') : tr('Salvar estrutura', 'Save structure')}
    </button>
  </div>

  {#if tab.loading}
    <div class="empty"><span class="spin"></span></div>
  {:else if tab.error}
    <div class="empty err"><Icon name="warn" size={16} /><p>{tab.error}</p></div>
  {:else if d}
    <div class="body">
      <div class="form scroll-thin">
        {#if readOnly}<div class="note warn"><Icon name="lock" size={14} />{tr('Conexão somente leitura: você pode ver o SQL, mas não salvar.', 'Read-only connection: you can see the SQL, but not save.')}</div>{/if}
        <div class="head-fields">
          <label class="field name">
            <span>{tr('Nome da tabela', 'Table name')}</span>
            <input class="input mono" bind:value={d.name} placeholder={tr('clientes', 'customers')} spellcheck="false" />
          </label>
          {#if traits(dialect).comments}
            <label class="field">
              <span>{tr('Comentário', 'Comment')}</span>
              <input class="input" value={d.comment ?? ''} oninput={(e) => (d.comment = e.currentTarget.value || null)} placeholder={tr('Para que serve a tabela', 'What the table is for')} />
            </label>
          {/if}
        </div>

        <DesignColumns {d} {original} {isNew} {dialect} listId="types-{tab.id}" />
        {#if traits(dialect).relations}
          <DesignIndexes {d} {tab} />
          <DesignKeys {d} {tab} />
        {:else}
          <p class="hint">{tr('No ClickHouse a chave vira o ORDER BY da tabela, com o motor MergeTree. Ela só pode ser escolhida ao criar a tabela.', "In ClickHouse the key becomes the table's ORDER BY, with the MergeTree engine. It can only be chosen when creating the table.")}</p>
        {/if}
      </div>

      <DesignSql {tab} {shown} ran={!!lastRun} busy={previewing} />
    </div>
    <datalist id="types-{tab.id}">
      {#each COLUMN_TYPES[dialect] ?? [] as t (t)}<option value={t}></option>{/each}
    </datalist>
  {/if}
</div>

<style>
  .design {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
    border-bottom: 1px solid var(--line);
  }
  .title {
    display: flex;
    align-items: center;
    gap: 9px;
    color: var(--muted);
    min-width: 0;
  }
  h2 {
    margin: 0;
    font: 600 15px var(--display);
    color: var(--ink);
  }
  .where {
    font-size: 12.5px;
    white-space: nowrap;
  }
  .grow {
    flex: 1;
  }
  .pending {
    font-size: 12.5px;
    color: var(--accent);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(300px, 34%);
  }
  .form {
    overflow: auto;
    padding: 18px 20px 40px;
    display: flex;
    flex-direction: column;
    gap: 22px;
  }
  .head-fields {
    display: grid;
    grid-template-columns: minmax(200px, 320px) minmax(0, 1fr);
    gap: 14px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--muted);
  }
  .field.name input {
    font-size: 14px;
    font-weight: 600;
  }
  .hint {
    margin: 4px 0 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .note {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 9px 11px;
    border-radius: 7px;
    font-size: 12.5px;
    line-height: 1.45;
    background: color-mix(in srgb, var(--teal) 10%, transparent);
    color: var(--ink-2);
  }
  .note :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--teal);
  }
  .note.warn {
    background: color-mix(in srgb, var(--yellow) 10%, transparent);
  }
  .note.warn :global(svg) {
    color: var(--yellow);
  }
  .empty {
    flex: 1;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .empty.err {
    color: var(--red);
    display: flex;
    gap: 8px;
    justify-content: center;
    align-items: center;
  }
  .spin {
    width: 18px;
    height: 18px;
    border: 2px solid var(--line);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation-duration: 2.4s;
    }
  }
</style>
