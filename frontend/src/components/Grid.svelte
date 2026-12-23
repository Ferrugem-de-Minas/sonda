<script lang="ts">
  import { locale, tr } from '../lib/i18n';
  // Upper-case type names (INT8, VARCHAR) read better in lower case; mixed-case
  // ones (ClickHouse's UInt64, DateTime64(3, 'America/Sao_Paulo')) keep theirs.
  const showType = (t: string) => (t === t.toUpperCase() ? t.toLowerCase() : t);

  import { tick, untrack } from 'svelte';
  import type { Cell, ColumnInfo } from '../api/types';
  import { app } from '../state/app.svelte';
  import { formatRows, parseTyped, type CopyFormat, type SelectionStats } from '../lib/format';
  import Icon from './Icon.svelte';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';
  import type { CellPick } from '../features/details/pick';
  import ValuesFilter from './ValuesFilter.svelte';
  import { parseBlock } from '../lib/format';
  import { withComputed, type ComputedColumn } from '../lib/formula';
  import FormulaDialog from './FormulaDialog.svelte';
  import { parseGeometry } from '../lib/geo';

  export type FilterOp = '=' | '<>' | 'null' | 'notnull';
  export type Sort = { col: number; dir: 1 | -1 };
  export type ValueCount = { value: Cell; count: number };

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
  }: {
    columns: ColumnInfo[];
    rows: Cell[][];
    /** Calculated columns, shown after the others. */
    computed?: ComputedColumn[];
    /** Lets the person create, change and remove them. */
    onComputed?: (list: ComputedColumn[]) => void;
    truncated?: boolean;
    loading?: boolean;
    onLoadMore?: () => void;
    emptyText?: string;
    dialect?: string;
    /** Quoted table name for "copy as INSERT". */
    tableName?: string;
    /** Sort done by the caller (ORDER BY); without onSort the grid sorts what it holds. */
    sortState?: Sort[];
    onSort?: (sort: Sort[]) => void;
    editable?: boolean;
    rowMarks?: Record<number, 'new' | 'del'>;
    /** `${row}:${col}` of changed cells. */
    editedCells?: Set<string>;
    /** `${row}:${col}` of cells in new rows left to the column default. */
    defaults?: Set<string>;
    onEdit?: (row: number, col: number, value: Cell) => void;
    onDeleteRows?: (rows: number[]) => void;
    onDuplicateRows?: (rows: number[]) => void;
    onAddRow?: () => void;
    onFilter?: (col: number, op: FilterOp, value: Cell) => void;
    /** The distinct values of a column; without it, the ones the grid holds. */
    onValues?: (col: number) => Promise<ValueCount[]>;
    onFilterIn?: (col: number, values: Cell[]) => void;
    /** Adds empty rows at the end and says the index of the first, for a pasted block. */
    onAppendRows?: (count: number) => number;
    /** More items for the menu of a row. */
    rowActions?: (row: number) => (MenuItem | '-')[];
    /** Column index → what it references, for "open referenced row". */
    keyColumns?: Record<number, string>;
    onFollowKey?: (col: number, value: Cell) => void;
    /** Shows the whole value and its row, in the details panel. */
    onInspect: () => void;
    stats?: SelectionStats | null;
    recordView?: boolean;
  } = $props();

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

  const ROW_H = $derived(app.rowH);
  const HEAD_H = 34;
  const OVERSCAN = 8;

  let scroller: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let viewH = $state(400);
  let widths = $state<number[]>([]);
  let localSort = $state<Sort[]>([]);
  /** Values kept in each column when the grid filters by itself. */
  let kept = $state<Record<number, Cell[]>>({});
  let valuesOf = $state<{ ci: number; x: number; y: number } | null>(null);
  /** The column whose values colour the rows. */
  let tint = $state<number | null>(null);
  let anchor = $state<{ r: number; c: number } | null>(null);
  let focus = $state<{ r: number; c: number } | null>(null);
  let copied = $state<string | null>(null);
  let editing = $state<{ r: number; c: number; text: string } | null>(null);
  let editor: HTMLTextAreaElement | undefined = $state();
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);
  /** Shown columns in display order, as indexes into `columns`; selection, focus and editing use display positions. */
  let vis = $state<number[]>([]);
  /** Display columns pinned at the left while scrolling sideways. */
  let frozen = $state(0);
  /** Columns the side panel groups by, and the group the grid is narrowed to. */
  let groupBy = $state<number[]>([]);
  let groupPick = $state<string | null>(null);
  let groupSum = $state<number | null>(null);
  let colsOpen = $state(false);
  let colsFilter = $state('');

  const sort = $derived(onSort ? [...sortState, ...localSort] : localSort);

  // Reset view state when a new result arrives.
  // Hidden, pinned and grouped columns stay while the same columns come back (a refresh, the next page, a rerun).
  let lastCols: ColumnInfo[] | null = null;
  let lastSig = '';
  let lastComputed = '';
  $effect(() => {
    const extra = JSON.stringify(computed);
    if (given === lastCols && extra !== lastComputed) {
      // Only the calculated columns changed: the rest of the view stays.
      const had = untrack(() => widths.length);
      lastComputed = extra;
      untrack(() => {
        widths = columns.map((c, i) => (i < given.length ? widths[i] : measure(c, i)));
        vis = [...vis.filter((i) => i < Math.min(had, columns.length)), ...columns.map((_, i) => i).slice(had)];
        const there = (i: number) => i < columns.length;
        groupBy = groupBy.filter(there);
        groupPick = null;
        if (groupSum !== null && !there(groupSum)) groupSum = null;
        localSort = localSort.filter((s) => there(s.col));
        kept = Object.fromEntries(Object.entries(kept).filter(([i]) => Number(i) < given.length));
        if (tint !== null && !there(tint)) tint = null;
        anchor = focus = editing = null;
      });
    } else if (given !== lastCols) {
      lastCols = given;
      lastComputed = extra;
      widths = columns.map((c, i) => measure(c, i));
      const sig = columns.map((c) => `${c.name}\u0001${c.typeName}`).join('\u0002');
      if (sig !== lastSig) {
        lastSig = sig;
        vis = columns.map((_, i) => i);
        frozen = 0;
        groupBy = [];
        groupPick = null;
        groupSum = null;
        localSort = [];
        kept = {};
        tint = null;
      }
      anchor = focus = editing = null;
      if (scroller) scroller.scrollTop = 0;
    }
  });
  const ncols = $derived(vis.length);

  function display(v: Cell, kind: string): string {
    if (v === null) return 'NULL';
    if (typeof v === 'boolean') return v ? 'true' : 'false';
    let s = String(v);
    if (kind === 'json' && s.length > 2) s = s.replace(/\s*\n\s*/g, ' ');
    if (s.length > 400) s = s.slice(0, 400) + '…';
    return s.replace(/\r?\n/g, ' ⏎ ').replace(/\t/g, ' ');
  }

  let ctx: CanvasRenderingContext2D | null = null;
  function textWidth(text: string, font: string) {
    ctx ??= document.createElement('canvas').getContext('2d');
    if (!ctx) return text.length * 7.6;
    ctx.font = font;
    return ctx.measureText(text).width;
  }

  function measure(c: ColumnInfo, i: number) {
    const px = app.settings.gridFont;
    const mono = `${px}px 'Red Hat Mono', monospace`;
    let max = Math.max(textWidth(c.name, `600 ${px}px 'Red Hat Text', sans-serif`), Math.min(180, textWidth(showType(c.typeName), "10.5px 'Red Hat Mono', monospace"))) + 34;
    const n = Math.min(rows.length, 200);
    let longest = '';
    for (let r = 0; r < n; r++) {
      const v = rows[r][i];
      const s = v === null ? 'NULL' : display(v, c.kind);
      if (s.length > longest.length) longest = s.slice(0, 64);
    }
    max = Math.max(max, textWidth(longest, mono) + 26);
    return Math.round(Math.min(Math.max(max, 64), 420));
  }

  function compare(a: Cell, b: Cell, kind: string) {
    if (a === b) return 0;
    if (a === null) return 1;
    if (b === null) return -1;
    if (kind === 'number') {
      const na = Number(a),
        nb = Number(b);
      if (!isNaN(na) && !isNaN(nb)) return na - nb;
    }
    return String(a).localeCompare(String(b), locale, { numeric: true });
  }

  const NULL_KEY = '\u0000NULL';
  function groupKey(row: Cell[]) {
    return groupBy.map((i) => (row[i] === null ? NULL_KEY : String(row[i]))).join('\u0001');
  }

  const order = $derived.by(() => {
    let idx = rows.map((_, i) => i);
    if (groupPick !== null && groupBy.length) idx = idx.filter((i) => groupKey(rows[i]) === groupPick || rowMarks[i] === 'new');
    for (const [ci, values] of Object.entries(kept)) {
      const set = new Set(values);
      idx = idx.filter((i) => set.has(rows[i][Number(ci)]));
    }
    if (!localSort.length) return idx;
    return idx.sort((x, y) => {
      for (const { col, dir } of localSort) {
        const n = compare(rows[x][col], rows[y][col], columns[col]?.kind ?? 'text');
        if (n) return n * dir;
      }
      return x - y;
    });
  });

  const total = $derived(order.length);
  const start = $derived(Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN));
  const end = $derived(Math.min(total, Math.ceil((scrollTop + viewH) / ROW_H) + OVERSCAN));
  const numW = $derived(Math.max(46, String(total).length * 8 + 22));
  const fullW = $derived(numW + vis.reduce((a, i) => a + (widths[i] ?? 0), 0));
  const templ = $derived(`${numW}px ${vis.map((i) => (widths[i] ?? 80) + 'px').join(' ')}`);
  /** Left edge of each display column, for the pinned ones. */
  const lefts = $derived.by(() => {
    const out: number[] = [];
    let x = numW;
    for (const i of vis) {
      out.push(x);
      x += widths[i] ?? 0;
    }
    return out;
  });

  function onScroll() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    if (truncated && !loading && onLoadMore && scroller.scrollTop + scroller.clientHeight > scroller.scrollHeight - ROW_H * 12) onLoadMore();
  }

  /** Ascending, descending, off; with Shift the other columns keep their order. */
  function toggleSort(i: number, more = false) {
    const cur = sort.find((s) => s.col === i);
    const next: Sort[] = !cur ? [{ col: i, dir: 1 }] : cur.dir === 1 ? [{ col: i, dir: -1 }] : [];
    applySort(!more ? next : cur ? sort.flatMap((s) => (s.col === i ? next : [s])) : [...sort, ...next]);
  }
  function applySort(next: Sort[]) {
    if (!onSort) {
      localSort = next;
      return;
    }
    // The database doesn't know the calculated columns: the grid sorts by those.
    const theirs = next.filter((s) => s.col < given.length);
    localSort = next.filter((s) => s.col >= given.length);
    if (JSON.stringify(theirs) !== JSON.stringify(sortState)) onSort(theirs);
  }

  /** The values of a column with how many rows have each, most common first. */
  function countValues(ci: number): ValueCount[] {
    const m = new Map<Cell, number>();
    for (const r of rows) m.set(r[ci], (m.get(r[ci]) ?? 0) + 1);
    return [...m].map(([value, count]) => ({ value, count })).sort((a, b) => b.count - a.count || compare(a.value, b.value, columns[ci].kind));
  }
  function pickValues(ci: number, values: Cell[] | null) {
    valuesOf = null;
    if (onFilterIn && ci < given.length) {
      if (values) onFilterIn(ci, values);
      return;
    }
    const { [ci]: _, ...rest } = kept;
    kept = values ? { ...rest, [ci]: values } : rest;
    anchor = focus = null;
    if (scroller) scroller.scrollTop = 0;
  }

  // Rows coloured by the value of a column: a shade of one hue for numbers, a hue for each of the most common texts.
  const TINTS = ['#338ced', '#e76624', '#00a888', '#d28e05', '#e24d8b', '#0aac23', '#9887ef', '#eb6263'];
  const colorFor = $derived.by((): ((v: Cell) => string | null) | null => {
    const ci = tint;
    if (ci === null || !columns[ci]) return null;
    if (columns[ci].kind === 'number') {
      let lo = Infinity;
      let hi = -Infinity;
      for (const r of rows) {
        const n = r[ci] === null ? NaN : Number(r[ci]);
        if (n < lo) lo = n;
        if (n > hi) hi = n;
      }
      return (v) => (v === null || Number.isNaN(Number(v)) ? null : `color-mix(in srgb, #338ced ${Math.round(4 + (hi > lo ? (Number(v) - lo) / (hi - lo) : 1) * 36)}%, transparent)`);
    }
    const m = new Map(countValues(ci).slice(0, TINTS.length).map((x, i) => [x.value, TINTS[i]]));
    return (v) => (m.has(v) ? `color-mix(in srgb, ${m.get(v)} 20%, transparent)` : null);
  });

  // Pasting a block from a spreadsheet or from the grid itself.
  function onPaste(e: ClipboardEvent) {
    if (editing || !editable) return;
    // With no cell chosen, as in an empty table, the block becomes new rows.
    const g = range ?? (onAppendRows && ncols ? { r1: total, r2: total, c1: 0, c2: 0 } : null);
    if (!g) return;
    const text = e.clipboardData?.getData('text/plain');
    if (!text) return;
    e.preventDefault();
    const block = parseBlock(text);
    // A block that starts with the names of the columns was copied with its header.
    if (block.length > 1 && block[0].length === ncols && block[0].every((t, c) => t === columns[vis[c]].name)) block.shift();
    const one = block.length === 1 && block[0].length === 1;
    const height = one ? g.r2 - g.r1 + 1 : block.length;
    const width = one ? g.c2 - g.c1 + 1 : Math.min(block[0].length, ncols - g.c1);
    const extra = g.r1 + height - total;
    const at = Array.from({ length: Math.min(height, total - g.r1) }, (_, i) => order[g.r1 + i]);
    if (extra > 0 && onAppendRows) {
      const first = onAppendRows(extra);
      for (let i = 0; i < extra; i++) at.push(first + i);
    }
    let left = 0;
    at.forEach((row, r) => {
      if (rowMarks[row] === 'del') return;
      for (let c = 0; c < width; c++) {
        const ci = vis[g.c1 + c];
        const col = columns[ci];
        const t = one ? block[0][0] : block[r][c];
        if (t === undefined) continue;
        if (col.kind === 'binary' || ci >= given.length) {
          left++;
          continue;
        }
        onEdit?.(row, ci, t === '' && col.kind !== 'text' ? null : parseTyped(t, col));
      }
    });
    if (extra > 0 && !onAppendRows) left += extra * width;
    if (left) app.notify(tr(`${left} valores não couberam na grade.`, `${left} values didn't fit in the grid.`), 'info');
    focus = { r: g.r1 + at.length - 1, c: g.c1 + width - 1 };
    anchor = { r: g.r1, c: g.c1 };
  }

  // Column resize
  function startResize(e: PointerEvent, i: number) {
    e.preventDefault();
    e.stopPropagation();
    const x0 = e.clientX;
    const w0 = widths[i];
    const move = (ev: PointerEvent) => (widths[i] = Math.max(48, w0 + ev.clientX - x0));
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  }
  function autoFit(i: number) {
    widths[i] = measure(columns[i], i);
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

  function rawText(v: Cell) {
    return v === null ? '' : String(v);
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
    const lines: string[] = [];
    if (g.r2 - g.r1 > 0 && g.c1 === 0 && g.c2 === ncols - 1) lines.push(vis.map((i) => columns[i].name).join('\t'));
    for (let r = g.r1; r <= g.r2; r++) {
      const row = rows[order[r]];
      const parts: string[] = [];
      for (let c = g.c1; c <= g.c2; c++) parts.push(rawText(row[vis[c]]).replace(/\t/g, ' ').replace(/\r?\n/g, ' '));
      lines.push(parts.join('\t'));
    }
    const text = g.r1 === g.r2 && g.c1 === g.c2 ? rawText(rows[order[g.r1]][vis[g.c1]]) : lines.join('\n');
    await writeClipboard(text);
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

  function short(v: Cell) {
    const s = v === null ? 'NULL' : String(v);
    return s.length > 24 ? s.slice(0, 23) + '…' : s;
  }

  function openMenu(e: MouseEvent, r: number, c: number) {
    e.preventDefault();
    if (!inRange(r, c)) anchor = focus = { r, c };
    const ci = vis[c];
    const v = rows[order[r]][ci];
    const col = columns[ci];
    const items: (MenuItem | '-')[] = [
      { label: tr('Copiar', 'Copy'), icon: 'copy', hint: 'Ctrl+C', action: () => void copy() },
      { label: tr('Copiar como CSV', 'Copy as CSV'), action: () => void copyAs('csv') },
      { label: tr('Copiar como JSON', 'Copy as JSON'), action: () => void copyAs('json') },
      { label: tr('Copiar como SQL INSERT', 'Copy as SQL INSERT'), action: () => void copyAs('sql') },
      { label: tr('Copiar como Markdown', 'Copy as Markdown'), action: () => void copyAs('markdown') },
      '-',
      { label: viewLabel(v, col), icon: viewIcon(v, col), hint: editable ? 'Shift+Enter' : 'Enter', action: onInspect },
      { label: recordView ? tr('Ver como grade', 'View as grid') : tr('Ver como registro', 'View as record'), icon: 'record', action: () => (recordView = !recordView) },
    ];
    items.push({ label: groupBy.includes(ci) ? tr(`Tirar ${col.name} do agrupamento`, `Remove ${col.name} from grouping`) : tr(`Agrupar por ${col.name}`, `Group by ${col.name}`), icon: 'group', action: () => toggleGroup(ci) });
    if (onFilter && col.kind !== 'binary' && ci < given.length) {
      items.push('-');
      if (v === null) {
        items.push({ label: tr(`Filtrar ${col.name} IS NULL`, `Filter ${col.name} IS NULL`), icon: 'filter', action: () => onFilter(ci, 'null', v) });
        items.push({ label: tr(`Filtrar ${col.name} IS NOT NULL`, `Filter ${col.name} IS NOT NULL`), icon: 'filter', action: () => onFilter(ci, 'notnull', v) });
      } else {
        items.push({ label: tr(`Filtrar ${col.name} = ${short(v)}`, `Filter ${col.name} = ${short(v)}`), icon: 'filter', action: () => onFilter(ci, '=', v) });
        items.push({ label: tr(`Filtrar ${col.name} <> ${short(v)}`, `Filter ${col.name} <> ${short(v)}`), icon: 'filter', action: () => onFilter(ci, '<>', v) });
      }
    }
    if (onFollowKey && keyColumns[ci] && v !== null) {
      items.push({ label: tr(`Abrir ${keyColumns[ci]}`, `Open ${keyColumns[ci]}`), icon: 'link', action: () => onFollowKey(ci, v) });
    }
    const more = rowActions?.(order[r]) ?? [];
    if (more.length) items.push('-', ...more);
    if (editable) {
      const sel = selectedRows();
      const deleted = sel.length > 0 && sel.every((x) => rowMarks[x] === 'del');
      items.push('-');
      if (canEdit(r, c)) items.push({ label: tr('Editar célula', 'Edit cell'), icon: 'edit', hint: 'F2', action: () => void startEdit(r, c) });
      items.push({ label: tr('Definir como NULL', 'Set to NULL'), action: setNull });
      if (onAddRow) items.push({ label: tr('Nova linha', 'New row'), icon: 'plus', action: onAddRow });
      if (onDuplicateRows) items.push({ label: sel.length > 1 ? tr(`Duplicar ${sel.length} linhas`, `Duplicate ${sel.length} rows`) : tr('Duplicar linha', 'Duplicate row'), action: () => onDuplicateRows(sel) });
      if (onDeleteRows)
        items.push({
          label: deleted ? (sel.length > 1 ? tr(`Restaurar ${sel.length} linhas`, `Restore ${sel.length} rows`) : tr('Restaurar linha', 'Restore row')) : sel.length > 1 ? tr(`Excluir ${sel.length} linhas`, `Delete ${sel.length} rows`) : tr('Excluir linha', 'Delete row'),
          icon: deleted ? 'undo' : 'trash',
          hint: 'Del',
          danger: !deleted,
          action: () => onDeleteRows(sel),
        });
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
    const spatial = parseGeometry(row[ci], columns[ci].typeName) !== null;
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

  function viewLabel(v: Cell, col: ColumnInfo) {
    if (v !== null && parseGeometry(v, col.typeName)) return tr('Ver no mapa', 'View on map');
    if (col.kind === 'json') return tr('Ver JSON', 'View JSON');
    if (col.kind === 'binary') return tr('Ver conteúdo', 'View content');
    return tr('Ver valor', 'View value');
  }
  function viewIcon(v: Cell, col: ColumnInfo) {
    if (v !== null && parseGeometry(v, col.typeName)) return 'map';
    if (col.kind === 'json') return 'braces';
    return 'eye';
  }

  // ------------------------------------------------------------ columns: hide, pin, group

  function hideColumn(ci: number) {
    if (vis.length <= 1) return;
    const d = vis.indexOf(ci);
    vis = vis.filter((x) => x !== ci);
    if (d >= 0 && d < frozen) frozen--;
    anchor = focus = null;
  }
  function showColumn(ci: number, on: boolean) {
    if (on) {
      // Back in its place among the shown ones.
      const set = new Set([...vis, ci]);
      vis = columns.map((_, i) => i).filter((i) => set.has(i));
      if (frozen && vis.indexOf(ci) < frozen) frozen++;
    } else hideColumn(ci);
    anchor = focus = null;
  }
  function showAll() {
    vis = columns.map((_, i) => i);
    frozen = 0;
    anchor = focus = null;
  }
  function freezeTo(ci: number) {
    const d = vis.indexOf(ci);
    frozen = frozen === d + 1 ? 0 : d + 1;
  }
  function toggleGroup(ci: number) {
    groupBy = groupBy.includes(ci) ? groupBy.filter((x) => x !== ci) : [...groupBy, ci];
    groupPick = null;
    anchor = focus = null;
  }
  function pickGroup(key: string | null) {
    groupPick = groupPick === key ? null : key;
    anchor = focus = null;
    if (scroller) scroller.scrollTop = 0;
  }

  const groups = $derived.by(() => {
    if (!groupBy.length) return [];
    const m = new Map<string, { key: string; values: Cell[]; count: number; sum: number }>();
    const sc = groupSum;
    for (let i = 0; i < rows.length; i++) {
      if (rowMarks[i] === 'new') continue;
      const row = rows[i];
      const k = groupKey(row);
      let g = m.get(k);
      if (!g) m.set(k, (g = { key: k, values: groupBy.map((c) => row[c]), count: 0, sum: 0 }));
      g.count++;
      if (sc !== null) {
        const n = Number(row[sc]);
        if (row[sc] !== null && !Number.isNaN(n)) g.sum += n;
      }
    }
    return [...m.values()].sort((a, b) => b.count - a.count || String(a.values[0]).localeCompare(String(b.values[0]), locale, { numeric: true }));
  });
  const groupMax = $derived(groups.length ? groups[0].count : 1);
  const numericCols = $derived(columns.map((c, i) => ({ c, i })).filter((x) => x.c.kind === 'number'));
  const fmtNum = (n: number) => n.toLocaleString(locale, { maximumFractionDigits: 2 });
  const showCell = (v: Cell) => (v === null ? 'NULL' : v === '' ? tr('(vazio)', '(empty)') : String(v));

  function openHeadMenu(e: MouseEvent, ci: number) {
    e.preventDefault();
    const col = columns[ci];
    const d = vis.indexOf(ci);
    const mine = ci - given.length;
    const items: (MenuItem | '-')[] = [
      ...(mine >= 0 && onComputed ? [{ label: tr('Mudar a fórmula…', 'Change the formula…'), icon: 'function', action: () => (formulaAt = mine) }, { label: tr('Tirar a coluna', 'Remove the column'), icon: 'trash', action: () => ((formulaAt = mine), saveComputed(null)) }, '-' as const] : []),
      { label: tr('Ordenar crescente', 'Sort ascending'), action: () => applySort([{ col: ci, dir: 1 }]) },
      { label: tr('Ordenar decrescente', 'Sort descending'), action: () => applySort([{ col: ci, dir: -1 }]) },
      ...(sort.length && !sort.some((s) => s.col === ci) ? [{ label: tr('Desempatar por esta coluna', 'Then sort by this column'), hint: 'Shift+' + tr('clique', 'click'), action: () => toggleSort(ci, true) }] : []),
      ...(col.kind !== 'binary' ? ['-' as const, { label: tr('Filtrar por valores…', 'Filter by values…'), icon: 'filter', action: () => (valuesOf = { ci, x: e.clientX, y: e.clientY }) }] : []),
      ...(kept[ci] ? [{ label: tr('Tirar este filtro', 'Remove this filter'), icon: 'close', action: () => pickValues(ci, null) }] : []),
      { label: tint === ci ? tr('Tirar as cores', 'Remove the colours') : tr('Colorir linhas por valor', 'Colour rows by value'), icon: 'palette', action: () => (tint = tint === ci ? null : ci) },
      '-',
      { label: frozen === d + 1 ? tr('Soltar colunas fixas', 'Unpin columns') : d === 0 ? tr(`Fixar ${col.name} à esquerda`, `Pin ${col.name} to the left`) : tr(`Fixar até ${col.name}`, `Pin up to ${col.name}`), icon: 'pin', action: () => freezeTo(ci) },
      { label: groupBy.includes(ci) ? tr('Tirar do agrupamento', 'Remove from grouping') : tr(`Agrupar por ${col.name}`, `Group by ${col.name}`), icon: 'group', action: () => toggleGroup(ci) },
      { label: tr('Ajustar largura', 'Fit width'), icon: 'fit', action: () => autoFit(ci) },
      '-',
      ...(vis.length > 1 ? [{ label: tr(`Ocultar ${col.name}`, `Hide ${col.name}`), icon: 'eye-off', action: () => hideColumn(ci) }] : []),
      ...(onComputed ? [{ label: tr('Nova coluna calculada…', 'New calculated column…'), icon: 'function', action: () => (formulaAt = computed.length) }] : []),
      { label: tr('Escolher colunas…', 'Choose columns…'), icon: 'columns', action: () => (colsOpen = true) },
    ];
    if (vis.length < columns.length) items.push({ label: tr(`Mostrar todas (${columns.length - vis.length} ocultas)`, `Show all (${columns.length - vis.length} hidden)`), icon: 'eye', action: showAll });
    menu = { x: e.clientX, y: e.clientY, items };
  }
  const recordRow = $derived(recordView && total ? Math.min(focus?.r ?? 0, total - 1) : 0);

  function goTo(row: number) {
    const r = Math.min(total - 1, Math.max(0, row));
    anchor = focus = { r, c: focus?.c ?? 0 };
    if (!recordView) ensureVisible(r);
    if (r >= total - 3 && truncated && !loading) onLoadMore?.();
  }
  const moveRecord = (d: number) => goTo(recordRow + d);

  function recordKey(e: KeyboardEvent) {
    if ((e.target as HTMLElement).tagName === 'TEXTAREA') return;
    if (e.key === 'ArrowLeft' || e.key === 'PageUp') {
      e.preventDefault();
      moveRecord(-1);
    } else if (e.key === 'ArrowRight' || e.key === 'PageDown') {
      e.preventDefault();
      moveRecord(1);
    }
  }

  /** Changes a value to what was typed, unless it is the same. */
  function editText(row: number, c: number, text: string) {
    const old = rows[row][c];
    if (old === null ? text === '' : String(old) === text) return;
    onEdit?.(row, c, parseTyped(text, columns[c]));
  }

  const computedStats = $derived.by((): SelectionStats | null => {
    const g = range;
    if (!g) return null;
    const cells = (g.r2 - g.r1 + 1) * (g.c2 - g.c1 + 1);
    if (cells < 2) return null;
    let numbers = 0,
      sum = 0,
      min = Infinity,
      max = -Infinity;
    if (cells <= 200_000) {
      for (let r = g.r1; r <= g.r2; r++) {
        const row = rows[order[r]];
        if (!row) continue;
        for (let c = g.c1; c <= g.c2; c++) {
          if (columns[vis[c]].kind !== 'number') continue;
          const v = row[vis[c]];
          if (v === null || v === '') continue;
          const n = typeof v === 'number' ? v : Number(v);
          if (Number.isNaN(n)) continue;
          numbers++;
          sum += n;
          if (n < min) min = n;
          if (n > max) max = n;
        }
      }
    }
    return { cells, numbers, sum, avg: numbers ? sum / numbers : 0, min, max };
  });
  $effect(() => {
    stats = computedStats;
  });
</script>

<div class="wrap" style:--rh="{ROW_H}px">
  {#if columns.length === 0}
    <div class="empty">{emptyText}</div>
  {:else if recordView}
    {@const row = rows[order[recordRow]] ?? []}
    {@const mark = rowMarks[order[recordRow]]}
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div class="record scroll-thin" tabindex="0" role="region" aria-label={tr('Registro', 'Record')} onkeydown={recordKey}>
      <header class="rechead">
        <button class="btn sm icon ghost" aria-label={tr('Registro anterior', 'Previous record')} disabled={recordRow === 0} onclick={() => moveRecord(-1)}><Icon name="chevron-left" size={14} /></button>
        <span>{tr('Registro', 'Record')} <b>{total ? recordRow + 1 : 0}</b> {tr('de', 'of')} {total.toLocaleString(locale)}{truncated ? '+' : ''}</span>
        <button class="btn sm icon ghost" aria-label={tr('Próximo registro', 'Next record')} disabled={recordRow >= total - 1} onclick={() => moveRecord(1)}><Icon name="chevron-right" size={14} /></button>
        {#if mark === 'new'}<span class="badge new">{tr('nova', 'new')}</span>{:else if mark === 'del'}<span class="badge del">{tr('será excluída', 'will be deleted')}</span>{/if}
        <span class="grow"></span>
        <button class="btn sm ghost" onclick={() => (recordView = false)}><Icon name="table" size={13} />{tr('Ver como grade', 'View as grid')}</button>
      </header>
      <dl>
        {#each vis as ci (ci)}
          {@const c = columns[ci]}
          {@const v = row[ci]}
          <dt title={c.typeName}>
            <span class="rname">{c.name}</span>
            <span class="rtype">{showType(c.typeName)}</span>
          </dt>
          <dd class:edited={editedCells?.has(`${order[recordRow]}:${ci}`)}>
            {#if canEditData(recordRow, ci)}
              <textarea
                class="rval k-{c.kind}"
                class:null={v === null}
                rows={1}
                placeholder={v === null ? 'NULL' : ''}
                value={v === null ? '' : String(v)}
                spellcheck="false"
                onchange={(e) => editText(order[recordRow], ci, (e.target as HTMLTextAreaElement).value)}
              ></textarea>
            {:else}
              <div class="rval ro k-{c.kind}" class:null={v === null}>{v === null ? 'NULL' : String(v)}</div>
            {/if}
          </dd>
        {/each}
      </dl>
    </div>
  {:else}
    <div class="main">
    {#if groupPick !== null}
      {@const g = groups.find((x) => x.key === groupPick)}
      <div class="gchip">
        <Icon name="group" size={13} />
        <span>{tr('Só o grupo', 'Only the group')} <b class="mono">{g ? g.values.map(showCell).join(' · ') : '—'}</b>: {total.toLocaleString(locale)} {total === 1 ? tr('linha', 'row') : tr('linhas', 'rows')}</span>
        <button class="btn sm ghost" onclick={() => pickGroup(null)}><Icon name="close" size={12} />{tr('Ver todas', 'See all')}</button>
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
              class:sorted={sort.some((s) => s.col === ci)}
              class:kept={!!kept[ci]}
              class:frz={d < frozen}
              class:frzlast={d === frozen - 1}
              class:grouped={groupBy.includes(ci)}
              class:calc={ci >= given.length}
              style:left={d < frozen ? `${lefts[d]}px` : null}
              role="columnheader"
              tabindex="-1"
              title={ci >= given.length ? `${c.name} = ${computed[ci - given.length].formula}` : tr(`${c.name} · ${c.typeName}${onSort ? ' · clique para ordenar no banco' : ''} · Shift+clique ordena por várias · botão direito para mais`, `${c.name} · ${c.typeName}${onSort ? ' · click to sort in the database' : ''} · Shift+click to sort by several · right-click for more`)}
              oncontextmenu={(e) => openHeadMenu(e, ci)}
            >
              <button class="hbtn" onclick={(e) => toggleSort(ci, e.shiftKey)} ondblclick={() => clickHeader(ci)}>
                <span class="hname">{#if d < frozen}<span class="pinmark"><Icon name="pin" size={10} /></span>{/if}{c.name}</span>
                <span class="htype">{showType(c.typeName)}</span>
                {#if kept[ci]}<span class="arrow"><Icon name="filter" size={11} /></span>{/if}
                {#if sort.some((s) => s.col === ci)}{@const at = sort.findIndex((s) => s.col === ci)}<span class="arrow">{sort[at].dir === 1 ? '↑' : '↓'}{#if sort.length > 1}<sub>{at + 1}</sub>{/if}</span>{/if}
              </button>
              <span class="resize" role="separator" aria-orientation="vertical" onpointerdown={(e) => startResize(e, ci)} ondblclick={() => autoFit(ci)}></span>
            </div>
          {/each}
        </div>
        <div class="rows" style:transform="translateY({HEAD_H + start * ROW_H}px)" style:width="{fullW}px">
          {#each { length: end - start } as _, k (start + k)}
            {@const r = start + k}
            {@const di = order[r]}
            {@const row = rows[di]}
            {@const mark = rowMarks[di]}
            <div class="row" style:--tint={colorFor?.(row[tint!]) ?? null} class:tinted={!!colorFor} class:alt={r % 2 === 1} class:new={mark === 'new'} class:del={mark === 'del'} style:grid-template-columns={templ} role="row">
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
                  class:frz={d < frozen}
                  class:frzlast={d === frozen - 1}
                  style:left={d < frozen ? `${lefts[d]}px` : null}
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
            style:width="{Math.max(widths[vis[editing.c]], 160)}px"
            spellcheck="false"
            onkeydown={editorKey}
            onblur={commitEdit}
            aria-label={tr(`Editar ${columns[vis[editing.c]].name}`, `Edit ${columns[vis[editing.c]].name}`)}
          ></textarea>
        {/if}
      </div>
    </div>
    {#if total === 0}
      <div class="empty over">{Object.keys(kept).length ? tr('Nenhuma linha carregada passa no filtro', 'No loaded row passes the filter') : groupPick !== null ? tr('Nenhuma linha neste grupo', 'No rows in this group') : emptyText}</div>
    {/if}
    {#if valuesOf}
      {#key valuesOf}<ValuesFilter x={valuesOf.x} y={valuesOf.y} name={columns[valuesOf.ci].name} picked={kept[valuesOf.ci] ?? null} load={() => { const ci = valuesOf!.ci; return onValues && ci < given.length ? onValues(ci) : Promise.resolve(countValues(ci)); }} onPick={(v) => pickValues(valuesOf!.ci, v)} onClose={() => (valuesOf = null)} />{/key}
    {/if}
    {#if colsOpen}
      <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
      <div class="cols-back" onclick={() => (colsOpen = false)}></div>
      <div class="cols" role="dialog" aria-label={tr('Colunas', 'Columns')}>
        <header>
          <b>{tr('Colunas', 'Columns')}</b>
          <span class="muted">{vis.length} {tr('de', 'of')} {columns.length} {tr('à mostra', 'shown')}</span>
          <span class="grow"></span>
          <button class="btn sm icon ghost" aria-label={tr('Fechar', 'Close')} onclick={() => (colsOpen = false)}><Icon name="close" size={13} /></button>
        </header>
        {#if columns.length > 8}<input class="input sm" placeholder={tr('Achar coluna…', 'Find column…')} bind:value={colsFilter} aria-label={tr('Achar coluna', 'Find column')} />{/if}
        <ul class="scroll-thin">
          {#each columns as c, ci (ci)}
            {#if !colsFilter || c.name.toLowerCase().includes(colsFilter.toLowerCase())}
              {@const on = vis.includes(ci)}
              {@const d = vis.indexOf(ci)}
              <li>
                <label>
                  <input type="checkbox" checked={on} disabled={on && vis.length === 1} onchange={(e) => showColumn(ci, (e.target as HTMLInputElement).checked)} />
                  <span class="cn">{c.name}</span>
                  <span class="ct mono">{showType(c.typeName)}</span>
                </label>
                {#if on}
                  <button class="pin" class:on={d < frozen} title={d < frozen ? tr('Fixa à esquerda (clique para soltar até aqui)', 'Pinned to the left (click to unpin up to here)') : tr('Fixar até esta coluna', 'Pin up to this column')} aria-label={tr(`Fixar até ${c.name}`, `Pin up to ${c.name}`)} onclick={() => freezeTo(ci)}><Icon name="pin" size={12} /></button>
                {/if}
              </li>
            {/if}
          {/each}
        </ul>
        <footer>
          <button class="link" onclick={showAll} disabled={vis.length === columns.length && !frozen}>{tr('Mostrar todas', 'Show all')}</button>
          {#if frozen}<button class="link" onclick={() => (frozen = 0)}>{tr('Soltar fixas (', 'Unpin (')}{frozen})</button>{/if}
          {#if onComputed}<button class="link" onclick={() => ((colsOpen = false), (formulaAt = computed.length))}>{tr('Nova calculada…', 'New calculated…')}</button>{/if}
        </footer>
      </div>
    {/if}
    </div>
    {#if groupBy.length}
      <aside class="groups">
        <header>
          <div class="gt">
            <b>{tr('Grupos', 'Groups')}</b>
            <span class="muted">{groups.length.toLocaleString(locale)} {tr('em', 'in')} {rows.length.toLocaleString(locale)} {truncated ? tr('linhas carregadas', 'loaded rows') : tr('linhas', 'rows')}</span>
          </div>
          <button class="btn sm icon ghost" aria-label={tr('Fechar agrupamento', 'Close grouping')} title={tr('Parar de agrupar', 'Stop grouping')} onclick={() => { groupBy = []; groupPick = null; }}><Icon name="close" size={13} /></button>
        </header>
        <div class="gby">
          {#each groupBy as ci (ci)}
            <span class="tag"><Icon name="group" size={11} />{columns[ci].name}<button aria-label={tr(`Tirar ${columns[ci].name}`, `Remove ${columns[ci].name}`)} onclick={() => toggleGroup(ci)}><Icon name="close" size={10} /></button></span>
          {/each}
          {#if numericCols.length}
            <select class="input sm" aria-label={tr('Somar uma coluna por grupo', 'Sum a column per group')} bind:value={groupSum}>
              <option value={null}>{tr('só contar', 'count only')}</option>
              {#each numericCols as n (n.i)}<option value={n.i}>{tr('somar', 'sum')} {n.c.name}</option>{/each}
            </select>
          {/if}
        </div>
        {#if truncated}<p class="gnote">{tr('Conta só o que já foi carregado. Role a grade até o fim para incluir o resto.', 'Counts only what has been loaded. Scroll the grid to the end to include the rest.')}</p>{/if}
        <ul class="glist scroll-thin" role="listbox" aria-label={tr('Grupos', 'Groups')}>
          {#each groups.slice(0, 500) as g (g.key)}
            <li>
              <button role="option" aria-selected={groupPick === g.key} class:on={groupPick === g.key} onclick={() => pickGroup(g.key)}>
                <span class="gv mono" class:nul={g.values.every((v) => v === null)}>{g.values.map(showCell).join(' · ')}</span>
                <span class="gc">{g.count.toLocaleString(locale)}{#if groupSum !== null}<small>{fmtNum(g.sum)}</small>{/if}</span>
                <span class="gbar" style:width="{(g.count / groupMax) * 100}%"></span>
              </button>
            </li>
          {/each}
          {#if groups.length > 500}<li class="gnote">{tr('e mais', 'and')} {(groups.length - 500).toLocaleString(locale)} {tr('grupos', 'more groups')}</li>{/if}
        </ul>
      </aside>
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
  .cols-back {
    position: absolute;
    inset: 0;
    z-index: 9;
  }
  .cols {
    position: absolute;
    top: 36px;
    left: 6px;
    z-index: 10;
    width: 300px;
    max-height: min(460px, calc(100% - 44px));
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    background: var(--panel-2);
    border: 1px solid var(--line);
    border-radius: 10px;
    box-shadow: var(--shadow);
    font-size: 12.5px;
  }
  .cols header,
  .cols footer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .cols header .muted {
    font-size: 11.5px;
  }
  .cols ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: auto;
    min-height: 0;
  }
  .cols li {
    display: flex;
    align-items: center;
    border-radius: 6px;
  }
  .cols li:hover {
    background: var(--panel-3);
  }
  .cols label {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 6px;
    min-width: 0;
    cursor: pointer;
  }
  .cols input[type='checkbox'] {
    accent-color: var(--accent);
  }
  .cn {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ink);
  }
  .ct {
    margin-left: auto;
    font-size: 10.5px;
    color: var(--faint);
    white-space: nowrap;
  }
  .pin {
    all: unset;
    padding: 4px 6px;
    color: var(--faint);
    cursor: pointer;
    border-radius: 5px;
    opacity: 0.5;
  }
  .cols li:hover .pin,
  .pin:focus-visible,
  .pin.on {
    opacity: 1;
  }
  .pin.on {
    color: var(--accent);
  }
  .pin:hover {
    color: var(--ink);
  }
  .link {
    all: unset;
    cursor: pointer;
    color: var(--accent);
    font-size: 12px;
  }
  .link:disabled {
    color: var(--faint);
    cursor: default;
  }
  .link:not(:disabled):hover,
  .link:focus-visible {
    text-decoration: underline;
  }
  .groups {
    width: 290px;
    flex: none;
    border-left: 1px solid var(--line);
    background: var(--panel-2);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .groups header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
  }
  .gt {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  .gt .muted {
    font-size: 11.5px;
  }
  .gby {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line-soft);
  }
  .gby select {
    margin-left: auto;
    max-width: 140px;
  }
  .tag {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 4px 2px 8px;
    border-radius: 999px;
    font-size: 12px;
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 14%, transparent);
  }
  .tag button {
    all: unset;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    cursor: pointer;
  }
  .tag button:hover,
  .tag button:focus-visible {
    background: color-mix(in srgb, var(--teal) 28%, transparent);
  }
  .gnote {
    margin: 0;
    padding: 6px 10px;
    font-size: 11.5px;
    color: var(--muted);
  }
  .glist {
    list-style: none;
    margin: 0;
    padding: 4px;
    overflow: auto;
    flex: 1;
  }
  .glist button {
    all: unset;
    box-sizing: border-box;
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px 8px;
    border-radius: 6px;
    cursor: pointer;
    overflow: hidden;
  }
  .glist button:hover {
    background: var(--panel-3);
  }
  .glist button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .glist button.on {
    background: color-mix(in srgb, var(--teal) 16%, var(--panel-2));
  }
  .gv {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--ink);
  }
  .gv.nul {
    color: var(--faint);
  }
  .gc {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    font: 600 12px var(--mono);
    color: var(--ink-2);
    font-variant-numeric: tabular-nums;
  }
  .gc small {
    font-weight: 400;
    font-size: 10.5px;
    color: var(--muted);
  }
  .gbar {
    position: absolute;
    left: 8px;
    bottom: 3px;
    height: 2px;
    max-width: calc(100% - 16px);
    border-radius: 2px;
    background: var(--teal);
    opacity: 0.55;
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
  .record {
    flex: 1;
    overflow: auto;
    outline: none;
    background: var(--panel);
  }
  .rechead {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 10px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--line);
    font-size: 12.5px;
    color: var(--muted);
  }
  .rechead b {
    color: var(--ink);
  }
  .grow {
    flex: 1;
  }
  .badge {
    font-size: 11px;
    font-weight: 600;
    padding: 1px 7px;
    border-radius: 999px;
  }
  .badge.new {
    color: var(--green);
    background: color-mix(in srgb, var(--green) 14%, transparent);
  }
  .badge.del {
    color: var(--red);
    background: color-mix(in srgb, var(--red) 14%, transparent);
  }
  .record dl {
    display: grid;
    grid-template-columns: minmax(140px, 240px) 1fr;
    margin: 0;
  }
  .record dt,
  .record dd {
    margin: 0;
    border-bottom: 1px solid var(--line-soft);
    min-height: 34px;
  }
  .record dt {
    display: flex;
    flex-direction: column;
    justify-content: center;
    padding: 5px 12px;
    background: var(--panel-2);
    border-right: 1px solid var(--line-soft);
  }
  .rname {
    font: 600 12.5px var(--font);
    color: var(--ink);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rtype {
    font: 10.5px var(--mono);
    color: var(--faint);
  }
  .record dd.edited {
    background: var(--edit);
    box-shadow: inset 3px 0 0 var(--edit-line);
  }
  .rval {
    display: block;
    width: 100%;
    margin: 0;
    padding: 8px 12px;
    border: 0;
    background: transparent;
    color: var(--ink-2);
    font: var(--grid-font)/1.5 var(--mono);
    white-space: pre-wrap;
    word-break: break-word;
    resize: none;
    field-sizing: content;
    max-height: 240px;
    user-select: text;
  }
  textarea.rval:hover {
    background: var(--row-hover);
  }
  textarea.rval:focus {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    background: var(--panel);
  }
  .rval.null,
  textarea.rval::placeholder {
    color: var(--faint);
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
