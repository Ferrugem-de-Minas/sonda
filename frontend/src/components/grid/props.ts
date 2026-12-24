/** What a grid shows and what can be done in it. What isn't given is not offered. */
import type { Cell, ColumnInfo } from '../../api/types';
import type { ComputedColumn } from '../../lib/formula';
import type { SelectionStats } from '../../lib/format';
import type { FilterOp } from '../../lib/sql/filters';
import type { MenuItem } from '../ContextMenu.svelte';
import type { Sort, ValueCount } from './cells';

export interface GridProps {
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
}
