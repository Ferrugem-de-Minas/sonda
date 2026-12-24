<script lang="ts">
  import { locale, tr } from '../lib/i18n';
  import { tick } from 'svelte';
  import type { Cell, ColumnInfo } from '../api/types';
  import { prefs } from '../state/prefs.svelte';
  import { ui } from '../state/ui.svelte';
  import { formatRows, parseTyped, type CopyFormat, type SelectionStats } from '../lib/format';
  import Icon from './Icon.svelte';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';
  import type { CellPick } from '../lib/pick';
  import ValuesFilter from './ValuesFilter.svelte';
  import { withComputed, type ComputedColumn } from '../lib/formula';
  import FormulaDialog from './FormulaDialog.svelte';
  import { countValues, display, selectionStats, showCell, showType, viewOf, type Sort, type ValueCount } from './grid/cells';
  import type { FilterOp } from '../lib/sql/filters';
  import ColumnsPanel from './grid/ColumnsPanel.svelte';
  import GroupsPanel from './grid/GroupsPanel.svelte';
  import RecordView from './grid/RecordView.svelte';
  import type { GridProps } from './grid/props';
  import { copyText, pasted } from './grid/blocks';
  import { cellMenu, editMenu, headMenu } from './grid/menus';
  import { GridView } from './grid/view.svelte';


  let {
    columns: given,
    rows: brought,
    computed = [],
    onComputed,
    truncated = false,
    loading = false,
    onLoadMore,
    emptyText = tr('Nenhuma linha', 'No rows'),
    dialect = 'postgres',
    tableName,
    sortState = [],
    onSort,
    editable = false,
    rowMarks = {},
    editedCells,
    defaults,
    onEdit,
    onDeleteRows,
    onDuplicateRows,
    onAddRow,
    onFilter,
    onValues,
    onFilterIn,
    onAppendRows,
    rowActions,
    keyColumns = {},
    onFollowKey,
    onInspect,
    stats = $bindable(null),
    recordView = $bindable(false),
  }: GridProps = $props();

  // From here on, `columns` and `rows` include the calculated ones, which are the last.
  const all = $derived(withComputed(given, brought, computed));
  const columns = $derived(all.columns);
  const rows = $derived(all.rows);
  /** The formula window: the position in `computed`, or its length for a new one. */
  let formulaAt = $state<number | null>(null);
  function saveComputed(c: ComputedColumn | null) {
    const at = formulaAt!;
    formulaAt = null;
    onComputed?.(c ? [...computed.slice(0, at), c, ...computed.slice(at + 1)] : computed.filter((_, i) => i !== at));
  }

  const ROW_H = $derived(prefs.rowH);
  const HEAD_H = 34;
  const OVERSCAN = 8;

  let scroller: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let viewH = $state(400);
  let valuesOf = $state<{ ci: number; x: number; y: number } | null>(null);
  let anchor = $state<{ r: number; c: number } | null>(null);
  let focus = $state<{ r: number; c: number } | null>(null);
  let copied = $state<string | null>(null);
  let editing = $state<{ r: number; c: number; text: string } | null>(null);
  let editor: HTMLTextAreaElement | undefined = $state();
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);
  let colsOpen = $state(false);

  const view = new GridView(
    () => ({ columns, rows, given, computed: JSON.stringify(computed), marks: rowMarks, sortState, onSort, font: prefs.settings.gridFont }),
    (what) => {
      anchor = focus = null;
      if (what === 'data' || what === 'computed') editing = null;
      if (scroller && (what === 'data' || what === 'rows')) scroller.scrollTop = 0;
    },
  );
  const vis = $derived(view.vis);
  const order = $derived(view.order);
  /** The shown columns, in display order. */
  const shownCols = $derived(vis.flatMap((i) => columns[i] ?? []));
  const ncols = $derived(vis.length);

  const total = $derived(order.length);
  const start = $derived(Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN));
  const end = $derived(Math.min(total, Math.ceil((scrollTop + viewH) / ROW_H) + OVERSCAN));
  const numW = $derived(Math.max(46, String(total).length * 8 + 22));
  const fullW = $derived(numW + vis.reduce((a, i) => a + (view.widths[i] ?? 0), 0));
  const templ = $derived(`${numW}px ${vis.map((i) => (view.widths[i] ?? 80) + 'px').join(' ')}`);
  /** Left edge of each display column, for the pinned ones. */
  const lefts = $derived.by(() => {
    const out: number[] = [];
    let x = numW;
    for (const i of vis) {
      out.push(x);
      x += view.widths[i] ?? 0;
    }
    return out;
  });

  function onScroll() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    if (truncated && !loading && onLoadMore && scroller.scrollTop + scroller.clientHeight > scroller.scrollHeight - ROW_H * 12) onLoadMore();
  }

  function pickValues(ci: number, values: Cell[] | null) {
    valuesOf = null;
    if (onFilterIn && ci < given.length) {
      if (values) onFilterIn(ci, values);
      return;
    }
    view.keep(ci, values);
  }

  // Pasting a block from a spreadsheet or from the grid itself.
  function onPaste(e: ClipboardEvent) {
    if (editing || !editable) return;
    // With no cell chosen, as in an empty table, the block becomes new rows.
    const g = range ?? (onAppendRows && ncols ? { r1: total, r2: total, c1: 0, c2: 0 } : null);
    if (!g) return;
    const text = e.clipboardData?.getData('text/plain');
    if (!text) return;
    e.preventDefault();
    const { values, width, refused } = pasted(text, g, shownCols, (c) => columns[vis[c]].kind !== 'binary' && vis[c] < given.length);
    const extra = g.r1 + values.length - total;
    const at = Array.from({ length: Math.min(values.length, total - g.r1) }, (_, i) => order[g.r1 + i]);
    if (extra > 0 && onAppendRows) {
      const first = onAppendRows(extra);
      for (let i = 0; i < extra; i++) at.push(first + i);
    }
    let left = (values.length - at.length) * width;
    at.forEach((row, r) => {
      if (rowMarks[row] === 'del') return;
      left += refused[r];
      values[r].forEach((v, c) => v !== undefined && onEdit?.(row, vis[g.c1 + c], v));
    });
    if (left) ui.notify(tr(`${left} valores não couberam na grade.`, `${left} values didn't fit in the grid.`), 'info');
    focus = { r: g.r1 + at.length - 1, c: g.c1 + width - 1 };
    anchor = { r: g.r1, c: g.c1 };
  }

  // Selection
  const range = $derived.by(() => {
    if (!anchor || !focus) return null;
    return { r1: Math.min(anchor.r, focus.r), r2: Math.max(anchor.r, focus.r), c1: Math.min(anchor.c, focus.c), c2: Math.max(anchor.c, focus.c) };
  });
  function inRange(r: number, c: number) {
    const g = range;
    return !!g && r >= g.r1 && r <= g.r2 && c >= g.c1 && c <= g.c2;
  }
  function clickCell(e: MouseEvent, r: number, c: number) {
    if (e.button === 2 && inRange(r, c)) return;
    if (editing && (editing.r !== r || editing.c !== c)) commitEdit();
    if (e.shiftKey && anchor) focus = { r, c };
    else anchor = focus = { r, c };
    scroller?.focus({ preventScroll: true });
  }
  function clickRow(e: MouseEvent, r: number) {
    if (e.shiftKey && anchor) focus = { r, c: ncols - 1 };
    else {
      anchor = { r, c: 0 };
      focus = { r, c: ncols - 1 };
    }
    scroller?.focus({ preventScroll: true });
  }
  function clickHeader(ci: number) {
    const c = vis.indexOf(ci);
    if (c < 0 || !total) return;
    anchor = { r: 0, c };
    focus = { r: total - 1, c };
  }

  /** Data indexes of the selected rows. */
  function selectedRows(): number[] {
    const g = range;
    if (!g) return [];
    const out: number[] = [];
    for (let r = g.r1; r <= g.r2; r++) out.push(order[r]);
    return out;
  }

  function flash(text: string) {
    copied = text;
    setTimeout(() => (copied = null), 1300);
  }

  async function writeClipboard(text: string, label = tr('Copiado', 'Copied')) {
    try {
      await navigator.clipboard.writeText(text);
      flash(label);
    } catch {
      flash(tr('A área de transferência está bloqueada', 'The clipboard is blocked'));
    }
  }

  async function copy() {
    const g = range;
    if (!g) return;
    await writeClipboard(copyText(g, shownCols, (r, c) => rows[order[r]][vis[c]]));
  }

  const FORMAT_LABEL: Record<CopyFormat, string> = { tsv: 'TSV', csv: 'CSV', json: 'JSON', sql: 'SQL INSERT', markdown: 'Markdown' };

  /** Copies the selected rows and columns (the whole row when one cell is selected) in a format. */
  async function copyAs(format: CopyFormat) {
    const g = range;
    if (!g) return;
    const single = g.c1 === g.c2 && g.r1 === g.r2;
    const c1 = single ? 0 : g.c1;
    const c2 = single ? ncols - 1 : g.c2;
    const pick = vis.slice(c1, c2 + 1);
    const cols = pick.map((i) => columns[i]);
    const data: Cell[][] = [];
    for (let r = g.r1; r <= g.r2; r++) data.push(pick.map((i) => rows[order[r]][i]));
    await writeClipboard(formatRows(format, cols, data, dialect, tableName), tr(`Copiado como ${FORMAT_LABEL[format]}`, `Copied as ${FORMAT_LABEL[format]}`));
  }

  function ensureVisible(r: number) {
    if (!scroller) return;
    const top = r * ROW_H;
    const bottom = top + ROW_H + HEAD_H;
    if (top < scroller.scrollTop) scroller.scrollTop = top;
    else if (bottom > scroller.scrollTop + scroller.clientHeight) scroller.scrollTop = bottom - scroller.clientHeight;
  }

  /** Selects a row (by its index in rows) and scrolls to it, e.g. a row just added. */
  export async function reveal(row: number, col = 0) {
    await tick();
    const pos = order.indexOf(row);
    if (pos < 0) return;
    const c = Math.max(0, vis.indexOf(col));
    anchor = focus = { r: pos, c };
    ensureVisible(pos);
    scroller?.focus({ preventScroll: true });
  }

  // ------------------------------------------------------------ editing

  /** Data column `ci` of display row `r`. */
  function canEditData(r: number, ci: number) {
    return editable && !!onEdit && ci < given.length && columns[ci]?.kind !== 'binary' && rowMarks[order[r]] !== 'del';
  }
  /** Display column `c` of display row `r`. */
  function canEdit(r: number, c: number) {
    return canEditData(r, vis[c]);
  }

  async function startEdit(r: number, c: number, initial?: string) {
    if (!canEdit(r, c)) return;
    const v = rows[order[r]][vis[c]];
    editing = { r, c, text: initial ?? (v === null ? '' : String(v)) };
    await tick();
    editor?.focus();
    if (initial === undefined) editor?.select();
    else editor?.setSelectionRange(editor.value.length, editor.value.length);
  }

  function commitEdit() {
    const e = editing;
    if (!e) return;
    editing = null;
    const row = order[e.r];
    const ci = vis[e.c];
    const old = rows[row]?.[ci];
    if (old === undefined) return;
    if (old === null && e.text === '') return;
    if (old !== null && String(old) === e.text) return;
    onEdit?.(row, ci, parseTyped(e.text, columns[ci]));
  }

  function cancelEdit() {
    editing = null;
    scroller?.focus({ preventScroll: true });
  }

  function editorKey(e: KeyboardEvent) {
    e.stopPropagation();
    if (e.key === 'Escape') {
      e.preventDefault();
      cancelEdit();
    } else if (e.key === 'Enter' && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      const r = editing?.r ?? 0;
      commitEdit();
      if (focus && r < total - 1) {
        anchor = focus = { r: r + 1, c: focus.c };
        ensureVisible(r + 1);
      }
      scroller?.focus({ preventScroll: true });
    } else if (e.key === 'Tab') {
      e.preventDefault();
      const cur = editing;
      commitEdit();
      if (cur) {
        const c = Math.min(ncols - 1, Math.max(0, cur.c + (e.shiftKey ? -1 : 1)));
        anchor = focus = { r: cur.r, c };
        void startEdit(cur.r, c);
      }
    }
  }

  const editLeft = $derived(editing ? (lefts[editing.c] ?? numW) : 0);

  function setNull() {
    const g = range;
    if (!g || !editable) return;
    for (let r = g.r1; r <= g.r2; r++) for (let c = g.c1; c <= g.c2; c++) if (canEdit(r, c) && rows[order[r]][vis[c]] !== null) onEdit?.(order[r], vis[c], null);
  }

  function onKey(e: KeyboardEvent) {
    if (editing) return;
    const mod = e.metaKey || e.ctrlKey;
    if (mod && e.key.toLowerCase() === 'c') {
      e.preventDefault();
      void copy();
      return;
    }
    if (mod && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      anchor = { r: 0, c: 0 };
      focus = { r: total - 1, c: ncols - 1 };
      return;
    }
    if (e.key === 'Enter' && focus) {
      e.preventDefault();
      if (editable && !e.shiftKey) void startEdit(focus.r, focus.c);
      else onInspect();
      return;
    }
    if (e.key === 'F2' && focus) {
      e.preventDefault();
      void startEdit(focus.r, focus.c);
      return;
    }
    if (e.key === 'Delete' && editable && onDeleteRows && range) {
      e.preventDefault();
      onDeleteRows(selectedRows());
      return;
    }
    if (e.key === 'Escape') {
      if (colsOpen) colsOpen = false;
      return;
    }
    if (editable && focus && !mod && !e.altKey && e.key.length === 1) {
      e.preventDefault();
      void startEdit(focus.r, focus.c, e.key);
      return;
    }
    const page = Math.floor(viewH / ROW_H);
    const moves: Record<string, [number, number]> = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1], PageDown: [page, 0], PageUp: [-page, 0], Tab: [0, e.shiftKey ? -1 : 1] };
    const m = moves[e.key];
    if (!m || !total) return;
    e.preventDefault();
    const cur = focus ?? { r: 0, c: 0 };
    const next = { r: Math.min(total - 1, Math.max(0, cur.r + m[0])), c: Math.min(ncols - 1, Math.max(0, cur.c + m[1])) };
    if (!e.shiftKey || e.key === 'Tab') anchor = next;
    focus = next;
    ensureVisible(next.r);
  }

  // ------------------------------------------------------------ context menu

  function openMenu(e: MouseEvent, r: number, c: number) {
    e.preventDefault();
    if (!inRange(r, c)) anchor = focus = { r, c };
    const ci = vis[c];
    const value = rows[order[r]][ci];
    const items = cellMenu({
      column: columns[ci],
      value,
      copy: () => void copy(),
      copyAs: (format) => void copyAs(format),
      inspectKey: editable ? 'Shift+Enter' : 'Enter',
      inspect: onInspect,
      recordView,
      toggleRecord: () => (recordView = !recordView),
      grouped: view.groupBy.includes(ci),
      toggleGroup: () => view.toggleGroup(ci),
      filter: onFilter && ci < given.length ? (op) => onFilter(ci, op, value) : undefined,
      references: onFollowKey && keyColumns[ci],
      follow: () => onFollowKey?.(ci, value),
      more: rowActions?.(order[r]) ?? [],
    });
    if (editable) {
      const rowsNow = selectedRows();
      items.push('-', ...editMenu({ rows: rowsNow.length, deleted: rowsNow.length > 0 && rowsNow.every((x) => rowMarks[x] === 'del'), edit: canEdit(r, c) ? () => void startEdit(r, c) : undefined, setNull, add: onAddRow, duplicate: onDuplicateRows && (() => onDuplicateRows(rowsNow)), remove: onDeleteRows && (() => onDeleteRows(rowsNow)) }));
    }
    menu = { x: e.clientX, y: e.clientY, items };
  }

  // ------------------------------------------------------------ details, record and stats

  const pick = $derived.by((): CellPick | null => {
    if (!focus) return null;
    const { r, c } = focus;
    const di = order[r];
    const ci = vis[c];
    const row = rows[di];
    if (!row || !columns[ci]) return null;
    // Other rows go to the map only for a column that holds shapes.
    const spatial = viewOf(row[ci], columns[ci]).icon === 'map';
    const g = range;
    const selected: number[] = [];
    if (spatial && g && g.r2 > g.r1) for (let x = g.r1; x <= Math.min(g.r2, g.r1 + 4999); x++) selected.push(x);
    return {
      columns,
      values: row,
      col: ci,
      at: di,
      row: r,
      total,
      more: truncated,
      mark: rowMarks[di],
      column: spatial ? order.map((x) => rows[x][ci]) : [],
      selected,
      references: onFollowKey ? keyColumns : {},
      edited: (x) => !!editedCells?.has(`${di}:${x}`),
      isDefault: (x) => !!defaults?.has(`${di}:${x}`),
      canEdit: (x) => canEditData(r, x),
      edit: (x, text) => editText(di, x, text),
      setNull: (x) => onEdit?.(di, x, null),
      follow: onFollowKey && ((x) => onFollowKey(x, row[x])),
      move: (by) => goTo(r + by),
      choose: (x) => {
        const at = vis.indexOf(x);
        if (at >= 0) anchor = focus = { r, c: at };
      },
      copy: writeClipboard,
    };
  });
  /** What is selected, for the details panel. */
  export function picked() {
    return pick;
  }

  function openHeadMenu(e: MouseEvent, ci: number) {
    e.preventDefault();
    const mine = ci - given.length;
    const items = headMenu({
      view,
      ci,
      columns,
      formula: mine >= 0 && onComputed ? { change: () => (formulaAt = mine), remove: () => ((formulaAt = mine), saveComputed(null)) } : undefined,
      newFormula: onComputed && (() => (formulaAt = computed.length)),
      pickValues: () => (valuesOf = { ci, x: e.clientX, y: e.clientY }),
      keepAll: () => pickValues(ci, null),
      choose: () => (colsOpen = true),
    });
    menu = { x: e.clientX, y: e.clientY, items };
  }
  const recordRow = $derived(recordView && total ? Math.min(focus?.r ?? 0, total - 1) : 0);

  function goTo(row: number) {
    const r = Math.min(total - 1, Math.max(0, row));
    anchor = focus = { r, c: focus?.c ?? 0 };
    if (!recordView) ensureVisible(r);
    if (r >= total - 3 && truncated && !loading) onLoadMore?.();
  }
  /** Changes a value to what was typed, unless it is the same. */
  function editText(row: number, c: number, text: string) {
    const old = rows[row][c];
    if (old === null ? text === '' : String(old) === text) return;
    onEdit?.(row, c, parseTyped(text, columns[c]));
  }

  $effect(() => {
    stats = range ? selectionStats(range, (r, c) => rows[order[r]]?.[vis[c]], (c) => columns[vis[c]].kind === 'number') : null;
  });
</script>

<div class="wrap" style:--rh="{ROW_H}px">
  {#if columns.length === 0}
    <div class="empty">{emptyText}</div>
  {:else if recordView}
    <RecordView {columns} {vis} at={recordRow} {total} {truncated} row={rows[order[recordRow]] ?? []} mark={rowMarks[order[recordRow]]} edited={(ci) => !!editedCells?.has(`${order[recordRow]}:${ci}`)} canEdit={(ci) => canEditData(recordRow, ci)} onEdit={(ci, text) => editText(order[recordRow], ci, text)} onMove={(by) => goTo(recordRow + by)} onClose={() => (recordView = false)} />
  {:else}
    <div class="main">
    {#if view.groupPick !== null}
      {@const g = view.groups.find((x) => x.key === view.groupPick)}
      <div class="gchip">
        <Icon name="group" size={13} />
        <span>{tr('Só o grupo', 'Only the group')} <b class="mono">{g ? g.values.map(showCell).join(' · ') : '—'}</b>: {total.toLocaleString(locale)} {total === 1 ? tr('linha', 'row') : tr('linhas', 'rows')}</span>
        <button class="btn sm ghost" onclick={() => view.pickGroup(null)}><Icon name="close" size={12} />{tr('Ver todas', 'See all')}</button>
      </div>
    {/if}
    <div
      class="grid-scroll"
      bind:this={scroller}
      bind:clientHeight={viewH}
      onscroll={onScroll}
      onkeydown={onKey}
      onpaste={onPaste}
      tabindex="0"
      role="grid"
      aria-rowcount={total}
      aria-colcount={ncols}
    >
      <div class="canvas" style:height="{HEAD_H + total * ROW_H}px" style:width="{fullW}px">
        <div class="head" style:grid-template-columns={templ} style:width="{fullW}px">
          <div class="hcell num">
            <button class="corner" class:on={colsOpen || vis.length < columns.length} title={tr(`Escolher colunas${vis.length < columns.length ? ` (${columns.length - vis.length} ocultas)` : ''}`, `Choose columns${vis.length < columns.length ? ` (${columns.length - vis.length} hidden)` : ''}`)} aria-label={tr('Escolher colunas', 'Choose columns')} aria-expanded={colsOpen} onclick={() => (colsOpen = !colsOpen)}>
              <Icon name="columns" size={13} />{#if vis.length < columns.length}<span class="hid">{columns.length - vis.length}</span>{/if}
            </button>
          </div>
          {#each vis as ci, d (ci)}
            {@const c = columns[ci]}
            <div
              class="hcell"
              class:sorted={view.sort.some((s) => s.col === ci)}
              class:kept={!!view.kept[ci]}
              class:frz={d < view.frozen}
              class:frzlast={d === view.frozen - 1}
              class:grouped={view.groupBy.includes(ci)}
              class:calc={ci >= given.length}
              style:left={d < view.frozen ? `${lefts[d]}px` : null}
              role="columnheader"
              tabindex="-1"
              title={ci >= given.length ? `${c.name} = ${computed[ci - given.length].formula}` : tr(`${c.name} · ${c.typeName}${onSort ? ' · clique para ordenar no banco' : ''} · Shift+clique ordena por várias · botão direito para mais`, `${c.name} · ${c.typeName}${onSort ? ' · click to sort in the database' : ''} · Shift+click to sort by several · right-click for more`)}
              oncontextmenu={(e) => openHeadMenu(e, ci)}
            >
              <button class="hbtn" onclick={(e) => view.toggleSort(ci, e.shiftKey)} ondblclick={() => clickHeader(ci)}>
                <span class="hname">{#if d < view.frozen}<span class="pinmark"><Icon name="pin" size={10} /></span>{/if}{c.name}</span>
                <span class="htype">{showType(c.typeName)}</span>
                {#if view.kept[ci]}<span class="arrow"><Icon name="filter" size={11} /></span>{/if}
                {#if view.sort.some((s) => s.col === ci)}{@const at = view.sort.findIndex((s) => s.col === ci)}<span class="arrow">{view.sort[at].dir === 1 ? '↑' : '↓'}{#if view.sort.length > 1}<sub>{at + 1}</sub>{/if}</span>{/if}
              </button>
              <span class="resize" role="separator" aria-orientation="vertical" onpointerdown={(e) => view.resize(e, ci)} ondblclick={() => view.autoFit(ci)}></span>
            </div>
          {/each}
        </div>
        <div class="rows" style:transform="translateY({HEAD_H + start * ROW_H}px)" style:width="{fullW}px">
          {#each { length: end - start } as _, k (start + k)}
            {@const r = start + k}
            {@const di = order[r]}
            {@const row = rows[di]}
            {@const mark = rowMarks[di]}
            <div class="row" style:--tint={view.colorFor?.(row[view.tint!]) ?? null} class:tinted={!!view.colorFor} class:alt={r % 2 === 1} class:new={mark === 'new'} class:del={mark === 'del'} style:grid-template-columns={templ} role="row">
              <button class="cell num" class:rowsel={range && r >= range.r1 && r <= range.r2} onclick={(e) => clickRow(e, r)} oncontextmenu={(e) => openMenu(e, r, 0)}>
                {#if mark === 'new'}<span class="plus">+</span>{:else}{r + 1}{/if}
              </button>
              {#each vis as ci, d (ci)}
                {@const c = columns[ci]}
                {@const v = row[ci]}
                <div
                  class="cell k-{c.kind}"
                  class:null={v === null}
                  class:t={v === true}
                  class:f={v === false}
                  class:sel={inRange(r, d)}
                  class:edited={editedCells?.has(`${di}:${ci}`)}
                  class:dflt={defaults?.has(`${di}:${ci}`)}
                  class:focus={focus?.r === r && focus?.c === d}
                  class:frz={d < view.frozen}
                  class:frzlast={d === view.frozen - 1}
                  style:left={d < view.frozen ? `${lefts[d]}px` : null}
                  role="gridcell"
                  tabindex="-1"
                  onmousedown={(e) => clickCell(e, r, d)}
                  oncontextmenu={(e) => openMenu(e, r, d)}
                  ondblclick={() => (canEdit(r, d) ? startEdit(r, d) : onInspect())}
                >
                  {defaults?.has(`${di}:${ci}`) ? tr('padrão', 'default') : display(v, c.kind)}
                </div>
              {/each}
            </div>
          {/each}
        </div>
        {#if editing}
          <textarea
            class="celledit k-{columns[vis[editing.c]].kind}"
            bind:this={editor}
            bind:value={editing.text}
            style:left="{editLeft}px"
            style:top="{HEAD_H + editing.r * ROW_H}px"
            style:width="{Math.max(view.widths[vis[editing.c]], 160)}px"
            spellcheck="false"
            onkeydown={editorKey}
            onblur={commitEdit}
            aria-label={tr(`Editar ${columns[vis[editing.c]].name}`, `Edit ${columns[vis[editing.c]].name}`)}
          ></textarea>
        {/if}
      </div>
    </div>
    {#if total === 0}
      <div class="empty over">{Object.keys(view.kept).length ? tr('Nenhuma linha carregada passa no filtro', 'No loaded row passes the filter') : view.groupPick !== null ? tr('Nenhuma linha neste grupo', 'No rows in this group') : emptyText}</div>
    {/if}
    {#if valuesOf}
      {#key valuesOf}<ValuesFilter x={valuesOf.x} y={valuesOf.y} name={columns[valuesOf.ci].name} picked={view.kept[valuesOf.ci] ?? null} load={() => { const ci = valuesOf!.ci; return onValues && ci < given.length ? onValues(ci) : Promise.resolve(countValues(rows, ci, columns[ci].kind)); }} onPick={(v) => pickValues(valuesOf!.ci, v)} onClose={() => (valuesOf = null)} />{/key}
    {/if}
    {#if colsOpen}
      <ColumnsPanel {columns} {vis} frozen={view.frozen} onShow={(ci, on) => (on ? view.show(ci) : view.hide(ci))} onPin={(ci) => view.pinTo(ci)} onShowAll={() => view.showAll()} onUnpin={() => (view.frozen = 0)} onNew={onComputed && (() => ((colsOpen = false), (formulaAt = computed.length)))} onClose={() => (colsOpen = false)} />
    {/if}
    </div>
    {#if view.groupBy.length}
      <GroupsPanel {columns} groups={view.groups} by={view.groupBy} pick={view.groupPick} bind:sum={view.groupSum} loaded={rows.length} {truncated} onPick={(key) => view.pickGroup(key)} onToggle={(ci) => view.toggleGroup(ci)} onClose={() => view.ungroup()} />
    {/if}
  {/if}
  {#if copied}<div class="copied">{copied}</div>{/if}
</div>

{#if formulaAt !== null}
  <!-- A formula can use the calculated columns before it. -->
  <FormulaDialog columns={columns.slice(0, given.length + formulaAt)} {rows} value={computed[formulaAt] ?? null} taken={columns.filter((_, i) => i !== given.length + formulaAt!).map((c) => c.name)} onSave={saveComputed} onRemove={computed[formulaAt] && (() => saveComputed(null))} onClose={() => (formulaAt = null)} />
{/if}
{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .hcell.calc .htype {
    color: var(--accent);
    font-style: italic;
  }
  .wrap {
    position: relative;
    height: 100%;
    display: flex;
    min-height: 0;
  }
  .main {
    position: relative;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .grid-scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    outline: none;
    font: var(--grid-font)/1 var(--mono);
    background: var(--panel);
  }
  .canvas {
    position: relative;
    min-width: 100%;
  }
  .head {
    position: sticky;
    top: 0;
    z-index: 3;
    display: grid;
    height: 34px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--line);
  }
  .arrow sub {
    font-size: 9px;
  }
  .hcell {
    position: relative;
    display: flex;
    border-right: 1px solid var(--line-soft);
  }
  .hcell.num {
    position: sticky;
    left: 0;
    z-index: 2;
    background: var(--panel-2);
  }
  .hbtn {
    all: unset;
    flex: 1;
    display: flex;
    flex-direction: column;
    justify-content: center;
    padding: 0 10px;
    gap: 2px;
    cursor: pointer;
    overflow: hidden;
    position: relative;
  }
  .hbtn:hover {
    background: var(--panel-3);
  }
  .hbtn:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .hname {
    font: 600 12.5px/1.1 var(--font);
    color: var(--ink);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    padding-right: 12px;
  }
  .htype {
    font: 10.5px/1 var(--mono);
    color: var(--faint);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .arrow {
    position: absolute;
    right: 8px;
    top: 9px;
    color: var(--teal);
    font: 600 12px var(--font);
  }
  .sorted .hname {
    color: var(--teal);
  }
  .resize {
    position: absolute;
    right: -4px;
    top: 0;
    bottom: 0;
    width: 8px;
    cursor: col-resize;
    z-index: 2;
  }
  .resize:hover {
    background: linear-gradient(90deg, transparent 3px, var(--accent) 3px, var(--accent) 5px, transparent 5px);
  }
  .rows {
    position: absolute;
    top: 0;
    left: 0;
    will-change: transform;
  }
  .row {
    display: grid;
    height: var(--rh);
  }
  .row {
    --rowbg: transparent;
  }
  .row.alt {
    --rowbg: var(--row-alt);
    background: var(--row-alt);
  }
  .row.tinted {
    --rowbg: var(--tint, transparent);
    background: var(--rowbg);
  }
  .row:hover {
    --rowbg: var(--panel-3);
    background: var(--panel-3);
  }
  /* Pinned columns: solid so the scrolled ones pass under them. */
  .cell.frz {
    position: sticky;
    z-index: 1;
    background: linear-gradient(var(--rowbg), var(--rowbg)), var(--panel);
  }
  .cell.frz.sel {
    background: linear-gradient(var(--sel), var(--sel)), var(--panel);
  }
  .cell.frz.edited {
    background: linear-gradient(var(--edit), var(--edit)), var(--panel);
  }
  .hcell.frz {
    position: sticky;
    z-index: 2;
    background: var(--panel-2);
  }
  .frzlast {
    box-shadow: 6px 0 8px -6px rgb(0 0 0 / 0.45);
    border-right-color: var(--line);
  }
  .cell.frzlast.focus {
    box-shadow:
      inset 0 0 0 1.5px var(--sel-line),
      6px 0 8px -6px rgb(0 0 0 / 0.45);
  }
  .pinmark {
    color: var(--accent);
    margin-right: 4px;
    vertical-align: -1px;
  }
  .hcell.grouped .hname {
    text-decoration: underline dotted var(--teal);
    text-underline-offset: 3px;
  }
  .corner {
    all: unset;
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 2px;
    color: var(--faint);
    cursor: pointer;
  }
  .corner:hover,
  .corner.on {
    color: var(--accent);
    background: var(--panel-3);
  }
  .corner:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .hid {
    font: 600 10px var(--font);
  }
  .gchip {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 4px 6px 4px 12px;
    font-size: 12px;
    color: var(--ink-2);
    background: color-mix(in srgb, var(--teal) 10%, var(--panel-2));
    border-bottom: 1px solid var(--line);
  }
  .gchip :global(svg) {
    color: var(--teal);
  }
  .gchip span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cell {
    padding: 0 10px;
    line-height: var(--rh);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    border-right: 1px solid var(--line-soft);
    color: var(--ink-2);
    cursor: default;
    user-select: none;
  }
  .cell.num {
    all: unset;
    position: sticky;
    left: 0;
    z-index: 1;
    text-align: right;
    padding: 0 9px 0 0;
    line-height: var(--rh);
    color: var(--faint);
    background: var(--panel-2);
    border-right: 1px solid var(--line);
    font: 11px/var(--rh) var(--mono);
    cursor: pointer;
  }
  .cell.num:hover {
    color: var(--ink);
  }
  .cell.num.rowsel {
    color: var(--teal);
    box-shadow: inset 2px 0 0 var(--sel-line);
  }
  .k-number {
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: var(--ink);
  }
  .k-date {
    color: var(--teal);
  }
  .k-json,
  .k-array {
    color: var(--yellow);
  }
  .k-binary {
    color: var(--faint);
  }
  .t {
    color: var(--green);
  }
  .f {
    color: var(--red);
  }
  .cell.null {
    color: var(--faint);
    font-size: 11px;
    letter-spacing: 0.03em;
  }
  .cell.sel {
    background: var(--sel);
  }
  .cell.focus {
    box-shadow: inset 0 0 0 1.5px var(--sel-line);
  }
  .empty {
    flex: 1;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .empty.over {
    position: absolute;
    inset: 34px 0 0 0;
    pointer-events: none;
  }
  .row.new .cell:not(.num) {
    background: color-mix(in srgb, var(--green) 9%, transparent);
  }
  .row.del .cell:not(.num) {
    text-decoration: line-through;
    text-decoration-color: var(--red);
    opacity: 0.55;
    background: color-mix(in srgb, var(--red) 7%, transparent);
  }
  .row.del .cell.num {
    box-shadow: inset 3px 0 0 var(--red);
  }
  .row.new .cell.num {
    box-shadow: inset 3px 0 0 var(--green);
  }
  .cell.dflt {
    color: var(--faint);
    font-style: italic;
    font-family: var(--font);
  }
  .plus {
    color: var(--green);
    font-weight: 700;
  }
  .cell.edited {
    background: var(--edit);
    box-shadow: inset 0 -2px 0 var(--edit-line);
  }
  .cell.edited.focus {
    box-shadow:
      inset 0 0 0 1.5px var(--sel-line),
      inset 0 -2px 0 var(--edit-line);
  }
  .celledit {
    position: absolute;
    z-index: 4;
    min-height: var(--rh);
    height: var(--rh);
    max-height: 220px;
    padding: 0 9px;
    margin: 0;
    border: 0;
    border-radius: 2px;
    outline: 2px solid var(--accent);
    background: var(--panel);
    color: var(--ink);
    font: var(--grid-font)/var(--rh) var(--mono);
    resize: none;
    box-shadow: var(--shadow);
    field-sizing: content;
    white-space: pre-wrap;
  }
  .copied {
    position: absolute;
    right: 14px;
    bottom: 12px;
    background: var(--teal);
    color: #06222a;
    font-weight: 600;
    padding: 4px 10px;
    border-radius: 999px;
    font-size: 12px;
    pointer-events: none;
  }
</style>
