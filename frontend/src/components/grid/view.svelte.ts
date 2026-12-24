/** How the person arranged a grid: columns shown, pinned and sorted, values kept, groups and colours. */
import { untrack } from 'svelte';
import type { Cell, ColumnInfo } from '../../api/types';
import { columnWidth, groupKey, groupRows, sortRows, tintOf, type Sort } from './cells';

export interface Shown {
  /** Columns and rows with the calculated ones, which come last. */
  columns: ColumnInfo[];
  rows: Cell[][];
  /** The columns that came from the database. */
  given: ColumnInfo[];
  /** The calculated columns, as text, to know when they change. */
  computed: string;
  marks: Record<number, 'new' | 'del'>;
  /** Sort done by the caller; without onSort the grid sorts what it holds. */
  sortState: Sort[];
  onSort?: (sort: Sort[]) => void;
  font: number;
}
/** What changed: other data, other rows on the screen, or only the place of the columns. */
export type Change = 'data' | 'computed' | 'rows' | 'columns';

export class GridView {
  /** Shown columns in display order, as indexes into `columns`; selection, focus and editing use display positions. */
  vis = $state<number[]>([]);
  widths = $state<number[]>([]);
  /** Display columns pinned at the left while scrolling sideways. */
  frozen = $state(0);
  private localSort = $state<Sort[]>([]);
  /** Values kept in each column when the grid filters by itself. */
  kept = $state<Record<number, Cell[]>>({});
  /** The column whose values colour the rows. */
  tint = $state<number | null>(null);
  /** Columns the side panel groups by, and the group the grid is narrowed to. */
  groupBy = $state<number[]>([]);
  groupPick = $state<string | null>(null);
  groupSum = $state<number | null>(null);

  constructor(
    private readonly shown: () => Shown,
    private readonly onChange: (what: Change) => void,
  ) {
    // Hidden, pinned and grouped columns stay while the same columns come back (a refresh, the next page, a rerun).
    let lastGiven: ColumnInfo[] | null = null;
    let lastSig = '';
    let lastComputed = '';
    $effect(() => {
      const { given, computed, columns } = this.shown();
      if (given === lastGiven && computed === lastComputed) return;
      const same = given === lastGiven;
      lastGiven = given;
      lastComputed = computed;
      untrack(() => {
        if (same) this.fitComputed();
        else {
          this.widths = columns.map((_, i) => this.measure(i));
          const sig = columns.map((c) => `${c.name}\u0001${c.typeName}`).join('\u0002');
          if (sig !== lastSig) this.reset();
          lastSig = sig;
        }
        this.onChange(same ? 'computed' : 'data');
      });
    });
  }

  private readonly columns = $derived.by(() => this.shown().columns);
  private readonly rows = $derived.by(() => this.shown().rows);
  private readonly givenCount = $derived.by(() => this.shown().given.length);

  /** The rows on the screen, as indexes into `rows`. */
  readonly order = $derived.by(() => {
    const { rows, marks } = this.shown();
    let idx = rows.map((_, i) => i);
    if (this.groupPick !== null && this.groupBy.length) idx = idx.filter((i) => groupKey(rows[i], this.groupBy) === this.groupPick || marks[i] === 'new');
    for (const [ci, values] of Object.entries(this.kept)) {
      const set = new Set(values);
      idx = idx.filter((i) => set.has(rows[i][Number(ci)]));
    }
    return sortRows(idx, rows, this.columns, this.localSort);
  });
  readonly sort = $derived.by(() => (this.shown().onSort ? [...this.shown().sortState, ...this.localSort] : this.localSort));
  readonly groups = $derived.by(() => groupRows(this.rows, this.groupBy, this.groupSum, (i) => this.shown().marks[i] === 'new'));
  /** The colour of a row, by the value of the chosen column. */
  readonly colorFor = $derived(this.tint !== null && this.columns[this.tint] ? tintOf(this.rows, this.tint, this.columns[this.tint].kind) : null);

  private measure(i: number) {
    return columnWidth(this.columns[i], i, this.rows, this.shown().font);
  }
  private reset() {
    this.vis = this.columns.map((_, i) => i);
    this.frozen = 0;
    this.groupBy = [];
    this.groupPick = null;
    this.groupSum = null;
    this.localSort = [];
    this.kept = {};
    this.tint = null;
  }
  /** Only the calculated columns changed: the rest of the view stays. */
  private fitComputed() {
    const had = this.widths.length;
    const there = (i: number) => i < this.columns.length;
    this.widths = this.columns.map((_, i) => (i < this.givenCount ? this.widths[i] : this.measure(i)));
    this.vis = [...this.vis.filter((i) => i < had && there(i)), ...this.columns.map((_, i) => i).slice(had)];
    this.groupBy = this.groupBy.filter(there);
    this.groupPick = null;
    if (this.groupSum !== null && !there(this.groupSum)) this.groupSum = null;
    this.localSort = this.localSort.filter((s) => there(s.col));
    this.kept = Object.fromEntries(Object.entries(this.kept).filter(([i]) => Number(i) < this.givenCount));
    if (this.tint !== null && !there(this.tint)) this.tint = null;
  }

  /** Ascending, descending, off; with Shift the other columns keep their order. */
  toggleSort(i: number, more = false) {
    const cur = this.sort.find((s) => s.col === i);
    const next: Sort[] = !cur ? [{ col: i, dir: 1 }] : cur.dir === 1 ? [{ col: i, dir: -1 }] : [];
    this.sortBy(!more ? next : cur ? this.sort.flatMap((s) => (s.col === i ? next : [s])) : [...this.sort, ...next]);
  }
  sortBy(next: Sort[]) {
    const { onSort, sortState } = this.shown();
    if (!onSort) {
      this.localSort = next;
      return;
    }
    // The database doesn't know the calculated columns: the grid sorts by those.
    const theirs = next.filter((s) => s.col < this.givenCount);
    this.localSort = next.filter((s) => s.col >= this.givenCount);
    if (JSON.stringify(theirs) !== JSON.stringify(sortState)) onSort(theirs);
  }

  /** Keeps only the rows with these values in a column; null keeps them all. */
  keep(ci: number, values: Cell[] | null) {
    const { [ci]: _, ...rest } = this.kept;
    this.kept = values ? { ...rest, [ci]: values } : rest;
    this.onChange('rows');
  }

  hide(ci: number) {
    if (this.vis.length <= 1) return;
    const d = this.vis.indexOf(ci);
    this.vis = this.vis.filter((x) => x !== ci);
    if (d >= 0 && d < this.frozen) this.frozen--;
    this.onChange('columns');
  }
  /** Back in its place among the shown ones. */
  show(ci: number) {
    const set = new Set([...this.vis, ci]);
    this.vis = this.columns.map((_, i) => i).filter((i) => set.has(i));
    if (this.frozen && this.vis.indexOf(ci) < this.frozen) this.frozen++;
    this.onChange('columns');
  }
  showAll() {
    this.vis = this.columns.map((_, i) => i);
    this.frozen = 0;
    this.onChange('columns');
  }
  /** Pins the columns up to this one, or lets them go. */
  pinTo(ci: number) {
    const d = this.vis.indexOf(ci);
    this.frozen = this.frozen === d + 1 ? 0 : d + 1;
  }
  autoFit(ci: number) {
    this.widths[ci] = this.measure(ci);
  }
  resize(e: PointerEvent, ci: number) {
    e.preventDefault();
    e.stopPropagation();
    const x0 = e.clientX;
    const w0 = this.widths[ci];
    const move = (ev: PointerEvent) => (this.widths[ci] = Math.max(48, w0 + ev.clientX - x0));
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  }

  toggleGroup(ci: number) {
    this.groupBy = this.groupBy.includes(ci) ? this.groupBy.filter((x) => x !== ci) : [...this.groupBy, ci];
    this.groupPick = null;
    this.onChange('columns');
  }
  pickGroup(key: string | null) {
    this.groupPick = this.groupPick === key ? null : key;
    this.onChange('rows');
  }
  ungroup() {
    this.groupBy = [];
    this.groupPick = null;
  }
}
