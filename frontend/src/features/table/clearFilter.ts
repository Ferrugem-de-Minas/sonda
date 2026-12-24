import { loader } from '../../state/loader.svelte';
import type { TableTab } from '../../state/types';
import type { RowEditor } from './rowEditor.svelte';

/** Shows every row again, in the order of the table. */
export function clearFilter(tab: TableTab, rows: RowEditor) {
  if (rows.blocks()) return;
  tab.where = '';
  tab.sort = [];
  tab.orderBy = '';
  void loader.reloadTableData(tab);
}
