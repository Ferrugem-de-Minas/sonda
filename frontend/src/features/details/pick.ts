import type { Cell, ColumnInfo } from '../../api/types';

/** The row and value selected in a grid, with what can be done to them there. */
export interface CellPick {
  columns: ColumnInfo[];
  values: Cell[];
  /** Position of the selected column in `columns`. */
  col: number;
  /** Position of the row in the loaded data. */
  at: number;
  /** Position of the row in the grid, from 0. */
  row: number;
  total: number;
  /** There are more rows than the loaded ones. */
  more: boolean;
  mark?: 'new' | 'del';
  /** Every loaded value of the column and the selected rows, for the map; empty for other columns. */
  column: Cell[];
  selected: number[];
  /** Column → what it references. */
  references: Record<number, string>;
  edited: (col: number) => boolean;
  /** A new row leaves this column to the database. */
  isDefault: (col: number) => boolean;
  canEdit: (col: number) => boolean;
  edit: (col: number, text: string) => void;
  setNull: (col: number) => void;
  follow?: (col: number) => void;
  /** Goes to another row. */
  move: (by: number) => void;
  /** Selects another column of this row. */
  choose: (col: number) => void;
  /** What the table adds: which row it is, what was there before and the SQL that saves it. */
  name?: string;
  before?: (col: number) => Cell;
  restore?: (col: number) => void;
  sql?: string | null;
  copy: (text: string, label?: string) => void;
}
