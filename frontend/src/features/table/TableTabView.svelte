<script lang="ts">
  import { traits } from '../../lib/traits';
  import { tr } from '../../lib/i18n';
  import { quoteIdent } from '../../lib/dialects.svelte';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { loader } from '../../state/loader.svelte';
  import { runner } from '../../state/runner.svelte';
  import { tasks } from '../../state/tasks.svelte';
  import type { TableTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { rpc, FORMATS } from '../../api';
  import { sqlLiteral, type SelectionStats } from '../../lib/format';
  import { CODE_KINDS, qualified } from '../../lib/dialects.svelte';
  import type { Cell } from '../../api/types';
  import StructureView from './StructureView.svelte';
  import type { CellPick } from '../../lib/pick';
  import { foreignKeys, incoming } from './relations';
  import Grid from '../../components/Grid.svelte';
  import type { Sort } from '../../components/grid/cells';
  import Icon from '../../components/Icon.svelte';
  import ContextMenu, { type MenuItem } from '../../components/ContextMenu.svelte';
  import { also, compares, isOneOf, pointsTo, valuesSql } from '../../lib/sql/filters';
  import { RowEditor } from './rowEditor.svelte';
  import TableFilter from './TableFilter.svelte';
  import TableFooter from './TableFooter.svelte';
  import TableHead from './TableHead.svelte';

  let { tab }: { tab: TableTab } = $props();

  const conn = $derived(connections.get(tab.connId));
  const d = $derived(tab.details);
  const isRoutine = $derived(CODE_KINDS.includes(tab.objKind));
  const views = $derived(
    isRoutine
      ? ([['ddl', tr('Definição', 'Definition')]] as const)
      : ([
          ['data', tr('Dados', 'Data')],
          ['structure', tr('Estrutura', 'Structure')],
        ] as const),
  );

  async function more() {
    // New rows sit after the loaded ones; loading more would move them.
    if (tab.loading || tab.edits.added.length) return;
    tab.loading = true;
    try {
      await loader.loadTableData(tab, true);
    } finally {
      tab.loading = false;
    }
  }

  function openInEditor() {
    workspace.newSqlTab(tab.connId, (tab.view !== 'data' && d?.ddl ? d.ddl : loader.tableSql(tab)) + '\n', tab.schema);
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      ui.notify(tr('Copiado', 'Copied'), 'ok');
    } catch {
      ui.notify(tr('Não foi possível copiar', "Couldn't copy"), 'error');
    }
  }

  const keys = $derived(foreignKeys(tab.connId, tab.schema, tab.name, d));

  // ------------------------------------------------------------ editing

  const dialect = $derived(conn?.driver ?? 'postgres');
  const quoted = $derived(qualified(tab.schema, tab.name, dialect));
  const rows = new RowEditor(() => tab);
  const cols = $derived(rows.cols);
  let stats = $state<SelectionStats | null>(null);
  let recordView = $state(false);
  /** What is typed in the filter and not applied yet. */
  let draft = $state({ where: '', order: '' });
  $effect(() => {
    draft = { where: tab.where, order: tab.orderBy };
  });
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);

  let grid: ReturnType<typeof Grid> | undefined = $state();

  function addRow() {
    rows.append(1);
    recordView = false;
    toLastRow();
  }
  function duplicateRows(list: number[]) {
    rows.duplicate(list);
    toLastRow();
  }
  const toLastRow = () => void grid?.reveal(rows.rows.length - 1, rows.firstCol);

  function onSort(sort: Sort[]) {
    if (rows.blocks()) return;
    tab.sort = sort.map((s) => ({ col: cols[s.col].name, dir: s.dir }));
    void loader.reloadTableData(tab);
  }
  const sortState = $derived.by(() => {
    return tab.sort.flatMap((s) => {
      const i = cols.findIndex((c) => c.name === s.col);
      return i >= 0 ? [{ col: i, dir: s.dir }] : [];
    });
  });

  /** Filters by one more condition, on top of what is filtered now. */
  function filterAlso(condition: string) {
    if (rows.blocks()) return;
    tab.where = also(tab.where, condition);
    void loader.reloadTableData(tab);
  }
  /** Asks the database, which knows the rows that aren't loaded; what is filtered now stays filtered. */
  async function onValues(col: number) {
    const [rs] = (await rpc('query', { id: tab.connId, session: `values-${tab.id}`, sql: valuesSql(quoted, cols[col].name, tab.where, dialect), mode: 'exact', limit: 1000 })).results;
    if (rs.error) throw new Error(rs.error.message);
    return rs.rows.map((r) => ({ value: r[0], count: Number(r[1]) }));
  }

  /** The rows of other tables that point to this one. */
  function rowActions(row: number): (MenuItem | '-')[] {
    if (!['table', 'partitioned'].includes(tab.objKind) || !traits(dialect).editsRows || row >= rows.base.length) return [];
    const at = { x: innerWidth / 2 - 130, y: innerHeight / 3 };
    return [{ label: tr('Linhas que usam esta…', 'Rows that use this one…'), icon: 'link', action: () => void showUses(row, at) }];
  }
  async function showUses(row: number, at: { x: number; y: number }) {
    try {
      const links = await incoming(tab.connId, tab.schema, tab.name);
      const items = links.flatMap((l) => {
        const where = pointsTo(l.fromColumns, l.toColumns, cols, rows.base[row], dialect);
        return where ? [{ label: l.from, icon: 'table', hint: l.fromColumns.join(', '), action: () => workspace.openTable(tab.connId, tab.schema, l.from, 'table', where) }] : [];
      });
      if (items.length) menu = { ...at, items };
      else ui.notify(tr(`Nenhuma tabela de ${tab.schema} aponta para ${tab.name}.`, `No table in ${tab.schema} points to ${tab.name}.`), 'info');
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }
  const keyColumns = $derived.by(() => {
    const m: Record<number, string> = {};
    for (const c of keys) {
      if (c.columns.length !== 1) continue;
      const i = cols.findIndex((x) => x.name === c.columns[0]);
      if (i >= 0) m[i] = `${c.refTable}.${c.refColumns[0]}`;
    }
    return m;
  });

  function followKey(col: number, value: Cell) {
    const fk = keys.find((c) => c.columns.length === 1 && c.columns[0] === cols[col].name);
    if (!fk) return;
    const refCol = fk.refColumns[0] ?? cols[col].name;
    workspace.openTable(tab.connId, fk.refSchema ?? tab.schema, fk.refTable, 'table', `${quoteIdent(refCol, dialect)} = ${sqlLiteral(value, cols[col], dialect)}`);
  }

  function exportMenu(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = {
      x: r.left,
      y: r.top - 16 - (FORMATS.length + 1) * 32,
      items: [
        ...FORMATS.map((f) => ({
          label: f.label,
          hint: f.note,
          action: () => tab.data && runner.exportResult(tab.connId, { ...tab.data, statement: loader.tableSql(tab) }, f.id, tab.name, undefined, quoted),
        })),
        '-',
        { label: tr('Salvar como tarefa…', 'Save as task…'), icon: 'event', hint: tr('Para exportar de novo depois', 'To export again later'), action: () => workspace.openTasks(tasks.exportTask(tab.connId, loader.tableSql(tab), null, tab.name)) },
      ],
    };
  }

  const computedKey = $derived(catalog.computedKey(tab));

  /** The selected row, with what this table knows about it. */
  const picked = $derived.by((): CellPick | null => {
    const p = grid?.picked();
    if (!p) return null;
    const at = p.at;
    const key = rows.key.weak ? [] : rows.key.cols.map((n) => p.values[cols.findIndex((c) => c.name === n)]);
    const old = at < rows.base.length;
    return { ...p, name: old && key.length ? `${tab.name} ${key.join(', ')}` : undefined, before: old ? (c) => rows.base[at][c] : undefined, restore: old ? (c) => rows.edit(at, c, rows.base[at][c]) : undefined, sql: rowSql };
  });
  $effect(() => ui.pickFrom(tab.id, () => picked));

  // The SQL that saves the selected row, while it has changes.
  let rowSql = $state<string | null>(null);
  $effect(() => {
    const at = grid?.picked()?.at;
    const list = at === undefined || ui.shownPanel !== 'details' ? [] : rows.changes(at);
    if (!list.length) return void (rowSql = null);
    let live = true;
    const wait = setTimeout(async () => {
      const sql = await rows.sqlOf(list);
      if (live) rowSql = sql;
    }, 150);
    return () => ((live = false), clearTimeout(wait));
  });
</script>

<section class="tt">
  <TableHead {tab} onOpen={openInEditor} />

  <nav class="views">
    {#each views as [v, label] (v)}
      <button class:active={tab.view === v} onclick={() => (tab.view = v)}>{label}</button>
    {/each}
  </nav>

  <div class="content">
    {#if tab.error}
      <div class="err"><Icon name="warn" size={16} />{tab.error}</div>
    {:else if !d && tab.loading}
      <div class="loading"><span class="pulse"></span>{tr('Carregando…', 'Loading…')}</div>
    {:else if tab.view === 'data'}
      <TableFilter {tab} {rows} bind:draft />
      <div class="gridwrap">
        {#if tab.data?.error}
          <div class="err"><Icon name="warn" size={16} />{tab.data.error.message}</div>
        {:else if tab.data}
          <Grid
            bind:this={grid}
            columns={cols}
            rows={rows.rows}
            computed={catalog.computed[computedKey]}
            onComputed={(list) => catalog.setComputed(computedKey, list)}
            truncated={tab.data.truncated}
            loading={tab.loading}
            onLoadMore={more}
            {dialect}
            tableName={quoted}
            {sortState}
            {onSort}
            editable={rows.editable}
            rowMarks={rows.marks.rows}
            editedCells={rows.marks.changed}
            defaults={rows.marks.defaults}
            onEdit={rows.edit}
            onDeleteRows={rows.remove}
            onDuplicateRows={duplicateRows}
            onAddRow={addRow}
            onFilter={(col, op, value) => filterAlso(compares(cols[col], op, value, dialect))}
            {onValues}
            onFilterIn={(col, values) => filterAlso(isOneOf(cols[col], values, dialect))}
            onAppendRows={rows.append}
            {rowActions}
            onInspect={() => ui.showPanel('details')}
            {keyColumns}
            onFollowKey={followKey}
            bind:stats
            bind:recordView
          />
          {#if tab.loading}<div class="busy"></div>{/if}
        {/if}
      </div>
      {#if tab.data && !tab.data.error}<TableFooter {tab} data={tab.data} {rows} {stats} bind:recordView onMore={more} onAdd={addRow} onExport={exportMenu} />{/if}
    {:else if tab.view === 'structure' && d}
      <StructureView {tab} {d} {copy} />
    {:else if tab.view === 'ddl'}
      <div class="ddl">
        <button class="btn sm copybtn" onclick={() => copy(d?.ddl ?? '')}><Icon name="copy" size={13} />{tr('Copiar', 'Copy')}</button>
        <pre class="scroll-thin">{d?.ddl ?? tr('Definição indisponível.', 'Definition unavailable.')}</pre>
      </div>
    {/if}
  </div>
</section>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .tt {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--panel);
  }
  .views {
    display: flex;
    gap: 4px;
    padding: 0 14px;
    border-bottom: 1px solid var(--line);
  }
  .views button {
    all: unset;
    padding: 8px 10px 9px;
    font-size: 13px;
    color: var(--muted);
    cursor: pointer;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
    font-variant-numeric: tabular-nums;
  }
  .views button:hover {
    color: var(--ink);
  }
  .views button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: 4px;
  }
  .views button.active {
    color: var(--ink);
    border-bottom-color: var(--teal);
    font-weight: 600;
  }
  .content {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .gridwrap {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .err {
    margin: 16px;
    padding: 12px 14px;
    display: flex;
    gap: 9px;
    color: var(--red);
    border: 1px solid color-mix(in srgb, var(--red) 35%, transparent);
    border-radius: 8px;
    background: color-mix(in srgb, var(--red) 8%, transparent);
  }
  .loading {
    display: flex;
    gap: 10px;
    align-items: center;
    justify-content: center;
    height: 100%;
    color: var(--muted);
  }
  .pulse {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--teal);
    animation: pulse 1s ease-in-out infinite;
  }
  @keyframes pulse {
  50% {
      opacity: 0.3;
      transform: scale(0.7);
    }
  }
  .busy {
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--teal), transparent) no-repeat;
    background-size: 40% 100%;
    animation: slide 1s linear infinite;
  }
  @keyframes slide {
    from {
      background-position: -40% 0;
    }
    to {
      background-position: 140% 0;
    }
  }
  .ddl {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .ddl pre {
    flex: 1;
    margin: 0;
    padding: 16px 18px;
    overflow: auto;
    font: 12.5px/1.6 var(--mono);
    color: var(--ink-2);
    white-space: pre;
  }
  .copybtn {
    position: absolute;
    right: 16px;
    top: 12px;
  }
</style>
