<script lang="ts">
  // Upper-case type names (INT8, VARCHAR) read better in lower case; mixed-case
  // ones (ClickHouse's UInt64, DateTime64(3, 'America/Sao_Paulo')) keep theirs.
  const showType = (t: string) => (t === t.toUpperCase() ? t.toLowerCase() : t);

  import type { Cell, ColumnInfo } from '../lib/types';
  import Icon from './Icon.svelte';

  let {
    columns,
    rows,
    truncated = false,
    loading = false,
    onLoadMore,
    emptyText = 'Nenhuma linha',
  }: {
    columns: ColumnInfo[];
    rows: Cell[][];
    truncated?: boolean;
    loading?: boolean;
    onLoadMore?: () => void;
    emptyText?: string;
  } = $props();

  const ROW_H = 26;
  const HEAD_H = 34;
  const OVERSCAN = 8;

  let scroller: HTMLDivElement | undefined = $state();
  let scrollTop = $state(0);
  let viewH = $state(400);
  let widths = $state<number[]>([]);
  let sort = $state<{ col: number; dir: 1 | -1 } | null>(null);
  let anchor = $state<{ r: number; c: number } | null>(null);
  let focus = $state<{ r: number; c: number } | null>(null);
  let viewer = $state<{ r: number; c: number } | null>(null);
  let copied = $state(false);

  // Reset view state when a new result arrives.
  let lastCols: ColumnInfo[] | null = null;
  $effect(() => {
    if (columns !== lastCols) {
      lastCols = columns;
      widths = columns.map((c, i) => measure(c, i));
      sort = null;
      anchor = focus = viewer = null;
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
    const mono = "12.5px 'Red Hat Mono', monospace";
    let max = Math.max(textWidth(c.name, "600 12.5px 'Red Hat Text', sans-serif"), Math.min(180, textWidth(showType(c.typeName), "10.5px 'Red Hat Mono', monospace"))) + 34;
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
      const na = Number(a), nb = Number(b);
      if (!isNaN(na) && !isNaN(nb)) return na - nb;
    }
    return String(a).localeCompare(String(b), 'pt-BR', { numeric: true });
  }

  const order = $derived.by(() => {
    const idx = rows.map((_, i) => i);
    if (!sort) return idx;
    const { col, dir } = sort;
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
    if (!sort || sort.col !== i) sort = { col: i, dir: 1 };
    else if (sort.dir === 1) sort = { col: i, dir: -1 };
    else sort = null;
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

  function rawText(v: Cell) {
    return v === null ? '' : String(v);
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
    try {
      await navigator.clipboard.writeText(text);
      copied = true;
      setTimeout(() => (copied = false), 1200);
    } catch {
      /* clipboard may be blocked */
    }
  }

  function ensureVisible(r: number) {
    if (!scroller) return;
    const top = r * ROW_H;
    const bottom = top + ROW_H + HEAD_H;
    if (top < scroller.scrollTop) scroller.scrollTop = top;
    else if (bottom > scroller.scrollTop + scroller.clientHeight) scroller.scrollTop = bottom - scroller.clientHeight;
  }

  function onKey(e: KeyboardEvent) {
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
      viewer = { ...focus };
      return;
    }
    if (e.key === 'Escape') {
      viewer = null;
      return;
    }
    const moves: Record<string, [number, number]> = { ArrowUp: [-1, 0], ArrowDown: [1, 0], ArrowLeft: [0, -1], ArrowRight: [0, 1], PageDown: [Math.floor(viewH / ROW_H), 0], PageUp: [-Math.floor(viewH / ROW_H), 0] };
    const m = moves[e.key];
    if (!m || !total) return;
    e.preventDefault();
    const cur = focus ?? { r: 0, c: 0 };
    const next = { r: Math.min(total - 1, Math.max(0, cur.r + m[0])), c: Math.min(columns.length - 1, Math.max(0, cur.c + m[1])) };
    if (!e.shiftKey) anchor = next;
    focus = next;
    ensureVisible(next.r);
    if (viewer) viewer = { ...next };
  }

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
</script>

<div class="wrap">
  {#if columns.length === 0}
    <div class="empty">{emptyText}</div>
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
            <div class="hcell" class:sorted={sort?.col === i} role="columnheader" title="{c.name} · {c.typeName}">
              <button class="hbtn" onclick={() => toggleSort(i)} ondblclick={() => clickHeader(i)}>
                <span class="hname">{c.name}</span>
                <span class="htype">{showType(c.typeName)}</span>
                {#if sort?.col === i}<span class="arrow">{sort.dir === 1 ? '↑' : '↓'}</span>{/if}
              </button>
              <span
                class="resize"
                role="separator"
                aria-orientation="vertical"
                onpointerdown={(e) => startResize(e, i)}
                ondblclick={() => autoFit(i)}
              ></span>
            </div>
          {/each}
        </div>
        <div class="rows" style:transform="translateY({HEAD_H + start * ROW_H}px)" style:width="{fullW}px">
          {#each { length: end - start } as _, k (start + k)}
            {@const r = start + k}
            {@const row = rows[order[r]]}
            <div class="row" class:alt={r % 2 === 1} style:grid-template-columns={templ} role="row">
              <button class="cell num" class:rowsel={range && r >= range.r1 && r <= range.r2} onclick={(e) => clickRow(e, r)}>{r + 1}</button>
              {#each columns as c, ci (ci)}
                {@const v = row[ci]}
                <div
                  class="cell k-{c.kind}"
                  class:null={v === null}
                  class:t={v === true}
                  class:f={v === false}
                  class:sel={inRange(r, ci)}
                  class:focus={focus?.r === r && focus?.c === ci}
                  role="gridcell"
                  tabindex="-1"
                  onmousedown={(e) => clickCell(e, r, ci)}
                  ondblclick={() => (viewer = { r, c: ci })}
                >
                  {display(v, c.kind)}
                </div>
              {/each}
            </div>
          {/each}
        </div>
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
            <button class="btn sm" onclick={() => navigator.clipboard?.writeText(viewerValue.isNull ? '' : viewerValue.text).catch(() => {})}><Icon name="copy" size={14} />Copiar</button>
            <button class="btn sm icon ghost" aria-label="Fechar" onclick={() => (viewer = null)}><Icon name="close" size={14} /></button>
          </div>
        </header>
        <pre class:isnull={viewerValue.isNull}>{viewerValue.text}</pre>
      </aside>
    {/if}
    {#if copied}<div class="copied">Copiado</div>{/if}
  {/if}
</div>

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
    font: 12.5px/1 var(--mono);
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
    height: 26px;
  }
  .row.alt {
    background: var(--row-alt);
  }
  .row:hover {
    background: var(--panel-3);
  }
  .cell {
    padding: 0 10px;
    line-height: 26px;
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
    line-height: 26px;
    color: var(--faint);
    background: var(--panel-2);
    border-right: 1px solid var(--line);
    font: 11px/26px var(--mono);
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
