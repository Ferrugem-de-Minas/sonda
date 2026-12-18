<script lang="ts">
  // Upper-case type names (INT8, VARCHAR) read better in lower case; mixed-case
  // ones (ClickHouse's UInt64, DateTime64(3, 'America/Sao_Paulo')) keep theirs.
  const showType = (t: string) => (t === t.toUpperCase() ? t.toLowerCase() : t);

  import { tick } from 'svelte';
  import type { Cell, ColumnInfo } from '../lib/types';
  import { app } from '../lib/state.svelte';
  import { formatRows, parseTyped, type CopyFormat, type SelectionStats } from '../lib/format';
  import Icon from './Icon.svelte';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';

  export type FilterOp = '=' | '<>' | 'null' | 'notnull';

  let {
    columns,
    rows,
    truncated = false,
    loading = false,
    onLoadMore,
    emptyText = 'Nenhuma linha',
    dialect = 'postgres',
    tableName,
    sortState = null,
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
    keyColumns = {},
    onFollowKey,
    stats = $bindable(null),
    recordView = $bindable(false),
  }: {
    columns: ColumnInfo[];
    rows: Cell[][];
    truncated?: boolean;
    loading?: boolean;
    onLoadMore?: () => void;
    emptyText?: string;
    dialect?: string;
    /** Quoted table name for "copy as INSERT". */
    tableName?: string;
    /** Sort done by the caller (ORDER BY); without onSort the grid sorts what it holds. */
    sortState?: { col: number; dir: 1 | -1 } | null;
    onSort?: (col: number, dir: 1 | -1 | null) => void;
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
    /** Column index → what it references, for "open referenced row". */
    keyColumns?: Record<number, string>;
    onFollowKey?: (col: number, value: Cell) => void;
    stats?: SelectionStats | null;
    recordView?: boolean;
  } = $props();

  const ROW_H = $derived(app.rowH);
  const HEAD_H = 34;
  const OVERSCAN = 8;

  let scroller: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let viewH = $state(400);
  let widths = $state<number[]>([]);
  let localSort = $state<{ col: number; dir: 1 | -1 } | null>(null);
  let anchor = $state<{ r: number; c: number } | null>(null);
  let focus = $state<{ r: number; c: number } | null>(null);
  let viewer = $state<{ r: number; c: number } | null>(null);
  let copied = $state<string | null>(null);
  let editing = $state<{ r: number; c: number; text: string } | null>(null);
  let editor: HTMLTextAreaElement | undefined = $state();
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);

  const sort = $derived(onSort ? sortState : localSort);

  // Reset view state when a new result arrives.
  let lastCols: ColumnInfo[] | null = null;
  $effect(() => {
    if (columns !== lastCols) {
      lastCols = columns;
      widths = columns.map((c, i) => measure(c, i));
      localSort = null;
      anchor = focus = viewer = editing = null;
      if (scroller) scroller.scrollTop = 0;
    }
  });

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
    return String(a).localeCompare(String(b), 'pt-BR', { numeric: true });
  }

  const order = $derived.by(() => {
    const idx = rows.map((_, i) => i);
    if (!localSort || onSort) return idx;
    const { col, dir } = localSort;
    const kind = columns[col]?.kind ?? 'text';
    return idx.sort((x, y) => compare(rows[x][col], rows[y][col], kind) * dir);
  });

  const total = $derived(rows.length);
  const start = $derived(Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN));
  const end = $derived(Math.min(total, Math.ceil((scrollTop + viewH) / ROW_H) + OVERSCAN));
  const numW = $derived(Math.max(46, String(total).length * 8 + 22));
  const fullW = $derived(numW + widths.reduce((a, b) => a + b, 0));
  const templ = $derived(`${numW}px ${widths.map((w) => w + 'px').join(' ')}`);

  function onScroll() {
    if (!scroller) return;
    scrollTop = scroller.scrollTop;
    if (truncated && !loading && onLoadMore && scroller.scrollTop + scroller.clientHeight > scroller.scrollHeight - ROW_H * 12) onLoadMore();
  }

  function toggleSort(i: number) {
    const next: { col: number; dir: 1 | -1 } | null = !sort || sort.col !== i ? { col: i, dir: 1 } : sort.dir === 1 ? { col: i, dir: -1 } : null;
    if (onSort) onSort(i, next?.dir ?? null);
    else localSort = next;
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
    if (e.shiftKey && anchor) focus = { r, c: columns.length - 1 };
    else {
      anchor = { r, c: 0 };
      focus = { r, c: columns.length - 1 };
    }
    scroller?.focus({ preventScroll: true });
  }
  function clickHeader(c: number) {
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

  async function writeClipboard(text: string, label = 'Copiado') {
    try {
      await navigator.clipboard.writeText(text);
      flash(label);
    } catch {
      flash('A área de transferência está bloqueada');
    }
  }

  async function copy() {
    const g = range;
    if (!g) return;
    const lines: string[] = [];
    if (g.r2 - g.r1 > 0 && g.c1 === 0 && g.c2 === columns.length - 1) lines.push(columns.map((c) => c.name).join('\t'));
    for (let r = g.r1; r <= g.r2; r++) {
      const row = rows[order[r]];
      const parts: string[] = [];
      for (let c = g.c1; c <= g.c2; c++) parts.push(rawText(row[c]).replace(/\t/g, ' ').replace(/\r?\n/g, ' '));
      lines.push(parts.join('\t'));
    }
    const text = g.r1 === g.r2 && g.c1 === g.c2 ? rawText(rows[order[g.r1]][g.c1]) : lines.join('\n');
    await writeClipboard(text);
  }

  const FORMAT_LABEL: Record<CopyFormat, string> = { tsv: 'TSV', csv: 'CSV', json: 'JSON', sql: 'SQL INSERT', markdown: 'Markdown' };

  /** Copies the selected rows and columns (the whole row when one cell is selected) in a format. */
  async function copyAs(format: CopyFormat) {
    const g = range;
    if (!g) return;
    const single = g.c1 === g.c2 && g.r1 === g.r2;
    const c1 = single ? 0 : g.c1;
    const c2 = single ? columns.length - 1 : g.c2;
    const cols = columns.slice(c1, c2 + 1);
    const data: Cell[][] = [];
    for (let r = g.r1; r <= g.r2; r++) data.push(rows[order[r]].slice(c1, c2 + 1));
    await writeClipboard(formatRows(format, cols, data, dialect, tableName), `Copiado como ${FORMAT_LABEL[format]}`);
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
    const c = Math.min(col, columns.length - 1);
    anchor = focus = { r: pos, c };
    ensureVisible(pos);
    scroller?.focus({ preventScroll: true });
  }

  // ------------------------------------------------------------ editing

  function canEdit(r: number, c: number) {
    return editable && !!onEdit && columns[c]?.kind !== 'binary' && rowMarks[order[r]] !== 'del';
  }

  async function startEdit(r: number, c: number, initial?: string) {
    if (!canEdit(r, c)) return;
    const v = rows[order[r]][c];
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
    const old = rows[row]?.[e.c];
    if (old === undefined) return;
    if (old === null && e.text === '') return;
    if (old !== null && String(old) === e.text) return;
    onEdit?.(row, e.c, parseTyped(e.text, columns[e.c]));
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
        const c = Math.min(columns.length - 1, Math.max(0, cur.c + (e.shiftKey ? -1 : 1)));
        anchor = focus = { r: cur.r, c };
        void startEdit(cur.r, c);
      }
    }
  }

  const editLeft = $derived(editing ? numW + widths.slice(0, editing.c).reduce((a, b) => a + b, 0) : 0);

  function setNull() {
    const g = range;
    if (!g || !editable) return;
    for (let r = g.r1; r <= g.r2; r++) for (let c = g.c1; c <= g.c2; c++) if (canEdit(r, c) && rows[order[r]][c] !== null) onEdit?.(order[r], c, null);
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
      focus = { r: total - 1, c: columns.length - 1 };
      return;
    }
    if (e.key === 'Enter' && focus) {
      e.preventDefault();
      if (editable && !e.shiftKey) void startEdit(focus.r, focus.c);
      else viewer = { ...focus };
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
      viewer = null;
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
    const next = { r: Math.min(total - 1, Math.max(0, cur.r + m[0])), c: Math.min(columns.length - 1, Math.max(0, cur.c + m[1])) };
    if (!e.shiftKey || e.key === 'Tab') anchor = next;
    focus = next;
    ensureVisible(next.r);
    if (viewer) viewer = { ...next };
  }

  // ------------------------------------------------------------ context menu

  function short(v: Cell) {
    const s = v === null ? 'NULL' : String(v);
    return s.length > 24 ? s.slice(0, 23) + '…' : s;
  }

  function openMenu(e: MouseEvent, r: number, c: number) {
    e.preventDefault();
    if (!inRange(r, c)) anchor = focus = { r, c };
    const v = rows[order[r]][c];
    const col = columns[c];
    const items: (MenuItem | '-')[] = [
      { label: 'Copiar', icon: 'copy', hint: 'Ctrl+C', action: () => void copy() },
      { label: 'Copiar como CSV', action: () => void copyAs('csv') },
      { label: 'Copiar como JSON', action: () => void copyAs('json') },
      { label: 'Copiar como SQL INSERT', action: () => void copyAs('sql') },
      { label: 'Copiar como Markdown', action: () => void copyAs('markdown') },
      '-',
      { label: 'Ver valor', icon: 'eye', hint: editable ? 'Shift+Enter' : 'Enter', action: () => (viewer = { r, c }) },
      { label: recordView ? 'Ver como grade' : 'Ver como registro', icon: 'record', action: () => (recordView = !recordView) },
    ];
    if (onFilter && col.kind !== 'binary') {
      items.push('-');
      if (v === null) {
        items.push({ label: `Filtrar ${col.name} IS NULL`, icon: 'filter', action: () => onFilter(c, 'null', v) });
        items.push({ label: `Filtrar ${col.name} IS NOT NULL`, icon: 'filter', action: () => onFilter(c, 'notnull', v) });
      } else {
        items.push({ label: `Filtrar ${col.name} = ${short(v)}`, icon: 'filter', action: () => onFilter(c, '=', v) });
        items.push({ label: `Filtrar ${col.name} <> ${short(v)}`, icon: 'filter', action: () => onFilter(c, '<>', v) });
      }
    }
    if (onFollowKey && keyColumns[c] && v !== null) {
      items.push({ label: `Abrir ${keyColumns[c]}`, icon: 'link', action: () => onFollowKey(c, v) });
    }
    if (editable) {
      const sel = selectedRows();
      const deleted = sel.length > 0 && sel.every((x) => rowMarks[x] === 'del');
      items.push('-');
      if (canEdit(r, c)) items.push({ label: 'Editar célula', icon: 'edit', hint: 'F2', action: () => void startEdit(r, c) });
      items.push({ label: 'Definir como NULL', action: setNull });
      if (onAddRow) items.push({ label: 'Nova linha', icon: 'plus', action: onAddRow });
      if (onDuplicateRows) items.push({ label: sel.length > 1 ? `Duplicar ${sel.length} linhas` : 'Duplicar linha', action: () => onDuplicateRows(sel) });
      if (onDeleteRows)
        items.push({
          label: deleted ? (sel.length > 1 ? `Restaurar ${sel.length} linhas` : 'Restaurar linha') : sel.length > 1 ? `Excluir ${sel.length} linhas` : 'Excluir linha',
          icon: deleted ? 'undo' : 'trash',
          hint: 'Del',
          danger: !deleted,
          action: () => onDeleteRows(sel),
        });
    }
    menu = { x: e.clientX, y: e.clientY, items };
  }

  // ------------------------------------------------------------ viewer, record and stats

  const viewerValue = $derived.by(() => {
    if (!viewer) return null;
    const v = rows[order[viewer.r]]?.[viewer.c];
    const col = columns[viewer.c];
    let text = v === null || v === undefined ? 'NULL' : String(v);
    if (col?.kind === 'json' && typeof v === 'string') {
      try {
        text = JSON.stringify(JSON.parse(v), null, 2);
      } catch {
        /* keep raw */
      }
    }
    return { text, col, isNull: v === null };
  });

  const recordRow = $derived(recordView && total ? Math.min(focus?.r ?? 0, total - 1) : 0);

  function moveRecord(d: number) {
    const r = Math.min(total - 1, Math.max(0, recordRow + d));
    anchor = focus = { r, c: focus?.c ?? 0 };
    if (r >= total - 3 && truncated && !loading) onLoadMore?.();
  }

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

  function recordEdit(c: number, text: string, wasNull: boolean) {
    const row = order[recordRow];
    const old = rows[row][c];
    if (wasNull && text === '') return;
    if (old !== null && String(old) === text) return;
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
        for (let c = g.c1; c <= g.c2; c++) {
          if (columns[c].kind !== 'number') continue;
          const v = row[c];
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
    <div class="record scroll-thin" tabindex="0" role="region" aria-label="Registro" onkeydown={recordKey}>
      <header class="rechead">
        <button class="btn sm icon ghost" aria-label="Registro anterior" disabled={recordRow === 0} onclick={() => moveRecord(-1)}><Icon name="chevron-left" size={14} /></button>
        <span>Registro <b>{total ? recordRow + 1 : 0}</b> de {total.toLocaleString('pt-BR')}{truncated ? '+' : ''}</span>
        <button class="btn sm icon ghost" aria-label="Próximo registro" disabled={recordRow >= total - 1} onclick={() => moveRecord(1)}><Icon name="chevron-right" size={14} /></button>
        {#if mark === 'new'}<span class="badge new">nova</span>{:else if mark === 'del'}<span class="badge del">será excluída</span>{/if}
        <span class="grow"></span>
        <button class="btn sm ghost" onclick={() => (recordView = false)}><Icon name="table" size={13} />Ver como grade</button>
      </header>
      <dl>
        {#each columns as c, ci (ci)}
          {@const v = row[ci]}
          <dt title={c.typeName}>
            <span class="rname">{c.name}</span>
            <span class="rtype">{showType(c.typeName)}</span>
          </dt>
          <dd class:edited={editedCells?.has(`${order[recordRow]}:${ci}`)}>
            {#if canEdit(recordRow, ci)}
              <textarea
                class="rval k-{c.kind}"
                class:null={v === null}
                rows={1}
                placeholder={v === null ? 'NULL' : ''}
                value={v === null ? '' : String(v)}
                spellcheck="false"
                onchange={(e) => recordEdit(ci, (e.target as HTMLTextAreaElement).value, v === null)}
              ></textarea>
            {:else}
              <div class="rval ro k-{c.kind}" class:null={v === null}>{v === null ? 'NULL' : String(v)}</div>
            {/if}
          </dd>
        {/each}
      </dl>
    </div>
  {:else}
    <div
      class="grid-scroll"
      bind:this={scroller}
      bind:clientHeight={viewH}
      onscroll={onScroll}
      onkeydown={onKey}
      tabindex="0"
      role="grid"
      aria-rowcount={total}
      aria-colcount={columns.length}
    >
      <div class="canvas" style:height="{HEAD_H + total * ROW_H}px" style:width="{fullW}px">
        <div class="head" style:grid-template-columns={templ} style:width="{fullW}px">
          <div class="hcell num" title="Selecionar tudo"></div>
          {#each columns as c, i (i)}
            <div class="hcell" class:sorted={sort?.col === i} role="columnheader" title="{c.name} · {c.typeName}{onSort ? ' · clique para ordenar no banco' : ''}">
              <button class="hbtn" onclick={() => toggleSort(i)} ondblclick={() => clickHeader(i)}>
                <span class="hname">{c.name}</span>
                <span class="htype">{showType(c.typeName)}</span>
                {#if sort?.col === i}<span class="arrow">{sort.dir === 1 ? '↑' : '↓'}</span>{/if}
              </button>
              <span class="resize" role="separator" aria-orientation="vertical" onpointerdown={(e) => startResize(e, i)} ondblclick={() => autoFit(i)}></span>
            </div>
          {/each}
        </div>
        <div class="rows" style:transform="translateY({HEAD_H + start * ROW_H}px)" style:width="{fullW}px">
          {#each { length: end - start } as _, k (start + k)}
            {@const r = start + k}
            {@const di = order[r]}
            {@const row = rows[di]}
            {@const mark = rowMarks[di]}
            <div class="row" class:alt={r % 2 === 1} class:new={mark === 'new'} class:del={mark === 'del'} style:grid-template-columns={templ} role="row">
              <button class="cell num" class:rowsel={range && r >= range.r1 && r <= range.r2} onclick={(e) => clickRow(e, r)} oncontextmenu={(e) => openMenu(e, r, 0)}>
                {#if mark === 'new'}<span class="plus">+</span>{:else}{r + 1}{/if}
              </button>
              {#each columns as c, ci (ci)}
                {@const v = row[ci]}
                <div
                  class="cell k-{c.kind}"
                  class:null={v === null}
                  class:t={v === true}
                  class:f={v === false}
                  class:sel={inRange(r, ci)}
                  class:edited={editedCells?.has(`${di}:${ci}`)}
                  class:dflt={defaults?.has(`${di}:${ci}`)}
                  class:focus={focus?.r === r && focus?.c === ci}
                  role="gridcell"
                  tabindex="-1"
                  onmousedown={(e) => clickCell(e, r, ci)}
                  oncontextmenu={(e) => openMenu(e, r, ci)}
                  ondblclick={() => (canEdit(r, ci) ? startEdit(r, ci) : (viewer = { r, c: ci }))}
                >
                  {defaults?.has(`${di}:${ci}`) ? 'padrão' : display(v, c.kind)}
                </div>
              {/each}
            </div>
          {/each}
        </div>
        {#if editing}
          <textarea
            class="celledit k-{columns[editing.c].kind}"
            bind:this={editor}
            bind:value={editing.text}
            style:left="{editLeft}px"
            style:top="{HEAD_H + editing.r * ROW_H}px"
            style:width="{Math.max(widths[editing.c], 160)}px"
            spellcheck="false"
            onkeydown={editorKey}
            onblur={commitEdit}
            aria-label="Editar {columns[editing.c].name}"
          ></textarea>
        {/if}
      </div>
    </div>
    {#if total === 0}
      <div class="empty over">{emptyText}</div>
    {/if}
    {#if viewer && viewerValue}
      <aside class="viewer">
        <header>
          <div>
            <strong>{viewerValue.col?.name}</strong>
            <span class="mono vt">{showType(viewerValue.col?.typeName ?? '')} · linha {viewer.r + 1}</span>
          </div>
          <div class="vbtns">
            <button class="btn sm" onclick={() => writeClipboard(viewerValue.isNull ? '' : viewerValue.text)}><Icon name="copy" size={14} />Copiar</button>
            <button class="btn sm icon ghost" aria-label="Fechar" onclick={() => (viewer = null)}><Icon name="close" size={14} /></button>
          </div>
        </header>
        <pre class:isnull={viewerValue.isNull}>{viewerValue.text}</pre>
      </aside>
    {/if}
  {/if}
  {#if copied}<div class="copied">{copied}</div>{/if}
</div>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .wrap {
    position: relative;
    height: 100%;
    display: flex;
    min-height: 0;
  }
  .grid-scroll {
    flex: 1;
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
  .row.alt {
    background: var(--row-alt);
  }
  .row:hover {
    background: var(--panel-3);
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
  .viewer {
    width: min(420px, 45%);
    border-left: 1px solid var(--line);
    background: var(--panel-2);
    display: flex;
    flex-direction: column;
  }
  .viewer header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
  }
  .viewer header div:first-child {
    display: flex;
    flex-direction: column;
  }
  .vt {
    font-size: 11px;
    color: var(--muted);
  }
  .vbtns {
    display: flex;
    gap: 4px;
  }
  .viewer pre {
    margin: 0;
    padding: 12px;
    flex: 1;
    overflow: auto;
    font: 12.5px/1.55 var(--mono);
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  .viewer pre.isnull {
    color: var(--faint);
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
