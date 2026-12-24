/** The menus of the grid: of a cell, of its row when it can be edited and of a column. */
import type { Cell, ColumnInfo } from '../../api/types';
import type { CopyFormat } from '../../lib/format';
import { tr } from '../../lib/i18n';
import type { FilterOp } from '../../lib/sql/filters';
import type { MenuItem } from '../ContextMenu.svelte';
import { short, viewOf } from './cells';
import type { GridView } from './view.svelte';

type Items = (MenuItem | '-')[];

export function cellMenu(c: {
  column: ColumnInfo;
  value: Cell;
  copy: () => void;
  copyAs: (format: CopyFormat) => void;
  inspectKey: string;
  inspect: () => void;
  recordView: boolean;
  toggleRecord: () => void;
  grouped: boolean;
  toggleGroup: () => void;
  filter?: (op: FilterOp) => void;
  /** What the value points to, when it is a foreign key. */
  references?: string;
  follow: () => void;
  more: Items;
}): Items {
  const { column: col, value: v, filter } = c;
  const items: Items = [
    { label: tr('Copiar', 'Copy'), icon: 'copy', hint: 'Ctrl+C', action: c.copy },
    { label: tr('Copiar como CSV', 'Copy as CSV'), action: () => c.copyAs('csv') },
    { label: tr('Copiar como JSON', 'Copy as JSON'), action: () => c.copyAs('json') },
    { label: tr('Copiar como SQL INSERT', 'Copy as SQL INSERT'), action: () => c.copyAs('sql') },
    { label: tr('Copiar como Markdown', 'Copy as Markdown'), action: () => c.copyAs('markdown') },
    '-',
    { label: viewOf(v, col).label, icon: viewOf(v, col).icon, hint: c.inspectKey, action: c.inspect },
    { label: c.recordView ? tr('Ver como grade', 'View as grid') : tr('Ver como registro', 'View as record'), icon: 'record', action: c.toggleRecord },
  ];
  items.push({ label: c.grouped ? tr(`Tirar ${col.name} do agrupamento`, `Remove ${col.name} from grouping`) : tr(`Agrupar por ${col.name}`, `Group by ${col.name}`), icon: 'group', action: c.toggleGroup });
  if (filter && col.kind !== 'binary') {
    items.push('-');
    if (v === null) {
      items.push({ label: tr(`Filtrar ${col.name} IS NULL`, `Filter ${col.name} IS NULL`), icon: 'filter', action: () => filter('null') });
      items.push({ label: tr(`Filtrar ${col.name} IS NOT NULL`, `Filter ${col.name} IS NOT NULL`), icon: 'filter', action: () => filter('notnull') });
    } else {
      items.push({ label: tr(`Filtrar ${col.name} = ${short(v)}`, `Filter ${col.name} = ${short(v)}`), icon: 'filter', action: () => filter('=') });
      items.push({ label: tr(`Filtrar ${col.name} <> ${short(v)}`, `Filter ${col.name} <> ${short(v)}`), icon: 'filter', action: () => filter('<>') });
    }
  }
  if (c.references && v !== null) {
    items.push({ label: tr(`Abrir ${c.references}`, `Open ${c.references}`), icon: 'link', action: c.follow });
  }
  if (c.more.length) items.push('-', ...c.more);
  return items;
}

export function editMenu(c: { rows: number; deleted: boolean; edit?: () => void; setNull: () => void; add?: () => void; duplicate?: () => void; remove?: () => void }): Items {
  const items: Items = [];
  if (c.edit) items.push({ label: tr('Editar célula', 'Edit cell'), icon: 'edit', hint: 'F2', action: c.edit });
  items.push({ label: tr('Definir como NULL', 'Set to NULL'), action: c.setNull });
  if (c.add) items.push({ label: tr('Nova linha', 'New row'), icon: 'plus', action: c.add });
  if (c.duplicate) items.push({ label: c.rows > 1 ? tr(`Duplicar ${c.rows} linhas`, `Duplicate ${c.rows} rows`) : tr('Duplicar linha', 'Duplicate row'), action: c.duplicate });
  if (c.remove)
    items.push({
      label: c.deleted ? (c.rows > 1 ? tr(`Restaurar ${c.rows} linhas`, `Restore ${c.rows} rows`) : tr('Restaurar linha', 'Restore row')) : c.rows > 1 ? tr(`Excluir ${c.rows} linhas`, `Delete ${c.rows} rows`) : tr('Excluir linha', 'Delete row'),
      icon: c.deleted ? 'undo' : 'trash',
      hint: 'Del',
      danger: !c.deleted,
      action: c.remove,
    });
  return items;
}

export function headMenu(c: {
  view: GridView;
  ci: number;
  columns: ColumnInfo[];
  /** For a calculated column. */
  formula?: { change: () => void; remove: () => void };
  newFormula?: () => void;
  pickValues: () => void;
  keepAll: () => void;
  choose: () => void;
}): Items {
  const { view, ci, columns } = c;
  const col = columns[ci];
  const d = view.vis.indexOf(ci);
  const items: Items = [
    ...(c.formula ? [{ label: tr('Mudar a fórmula…', 'Change the formula…'), icon: 'function', action: c.formula.change }, { label: tr('Tirar a coluna', 'Remove the column'), icon: 'trash', action: c.formula.remove }, '-' as const] : []),
    { label: tr('Ordenar crescente', 'Sort ascending'), action: () => view.sortBy([{ col: ci, dir: 1 }]) },
    { label: tr('Ordenar decrescente', 'Sort descending'), action: () => view.sortBy([{ col: ci, dir: -1 }]) },
    ...(view.sort.length && !view.sort.some((s) => s.col === ci) ? [{ label: tr('Desempatar por esta coluna', 'Then sort by this column'), hint: 'Shift+' + tr('clique', 'click'), action: () => view.toggleSort(ci, true) }] : []),
    ...(col.kind !== 'binary' ? ['-' as const, { label: tr('Filtrar por valores…', 'Filter by values…'), icon: 'filter', action: c.pickValues }] : []),
    ...(view.kept[ci] ? [{ label: tr('Tirar este filtro', 'Remove this filter'), icon: 'close', action: c.keepAll }] : []),
    { label: view.tint === ci ? tr('Tirar as cores', 'Remove the colours') : tr('Colorir linhas por valor', 'Colour rows by value'), icon: 'palette', action: () => (view.tint = view.tint === ci ? null : ci) },
    '-',
    { label: view.frozen === d + 1 ? tr('Soltar colunas fixas', 'Unpin columns') : d === 0 ? tr(`Fixar ${col.name} à esquerda`, `Pin ${col.name} to the left`) : tr(`Fixar até ${col.name}`, `Pin up to ${col.name}`), icon: 'pin', action: () => view.pinTo(ci) },
    { label: view.groupBy.includes(ci) ? tr('Tirar do agrupamento', 'Remove from grouping') : tr(`Agrupar por ${col.name}`, `Group by ${col.name}`), icon: 'group', action: () => view.toggleGroup(ci) },
    { label: tr('Ajustar largura', 'Fit width'), icon: 'fit', action: () => view.autoFit(ci) },
    '-',
    ...(view.vis.length > 1 ? [{ label: tr(`Ocultar ${col.name}`, `Hide ${col.name}`), icon: 'eye-off', action: () => view.hide(ci) }] : []),
    ...(c.newFormula ? [{ label: tr('Nova coluna calculada…', 'New calculated column…'), icon: 'function', action: c.newFormula }] : []),
    { label: tr('Escolher colunas…', 'Choose columns…'), icon: 'columns', action: c.choose },
  ];
  if (view.vis.length < columns.length) items.push({ label: tr(`Mostrar todas (${columns.length - view.vis.length} ocultas)`, `Show all (${columns.length - view.vis.length} hidden)`), icon: 'eye', action: () => view.showAll() });
  return items;
}
