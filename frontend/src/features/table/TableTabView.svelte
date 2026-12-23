<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { app, editCount, formatBytes, formatCount, noEdits, quoteIdent, type TableTab } from '../../state/app.svelte';
  import { rpc, FORMATS } from '../../api';
  import { sqlLiteral, type SelectionStats } from '../../lib/format';
  import { CODE_KINDS, qualified } from '../../lib/dialects.svelte';
  import type { Cell } from '../../api/types';
  import type { RowChange } from '../../api/generated/RowChange';
  import type { CellValue } from '../../api/generated/CellValue';
  import Relations from './Relations.svelte';
  import { foreignKeys, incoming, type Incoming } from './relations';
  import Grid, { type FilterOp, type Sort } from '../../components/Grid.svelte';
  import Icon from '../../components/Icon.svelte';
  import ContextMenu, { type MenuItem } from '../../components/ContextMenu.svelte';
  import StatsBar from '../../components/StatsBar.svelte';

  let { tab }: { tab: TableTab } = $props();

  const conn = $derived(app.conn(tab.connId));
  const d = $derived(tab.details);
  const isRoutine = $derived(CODE_KINDS.includes(tab.objKind));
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

  const views = $derived(
    isRoutine
      ? ([['ddl', tr('Definição', 'Definition')]] as const)
      : ([
          ['data', tr('Dados', 'Data')],
          ['columns', tr(`Colunas ${d ? d.columns.length : ''}`, `Columns ${d ? d.columns.length : ''}`)],
          ['indexes', tr(`Índices ${d ? d.indexes.length : ''}`, `Indexes ${d ? d.indexes.length : ''}`)],
          ['constraints', tr(`Restrições ${d ? d.constraints.length : ''}`, `Constraints ${d ? d.constraints.length : ''}`)],
          ...(['table', 'partitioned'].includes(tab.objKind) && conn?.driver !== 'clickhouse' ? [['relations', tr('Relações', 'Relations')] as const] : []),
          ['ddl', 'DDL'],
        ] as const),
  );

  let whereDraft = $state('');
  let orderDraft = $state('');
  $effect(() => {
    whereDraft = tab.where;
    orderDraft = tab.orderBy;
  });

  async function applyFilter() {
    if (blockedByEdits()) return;
    tab.sort = [];
    tab.where = whereDraft;
    tab.orderBy = orderDraft;
    tab.loading = true;
    try {
      await app.loadTableData(tab);
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.loading = false;
    }
  }

  async function more() {
    // New rows sit after the loaded ones; loading more would move them.
    if (tab.loading || tab.edits.added.length) return;
    tab.loading = true;
    try {
      await app.loadTableData(tab, true);
    } finally {
      tab.loading = false;
    }
  }

  function openInEditor() {
    app.newSqlTab(tab.connId, (tab.view === 'ddl' && d?.ddl ? d.ddl : app.tableSql(tab)) + '\n', tab.schema);
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      app.notify(tr('Copiado', 'Copied'), 'ok');
    } catch {
      app.notify(tr('Não foi possível copiar', "Couldn't copy"), 'error');
    }
  }

  function key(e: KeyboardEvent) {
    if (e.key === 'Enter') void applyFilter();
  }

  const keys = $derived(foreignKeys(tab.connId, tab.schema, tab.name, d));
  const fkByColumn = $derived.by(() => {
    const m: Record<string, string> = {};
    for (const c of keys) if (c.columns.length === 1) m[c.columns[0]] = `${c.refTable}.${c.refColumns[0]}`;
    return m;
  });

  // ------------------------------------------------------------ editing

  const dialect = $derived(conn?.driver ?? 'postgres');
  const quoted = $derived(qualified(tab.schema, tab.name, dialect));
  const base = $derived(tab.data && !tab.data.error ? tab.data.rows : []);
  const cols = $derived(tab.data?.columns ?? []);
  const pending = $derived(editCount(tab.edits));
  let stats = $state<SelectionStats | null>(null);
  let recordView = $state(false);
  let saving = $state(false);
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);

  /** Why the grid is read-only, or null when it can be edited. */
  const readOnlyReason = $derived.by(() => {
    if (conn?.readOnly) return tr('A conexão é somente leitura.', 'The connection is read-only.');
    if (dialect === 'clickhouse') return tr('O ClickHouse não altera linhas uma a uma; use o editor SQL.', "ClickHouse doesn't change rows one by one; use the SQL editor.");
    if (!['table', 'partitioned', 'foreign'].includes(tab.objKind)) return tr('Views e tabelas do sistema não são editáveis aqui.', "Views and system tables can't be edited here.");
    return null;
  });

  /**
   * Columns that find a row again: the primary key, else a unique index on
   * columns that can't be NULL, else every column that can be compared.
   */
  const keyInfo = $derived.by(() => {
    const names = new Set(cols.map((c) => c.name));
    const pk = d?.columns.filter((c) => c.primaryKey).map((c) => c.name) ?? [];
    if (pk.length && pk.every((n) => names.has(n))) return { cols: pk, weak: false };
    const notNull = new Set(d?.columns.filter((c) => !c.nullable).map((c) => c.name) ?? []);
    const uq = d?.indexes.find((i) => i.unique && i.columns.length && i.columns.every((n) => notNull.has(n) && names.has(n)));
    if (uq) return { cols: uq.columns, weak: false };
    const comparable = cols.filter((c) => c.kind !== 'binary' && !(dialect === 'postgres' && c.typeName.toLowerCase() === 'json') && !/^(float|double|real)/i.test(c.typeName)).map((c) => c.name);
    return { cols: comparable, weak: true };
  });

  const editable = $derived(!readOnlyReason && !!tab.data && !tab.data.error && keyInfo.cols.length > 0);

  const autoColumn = (name: string) => {
    const m = d?.columns.find((c) => c.name === name);
    return !!m && (/identity|auto_increment|generated|autoincrement/i.test(m.extra ?? '') || /nextval\(/i.test(m.default ?? ''));
  };

  const shown = $derived.by(() => {
    const e = tab.edits;
    const rows = base.map((r, i) => (e.changed[i] ? r.map((v, c) => (c in e.changed[i] ? e.changed[i][c] : v)) : r));
    for (const a of e.added) rows.push(a.values);
    return rows;
  });
  const rowMarks = $derived.by(() => {
    const m: Record<number, 'new' | 'del'> = {};
    for (const i of tab.edits.deleted) m[i] = 'del';
    tab.edits.added.forEach((_, j) => (m[base.length + j] = 'new'));
    return m;
  });
  const editedCells = $derived.by(() => {
    const set = new Set<string>();
    for (const [r, cs] of Object.entries(tab.edits.changed)) for (const c of Object.keys(cs)) set.add(`${r}:${c}`);
    tab.edits.added.forEach((a, j) => a.set.forEach((c) => set.add(`${base.length + j}:${c}`)));
    return set;
  });
  const defaults = $derived.by(() => {
    const set = new Set<string>();
    tab.edits.added.forEach((a, j) => cols.forEach((_, c) => !a.set.includes(c) && set.add(`${base.length + j}:${c}`)));
    return set;
  });

  function same(a: Cell, b: Cell) {
    return a === b || (a !== null && b !== null && String(a) === String(b));
  }

  function onEdit(row: number, col: number, value: Cell) {
    const e = tab.edits;
    if (row >= base.length) {
      const a = e.added[row - base.length];
      if (!a) return;
      a.values[col] = value;
      if (!a.set.includes(col)) a.set.push(col);
      return;
    }
    const orig = base[row][col];
    const cur = { ...(e.changed[row] ?? {}) };
    if (same(orig, value)) delete cur[col];
    else cur[col] = value;
    if (Object.keys(cur).length) e.changed[row] = cur;
    else delete e.changed[row];
  }

  let grid: ReturnType<typeof Grid> | undefined = $state();

  function addRow() {
    tab.edits.added.push({ values: cols.map(() => null), set: [] });
    recordView = false;
    void grid?.reveal(shown.length - 1, Math.max(0, cols.findIndex((c) => !autoColumn(c.name))));
  }

  function duplicateRows(rows: number[]) {
    for (const r of rows) {
      const src = shown[r];
      if (!src) continue;
      const set = cols.map((_, i) => i).filter((i) => !autoColumn(cols[i].name));
      tab.edits.added.push({ values: src.map((v, i) => (set.includes(i) ? v : null)), set });
    }
    void grid?.reveal(shown.length - 1, Math.max(0, cols.findIndex((c) => !autoColumn(c.name))));
  }

  function deleteRows(rows: number[]) {
    const e = tab.edits;
    const existing = rows.filter((r) => r < base.length);
    const fresh = rows.filter((r) => r >= base.length).map((r) => r - base.length);
    if (existing.length && existing.every((r) => e.deleted.includes(r))) {
      e.deleted = e.deleted.filter((r) => !existing.includes(r));
    } else {
      for (const r of existing) if (!e.deleted.includes(r)) e.deleted.push(r);
    }
    for (const j of fresh.sort((a, b) => b - a)) e.added.splice(j, 1);
  }

  function discard() {
    tab.edits = noEdits();
  }

  function changes(): RowChange[] {
    const e = tab.edits;
    const idx = (n: string) => cols.findIndex((c) => c.name === n);
    const key = (r: number): CellValue[] => keyInfo.cols.map((n) => ({ column: n, value: base[r][idx(n)] }));
    const out: RowChange[] = [];
    for (const [r, cs] of Object.entries(e.changed)) {
      const row = Number(r);
      if (e.deleted.includes(row)) continue;
      out.push({ kind: 'update', key: key(row), values: Object.entries(cs).map(([c, v]) => ({ column: cols[Number(c)].name, value: v })) });
    }
    for (const r of [...e.deleted].sort((a, b) => a - b)) out.push({ kind: 'delete', key: key(r) });
    for (const a of e.added) out.push({ kind: 'insert', values: [...a.set].sort((x, y) => x - y).map((c) => ({ column: cols[c].name, value: a.values[c] })) });
    return out;
  }

  async function save(dryRun = false, sure = dryRun) {
    if (!pending || saving) return;
    // In production the SQL is always shown first.
    if (!sure && app.isProduction(tab.connId)) return save(true);
    saving = true;
    try {
      const r = await rpc('saveChanges', { id: tab.connId, schema: tab.schema, table: tab.name, columns: cols, changes: changes(), dryRun });
      if (dryRun) {
        app.confirm({
          title: tr(`SQL de ${pending} ${pending === 1 ? 'alteração' : 'alterações'}`, `SQL for ${pending} ${pending === 1 ? 'change' : 'changes'}`),
          body: keyInfo.weak
            ? tr(`${tab.name} não tem chave primária, então cada linha é achada por todas as colunas. Se houver linhas iguais, o salvamento para sem mudar nada.`, `${tab.name} has no primary key, so each row is matched by all its columns. If there are identical rows, saving stops without changing anything.`)
            : tr('Tudo roda numa transação: se um comando falhar ou mudar mais de uma linha, nada é salvo.', 'Everything runs in one transaction: if a command fails or changes more than one row, nothing is saved.'),
          sql: r.statements.join(';\n') + ';',
          buttons: [{ label: tr('Salvar', 'Save'), tone: 'primary', action: () => save(false, true) }],
        });
        return;
      }
      if (r.saved) {
        app.notify(`${pending} ${pending === 1 ? tr('alteração salva', 'change saved') : tr('alterações salvas', 'changes saved')} ${tr('em', 'in')} ${tab.name}`, 'ok');
        await app.reloadTableData(tab);
      } else if (r.error) {
        app.notify(r.error.message, 'error');
      }
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    } finally {
      saving = false;
    }
  }

  function blockedByEdits() {
    if (!pending) return false;
    app.notify(tr('Salve ou descarte as alterações antes de filtrar ou ordenar.', 'Save or discard the changes before filtering or sorting.'), 'error');
    return true;
  }

  function onSort(sort: Sort[]) {
    if (blockedByEdits()) return;
    tab.sort = sort.map((s) => ({ col: cols[s.col].name, dir: s.dir }));
    void app.reloadTableData(tab);
  }
  const sortState = $derived.by(() => {
    return tab.sort.flatMap((s) => {
      const i = cols.findIndex((c) => c.name === s.col);
      return i >= 0 ? [{ col: i, dir: s.dir }] : [];
    });
  });

  function onFilter(col: number, op: FilterOp, value: Cell) {
    if (blockedByEdits()) return;
    const c = cols[col];
    const name = quoteIdent(c.name, dialect);
    const cond = op === 'null' ? `${name} IS NULL` : op === 'notnull' ? `${name} IS NOT NULL` : `${name} ${op} ${sqlLiteral(value, c, dialect)}`;
    tab.where = tab.where.trim() ? `(${tab.where.trim()}) AND ${cond}` : cond;
    whereDraft = tab.where;
    void app.reloadTableData(tab);
  }

  /** Asks the database, which knows the rows that aren't loaded; what is filtered now stays filtered. */
  async function onValues(col: number) {
    const name = quoteIdent(cols[col].name, dialect);
    const where = tab.where.trim() ? `\nWHERE ${tab.where.trim()}` : '';
    const sql = `SELECT ${name}, COUNT(*) AS n\nFROM ${quoted}${where}\nGROUP BY ${name}\nORDER BY 2 DESC`;
    const [rs] = (await rpc('query', { id: tab.connId, session: `values-${tab.id}`, sql, mode: 'exact', limit: 1000 })).results;
    if (rs.error) throw new Error(rs.error.message);
    return rs.rows.map((r) => ({ value: r[0], count: Number(r[1]) }));
  }
  function onFilterIn(col: number, values: Cell[]) {
    if (blockedByEdits()) return;
    const name = quoteIdent(cols[col].name, dialect);
    const real = values.filter((v) => v !== null).map((v) => sqlLiteral(v, cols[col], dialect));
    // Oracle takes at most 1000 values in one list.
    const lists = Array.from({ length: Math.ceil(real.length / 1000) }, (_, i) => real.slice(i * 1000, i * 1000 + 1000));
    const parts = [...lists.map((l) => (l.length === 1 ? `${name} = ${l[0]}` : `${name} IN (${l.join(', ')})`)), ...(values.includes(null) ? [`${name} IS NULL`] : [])];
    const cond = parts.length > 1 ? `(${parts.join(' OR ')})` : parts[0];
    tab.where = whereDraft = tab.where.trim() ? `(${tab.where.trim()}) AND ${cond}` : cond;
    void app.reloadTableData(tab);
  }
  function appendRows(n: number) {
    const first = shown.length;
    for (let i = 0; i < n; i++) tab.edits.added.push({ values: cols.map(() => null), set: [] });
    return first;
  }

  /** The rows of other tables that point to this one. */
  function rowActions(row: number): (MenuItem | '-')[] {
    if (!['table', 'partitioned'].includes(tab.objKind) || dialect === 'clickhouse' || row >= base.length) return [];
    const at = { x: innerWidth / 2 - 130, y: innerHeight / 3 };
    return [{ label: tr('Linhas que usam esta…', 'Rows that use this one…'), icon: 'link', action: () => void showUses(row, at) }];
  }
  async function showUses(row: number, at: { x: number; y: number }) {
    try {
      const links = await incoming(tab.connId, tab.schema, tab.name);
      const items = links.flatMap((l) => {
        const where = whereOf(l, row);
        return where ? [{ label: l.from, icon: 'table', hint: l.fromColumns.join(', '), action: () => app.openTable(tab.connId, tab.schema, l.from, 'table', where) }] : [];
      });
      if (items.length) menu = { ...at, items };
      else app.notify(tr(`Nenhuma tabela de ${tab.schema} aponta para ${tab.name}.`, `No table in ${tab.schema} points to ${tab.name}.`), 'info');
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    }
  }
  function whereOf(l: Incoming, row: number): string | null {
    const out = l.toColumns.map((c, k) => {
      const i = cols.findIndex((x) => x.name === c);
      const v = i < 0 ? null : base[row][i];
      return v === null ? null : `${quoteIdent(l.fromColumns[k], dialect)} = ${sqlLiteral(v, cols[i], dialect)}`;
    });
    return out.length && out.every(Boolean) ? out.join(' AND ') : null;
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
    app.openTable(tab.connId, fk.refSchema ?? tab.schema, fk.refTable, 'table', `${quoteIdent(refCol, dialect)} = ${sqlLiteral(value, cols[col], dialect)}`);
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
          action: () => tab.data && app.exportResult(tab.connId, { ...tab.data, statement: app.tableSql(tab) }, f.id, tab.name, undefined, quoted),
        })),
        '-',
        { label: tr('Salvar como tarefa…', 'Save as task…'), icon: 'event', hint: tr('Para exportar de novo depois', 'To export again later'), action: () => app.openTasks(app.exportTask(tab.connId, app.tableSql(tab), null, tab.name)) },
      ],
    };
  }

  function clearFilter() {
    if (blockedByEdits()) return;
    tab.where = whereDraft = '';
    tab.sort = [];
    tab.orderBy = orderDraft = '';
    void app.reloadTableData(tab);
  }

  const CONSTRAINT: Record<string, string> = { primary: tr('Chave primária', 'Primary key'), foreign: tr('Chave estrangeira', 'Foreign key'), unique: tr('Única', 'Unique'), check: tr('Verificação', 'Check'), exclusion: tr('Exclusão', 'Exclusion') };
  const computedKey = $derived(app.computedKey(tab));
</script>

<section class="tt">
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
      {#if ['table', 'partitioned'].includes(tab.objKind)}
        <button class="btn sm" onclick={() => app.openDesign(tab.connId, tab.schema, tab.name)}><Icon name="edit" size={14} />{app.conn(tab.connId)?.readOnly ? tr('Ver estrutura', 'View structure') : tr('Editar estrutura', 'Edit structure')}</button>
      {/if}
      <button class="btn sm" onclick={openInEditor}><Icon name="sql" size={14} />{tr('Abrir no editor', 'Open in editor')}</button>
      <button class="btn sm icon ghost" title={tr('Atualizar', 'Refresh')} aria-label={tr('Atualizar', 'Refresh')} onclick={() => app.refreshTable(tab, tab.view === 'data')}><Icon name="refresh" size={15} /></button>
    </div>
  </header>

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
      <div class="filter">
        <label class="f where">
          <span>WHERE</span>
          <input class="mono" placeholder={d?.columns[0] ? `${d.columns[0].name} > 100` : ''} bind:value={whereDraft} onkeydown={key} spellcheck="false" />
        </label>
        <label class="f order">
          <span>ORDER BY</span>
          <input class="mono" placeholder={d?.columns.find((c) => c.primaryKey)?.name ?? d?.columns[0]?.name ?? ''} bind:value={orderDraft} onkeydown={key} spellcheck="false" />
        </label>
        <button class="btn sm primary" onclick={applyFilter} disabled={tab.loading}><Icon name="filter" size={13} />{tr('Aplicar', 'Apply')}</button>
      </div>
      <div class="gridwrap">
        {#if tab.data?.error}
          <div class="err"><Icon name="warn" size={16} />{tab.data.error.message}</div>
        {:else if tab.data}
          <Grid
            bind:this={grid}
            columns={cols}
            rows={shown}
            computed={app.computed[computedKey]}
            onComputed={(list) => app.setComputed(computedKey, list)}
            truncated={tab.data.truncated}
            loading={tab.loading}
            onLoadMore={more}
            {dialect}
            tableName={quoted}
            {sortState}
            {onSort}
            {editable}
            {rowMarks}
            {editedCells}
            {defaults}
            {onEdit}
            onDeleteRows={deleteRows}
            onDuplicateRows={duplicateRows}
            onAddRow={addRow}
            {onFilter}
            {onValues}
            {onFilterIn}
            onAppendRows={appendRows}
            {rowActions}
            {keyColumns}
            onFollowKey={followKey}
            bind:stats
            bind:recordView
          />
          {#if tab.loading}<div class="busy"></div>{/if}
        {/if}
      </div>
      {#if tab.data && !tab.data.error}
        <footer class="foot">
          {#if pending}
            <span class="pending"><b>{pending}</b> {pending === 1 ? tr('alteração pendente', 'pending change') : tr('alterações pendentes', 'pending changes')}</span>
            <button class="btn sm primary" onclick={() => save()} disabled={saving}><Icon name="save" size={13} />{tr('Salvar', 'Save')}</button>
            <button class="btn sm" onclick={() => save(true)} disabled={saving}><Icon name="sql" size={13} />{tr('Ver SQL', 'View SQL')}</button>
            <button class="btn sm ghost" onclick={discard} disabled={saving}><Icon name="undo" size={13} />{tr('Descartar', 'Discard')}</button>
          {:else}
            <span><b>{tab.data.rows.length.toLocaleString(locale)}</b> {tab.data.rows.length === 1 ? tr('carregada', 'loaded') : tr('carregadas', 'loaded')}{d?.rowEstimate != null ? ` ${tr('de', 'of')} ~${formatCount(d.rowEstimate)}` : ''}</span>
            <span class="muted">{tab.data.durationMs < 1 ? '<1 ms' : `${Math.round(tab.data.durationMs)} ms`}</span>
            {#if tab.data.truncated}<button class="btn sm ghost" onclick={more} disabled={tab.loading}>{tr('Carregar mais', 'Load more')}</button>{/if}
            {#if tab.where || tab.sort.length}<button class="btn sm ghost" onclick={clearFilter}><Icon name="close" size={12} />{tab.where ? (tab.sort.length ? tr('Limpar filtro e ordem', 'Clear filter and order') : tr('Limpar filtro', 'Clear filter')) : tr('Limpar ordem', 'Clear order')}</button>{/if}
          {/if}
          <span class="grow"></span>
          <StatsBar {stats} />
          {#if editable}
            <button class="btn sm ghost" onclick={addRow} title={tr('Nova linha', 'New row')}><Icon name="plus" size={13} />{tr('Linha', 'Row')}</button>
          {:else if readOnlyReason}
            <span class="muted ro" title={readOnlyReason}><Icon name="lock" size={12} />{tr('somente leitura', 'read-only')}</span>
          {/if}
          {#if editable && keyInfo.weak && pending}
            <span class="weak" title={tr('Sem chave primária, cada linha é achada por todas as colunas.', 'Without a primary key, each row is matched by all its columns.')}><Icon name="warn" size={12} />{tr('sem chave', 'no key')}</span>
          {/if}
          <button class="btn sm ghost" class:on={recordView} onclick={() => (recordView = !recordView)} title={tr('Ver uma linha por vez', 'View one row at a time')}><Icon name="record" size={13} />{tr('Registro', 'Record')}</button>
          <button class="btn sm" onclick={exportMenu}><Icon name="download" size={14} />{tr('Exportar', 'Export')}</button>
        </footer>
      {/if}
    {:else if tab.view === 'columns' && d}
      <div class="tablewrap scroll-thin">
        <table>
          <thead><tr><th class="n">#</th><th>{tr('Coluna', 'Column')}</th><th>{tr('Tipo', 'Type')}</th><th>{tr('Nulo', 'Null')}</th><th>{tr('Padrão', 'Default')}</th><th>{tr('Comentário', 'Comment')}</th></tr></thead>
          <tbody>
            {#each d.columns as c (c.name)}
              <tr>
                <td class="n">{c.position}</td>
                <td class="name">
                  {#if c.primaryKey}<span class="pk" title={tr('Chave primária', 'Primary key')}><Icon name="key" size={13} /></span>{:else if fkByColumn[c.name]}<span class="fk" title={tr(`Referencia ${fkByColumn[c.name]}`, `References ${fkByColumn[c.name]}`)}><Icon name="link" size={13} /></span>{/if}
                  <button class="copyable" title={tr('Copiar nome', 'Copy name')} onclick={() => copy(quoteIdent(c.name, conn?.driver))}>{c.name}</button>
                  {#if fkByColumn[c.name]}<span class="ref">→ {fkByColumn[c.name]}</span>{/if}
                </td>
                <td class="mono type">{c.dataType}{#if c.extra}<span class="extra">{c.extra}</span>{/if}</td>
                <td>{#if c.nullable}<span class="muted">{tr('sim', 'yes')}</span>{:else}<b class="nn">{tr('não', 'no')}</b>{/if}</td>
                <td class="mono dim">{c.default ?? ''}</td>
                <td class="dim">{c.comment ?? ''}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else if tab.view === 'indexes' && d}
      <div class="tablewrap scroll-thin">
        {#if d.indexes.length === 0}<p class="none">{tr('Esta tabela não tem índices.', 'This table has no indexes.')}</p>{:else}
          <table>
            <thead><tr><th>{tr('Índice', 'Index')}</th><th>{tr('Colunas', 'Columns')}</th><th>{tr('Tipo', 'Type')}</th><th>{tr('Definição', 'Definition')}</th></tr></thead>
            <tbody>
              {#each d.indexes as ix (ix.name)}
                <tr>
                  <td class="name">{ix.name}</td>
                  <td class="mono">{ix.columns.join(', ')}</td>
                  <td>
                    {#if ix.primary}<span class="tag pk">{tr('primária', 'primary')}</span>{:else if ix.unique}<span class="tag">{tr('única', 'unique')}</span>{/if}
                    {#if ix.method}<span class="muted">{ix.method}</span>{/if}
                  </td>
                  <td class="mono dim def">{ix.definition ?? ''}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {:else if tab.view === 'constraints' && d}
      <div class="tablewrap scroll-thin">
        {#if d.constraints.length === 0}<p class="none">{tr('Esta tabela não tem restrições.', 'This table has no constraints.')}</p>{:else}
          <table>
            <thead><tr><th>{tr('Restrição', 'Constraint')}</th><th>{tr('Tipo', 'Type')}</th><th>{tr('Colunas', 'Columns')}</th><th>{tr('Referência', 'Reference')}</th><th>{tr('Definição', 'Definition')}</th></tr></thead>
            <tbody>
              {#each d.constraints as c (c.name)}
                <tr>
                  <td class="name">{c.name}</td>
                  <td><span class="tag {c.kind}">{CONSTRAINT[c.kind] ?? c.kind}</span></td>
                  <td class="mono">{c.columns.join(', ')}</td>
                  <td class="mono">
                    {#if c.refTable}{c.refSchema ? c.refSchema + '.' : ''}{c.refTable}({c.refColumns.join(', ')})
                      {#if c.onDelete && c.onDelete !== 'NO ACTION'}<span class="muted"> {tr('· ao excluir', '· on delete')} {c.onDelete.toLowerCase()}</span>{/if}
                    {/if}
                  </td>
                  <td class="mono dim def">{c.definition ?? ''}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        {/if}
      </div>
    {:else if tab.view === 'relations' && d}
      <Relations {tab} details={d} />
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
  .pending {
    color: var(--yellow);
  }
  .pending b {
    color: var(--ink);
  }
  .ro,
  .weak {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
  }
  .weak {
    color: var(--yellow);
  }
  .btn.on {
    color: var(--accent);
    border-color: var(--accent);
  }
  .tt {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--panel);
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
  .filter {
    display: flex;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    background: var(--panel-2);
  }
  .f {
    display: flex;
    align-items: center;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--panel);
    min-width: 0;
  }
  .f:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
  .where {
    flex: 3;
  }
  .order {
    flex: 1.3;
  }
  .f span {
    padding: 0 8px 0 10px;
    font: 600 10.5px var(--mono);
    letter-spacing: 0.04em;
    color: var(--teal);
    white-space: nowrap;
  }
  .f input {
    flex: 1;
    min-width: 0;
    border: none;
    outline: none;
    background: transparent;
    height: 28px;
    color: var(--ink);
    font-size: 12.5px;
  }
  .mono {
    font-family: var(--mono);
  }
  .gridwrap {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 36px;
    padding: 0 10px;
    border-top: 1px solid var(--line);
    font-size: 12.5px;
    background: var(--panel-2);
  }
  .grow {
    flex: 1;
  }
  .muted {
    color: var(--muted);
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
  .tablewrap {
    overflow: auto;
    flex: 1;
  }
  table {
    border-collapse: collapse;
    width: 100%;
    font-size: 13px;
  }
  th {
    position: sticky;
    top: 0;
    background: var(--panel-2);
    text-align: left;
    font-weight: 600;
    font-size: 11.5px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
    white-space: nowrap;
  }
  td {
    padding: 7px 12px;
    border-bottom: 1px solid var(--line-soft);
    vertical-align: top;
  }
  tr:hover td {
    background: var(--row-hover);
  }
  .n {
    width: 32px;
    color: var(--faint);
    text-align: right;
    font-variant-numeric: tabular-nums;
  }
  .name {
    white-space: nowrap;
    font-weight: 500;
  }
  .copyable {
    all: unset;
    cursor: pointer;
  }
  .copyable:hover {
    text-decoration: underline dotted;
  }
  .pk {
    color: var(--yellow);
    margin-right: 5px;
    vertical-align: -1px;
  }
  .fk {
    color: var(--teal);
    margin-right: 5px;
    vertical-align: -1px;
  }
  .ref {
    margin-left: 6px;
    font-size: 11.5px;
    color: var(--faint);
    font-weight: 400;
  }
  .type {
    color: var(--accent);
    white-space: nowrap;
  }
  .extra {
    margin-left: 8px;
    font-size: 11px;
    color: var(--teal);
  }
  .nn {
    font-weight: 600;
  }
  .dim {
    color: var(--muted);
  }
  .def {
    font-size: 12px;
    word-break: break-word;
  }
  .tag {
    display: inline-block;
    padding: 1px 7px;
    border-radius: 99px;
    font-size: 11.5px;
    background: var(--panel-3);
    color: var(--ink-2);
    margin-right: 6px;
    white-space: nowrap;
  }
  .tag.pk,
  .tag.primary {
    background: color-mix(in srgb, var(--yellow) 18%, transparent);
    color: var(--yellow);
  }
  .tag.foreign {
    background: color-mix(in srgb, var(--teal) 16%, transparent);
    color: var(--teal);
  }
  .tag.check {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .none {
    padding: 18px;
    color: var(--muted);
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
