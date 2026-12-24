/** What can be done with an object of the tree and with its schema. */
import { type ObjectInfo, type SavedConnection } from '../../api/types';
import { type MenuItem } from '../../components/ContextMenu.svelte';
import { qualified } from '../../lib/dialects.svelte';
import { tr } from '../../lib/i18n';
import { codeToEdit } from '../../lib/sql/editCode';
import { tools } from '../../lib/sql/maintenance';
import { placeOf, recipes } from '../../lib/sql/newObject';
import { canDrop, canRename, editableCode } from '../../lib/sql/objectSql';
import { engineOf } from '../../lib/sql/serverSql';
import { canMove } from '../../lib/sql/spaces';
import { changeSql, firstRowsSql } from '../../lib/sql/statements';
import { traits } from '../../lib/traits';
import { catalog } from '../../state/catalog.svelte';
import { extensions } from '../../state/extensions.svelte';
import { library } from '../../state/library.svelte';
import { prefs } from '../../state/prefs.svelte';
import { runner } from '../../state/runner.svelte';
import { ui } from '../../state/ui.svelte';
import { workspace } from '../../state/workspace.svelte';
import { dropObject, moveObject, renameObject, truncateObject } from './changes';
import { hasColumns, idOf } from './objects';
import { tree } from './tree.svelte';

const at = (e: MouseEvent) => ({ x: e.clientX, y: e.clientY });

async function openDdl(c: SavedConnection, schema: string, name: string) {
  const d = await details(c, schema, name);
  if (d) workspace.newSqlTab(c.id, (d.ddl ?? tr('-- Sem DDL disponível para este objeto.', '-- No DDL available for this object.')).trim() + '\n', schema);
}
async function openChange(c: SavedConnection, schema: string, name: string, kind: 'insert' | 'update' | 'delete') {
  const d = await details(c, schema, name);
  if (d) workspace.newSqlTab(c.id, changeSql(c.driver, schema, name, d.columns, kind) + '\n', schema);
}
async function details(c: SavedConnection, schema: string, name: string) {
  const d = await catalog.tableDetails(c.id, schema, name).catch(() => null);
  if (!d) ui.notify(tr('Não consegui ler as colunas dessa tabela.', "Couldn't read this table's columns."), 'error');
  return d;
}

export function objectMenu(e: MouseEvent, c: SavedConnection, schema: string, o: ObjectInfo) {
  tree.picked = idOf(c.id, schema, o.kind, o.name);
  e.preventDefault();
  const q = qualified(schema, o.name, c.driver);
  const items: (MenuItem | '-')[] = [];
  if (hasColumns(o.kind)) {
    items.push({ label: tr('Abrir dados', 'Open data'), icon: 'table', action: () => workspace.openTable(c.id, schema, o.name, o.kind) });
    items.push({ label: tr('Gerar SELECT', 'Generate SELECT'), icon: 'sql', action: async () => {
      const d = await catalog.tableDetails(c.id, schema, o.name).catch(() => null);
      workspace.newSqlTab(c.id, firstRowsSql(c.driver, schema, o.name, d?.columns), schema);
    } });
    items.push({ label: tr('Contar linhas', 'Count rows'), icon: 'sql', action: () => {
      const t = workspace.newSqlTab(c.id, `SELECT count(*) FROM ${q};`, schema);
      if (t) void runner.run(t, 'all', 0);
    } });
    items.push('-');
    const writable = ['table', 'partitioned', 'foreign'].includes(o.kind);
    if (writable) {
      items.push({ label: tr('Gerar INSERT', 'Generate INSERT'), icon: 'snippet', action: () => openChange(c, schema, o.name, 'insert') });
      items.push({ label: tr('Gerar UPDATE', 'Generate UPDATE'), icon: 'snippet', action: () => openChange(c, schema, o.name, 'update') });
      items.push({ label: tr('Gerar DELETE', 'Generate DELETE'), icon: 'snippet', action: () => openChange(c, schema, o.name, 'delete') });
    }
    items.push({ label: tr('Abrir DDL no editor', 'Open DDL in editor'), icon: 'braces', action: () => openDdl(c, schema, o.name) });
    if (writable && (o.kind !== 'partitioned' || traits(c.driver).emptiesPartitioned)) {
      items.push({ label: c.readOnly ? tr('Ver estrutura', 'View structure') : tr('Editar estrutura…', 'Edit structure…'), icon: 'edit', action: () => workspace.openDesign(c.id, schema, o.name) });
    }
    if (!writable && !c.readOnly && editableCode(c.driver, o.kind)) items.push({ label: tr('Editar código', 'Edit code'), icon: 'edit', action: () => editRoutine(c, schema, o) });
    items.push('-');
    if (writable && !c.readOnly && o.kind !== 'foreign')
      items.push({ label: tr('Importar CSV, JSON ou Excel…', 'Import CSV, JSON or Excel…'), icon: 'download', action: () => (ui.dialog = { kind: 'import', connId: c.id, schema, table: o.name }) });
    items.push({ label: tr('Copiar para outra conexão…', 'Copy to another connection…'), icon: 'copy', action: () => (ui.dialog = { kind: 'copy', connId: c.id, schema, tables: [o.name] }) });
    if (o.kind === 'table' || o.kind === 'partitioned') {
      items.push({ label: tr('Comparar dados com…', 'Compare data with…'), icon: 'compare', action: () => workspace.openCompare(c.id, schema, o.name) });
      if (traits(c.driver).editsRows) items.push({ label: tr('Gerar dados de teste…', 'Generate test data…'), icon: 'dice', action: () => (ui.dialog = { kind: 'mock', connId: c.id, schema, table: o.name }) });
      if (traits(c.driver).rowSecurity) items.push({ label: tr('Segurança por linha…', 'Row security…'), icon: 'lock', action: () => (ui.dialog = { kind: 'rowSecurity', connId: c.id, schema, table: o.name }) });
      if (!c.readOnly && recipes(placeOf(c, schema)).some((r) => r.kind === 'trigger')) items.push({ label: tr('Novo trigger…', 'New trigger…'), icon: 'trigger', action: () => (ui.dialog = { kind: 'newObject', connId: c.id, schema, what: 'trigger', values: { table: o.name } }) });
      if (tools(c.driver, schema, o.name).length) items.push({ label: tr('Manutenção…', 'Maintenance…'), icon: 'wrench', action: () => (ui.dialog = { kind: 'maintenance', connId: c.id, schema, tables: [o.name] }) });
    }
    const extra = extensions.menu('table', c.id, () => ({ schema, table: o.name }));
    if (extra.length) items.push('-', ...extra);
  } else {
    items.push({ label: tr('Ver definição', 'View definition'), icon: 'braces', action: () => workspace.openTable(c.id, schema, o.name, o.kind) });
    if (editableCode(c.driver, o.kind) && !c.readOnly) {
      items.push({ label: tr('Editar código', 'Edit code'), icon: 'edit', action: () => editRoutine(c, schema, o) });
      if (traits(c.driver).debugger && o.kind !== 'trigger') items.push({ label: tr('Depurar…', 'Debug…'), icon: 'bug', action: () => workspace.openDebug(c.id, schema, o.name) });
    }
  }
  items.push('-');
  items.push({ label: library.isFavorite(c.id, schema, o.name) ? tr('Soltar do alto', 'Unpin from the top') : tr('Fixar no alto', 'Pin to the top'), icon: 'pin', action: () => library.toggleFavorite(c.id, schema, o.name, o.kind) });
  items.push({ label: tr('Copiar nome', 'Copy name'), icon: 'copy', action: () => navigator.clipboard?.writeText(q).catch(() => {}) });
  if (o.kind === 'matview' && traits(c.driver).refreshesViews)
    items.push({ label: tr('Atualizar view materializada', 'Refresh materialized view'), icon: 'refresh', action: () => workspace.newSqlTab(c.id, `REFRESH MATERIALIZED VIEW ${q};`, schema) });
  if (!c.readOnly && canDrop(c.driver, o.kind)) {
    items.push('-');
    if (canRename(c.driver, o.kind, c.jdbc?.driver)) items.push({ label: tr('Renomear…', 'Rename…'), icon: 'edit', action: () => renameObject(c, schema, o) });
    if (o.kind === 'table' && canMove(engineOf(c))) items.push({ label: tr('Mover para tablespace…', 'Move to tablespace…'), icon: 'folder', action: () => void moveObject(at(e), c, schema, o) });
    if (o.kind === 'table' || o.kind === 'partitioned') items.push({ label: tr('Esvaziar…', 'Empty…'), icon: 'undo', danger: true, action: () => truncateObject(c, schema, o) });
    items.push({ label: tr('Excluir…', 'Delete…'), icon: 'trash', danger: true, action: () => dropObject(c, schema, o) });
  }
  tree.open(at(e), items);
}

/** Opens a routine's source ready to run again: what saving it means in each database. */
async function editRoutine(c: SavedConnection, schema: string, o: ObjectInfo) {
  let d;
  try {
    d = await catalog.tableDetails(c.id, schema, o.name, true);
  } catch (e) {
    ui.notify(String((e as Error).message ?? e), 'error');
    return;
  }
  const ddl = (d.ddl ?? '').trim();
  if (!ddl || ddl.startsWith('--')) {
    ui.notify(ddl.replace(/^--\s*/gm, '') || tr('O servidor não mostrou o código deste objeto.', "The server didn't show this object's code."), 'error');
    return;
  }
  let sql: string;
  try {
    sql = codeToEdit(c.driver, schema, o, ddl, { run: prefs.keys('run'), script: prefs.keys('run_script') });
  } catch (e) {
    ui.notify(String((e as Error).message ?? e), 'error');
    return;
  }
  workspace.newSqlTab(c.id, sql, schema);
}

export function schemaMenu(e: MouseEvent, c: SavedConnection, schema: string) {
  e.preventDefault();
  tree.open(at(e), [
      { label: tr('Novo editor SQL neste esquema', 'New SQL editor in this schema'), icon: 'sql', action: () => workspace.newSqlTab(c.id, '', schema) },
      { label: tr('Buscar texto nas tabelas…', 'Search text in the tables…'), icon: 'search', action: () => workspace.openSearch(c.id, schema, 'data') },
      { label: tr('Diagrama de tabelas', 'Table diagram'), icon: 'diagram', action: () => workspace.openDiagram(c.id, schema) },
      ...(c.readOnly ? [] : [{ label: tr('Nova tabela…', 'New table…'), icon: 'table', action: () => workspace.openDesign(c.id, schema, null) }]),
      ...(!c.readOnly && recipes(placeOf(c, schema)).length ? [{ label: tr('Criar outro objeto…', 'Create another object…'), icon: 'plus', action: () => (ui.dialog = { kind: 'newObject', connId: c.id, schema }) }] : []),
      ...(c.readOnly ? [] : [{ label: tr('Importar arquivo para nova tabela…', 'Import file into a new table…'), icon: 'download', action: () => (ui.dialog = { kind: 'import', connId: c.id, schema, table: null }) }]),
      { label: tr('Copiar tabelas…', 'Copy tables…'), icon: 'copy', action: () => (ui.dialog = { kind: 'copy', connId: c.id, schema, tables: [] }) },
      { label: tr('Comparar com outro esquema…', 'Compare with another schema…'), icon: 'compare', action: () => workspace.openCompare(c.id, schema) },
      { label: tr('Montar consulta', 'Build a query'), icon: 'group', action: () => workspace.openBuilder(c.id, schema) },
      ...(tools(c.driver, schema, null).length && !c.readOnly ? [{ label: tr('Manutenção…', 'Maintenance…'), icon: 'wrench', action: () => (ui.dialog = { kind: 'maintenance', connId: c.id, schema, tables: [] }) }] : []),
      { label: tr('Fazer backup…', 'Back up…'), icon: 'save', action: () => workspace.openAdmin(c.id, 'backup', schema) },
      { label: tr('Atualizar', 'Refresh'), icon: 'refresh', action: () => catalog.loadObjects(c.id, schema, true) },
      { label: tr('Copiar nome', 'Copy name'), icon: 'copy', action: () => navigator.clipboard?.writeText(schema).catch(() => {}) },
  ]);
}
