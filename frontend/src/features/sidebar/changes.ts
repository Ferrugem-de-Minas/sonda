/** Changes asked in the tree: each one is confirmed with its SQL before it runs. */
import { rpc } from '../../api';
import { type ObjectInfo, type SavedConnection } from '../../api/types';
import { qualified } from '../../lib/dialects.svelte';
import { tr } from '../../lib/i18n';
import { dropSql, emptySql, renameSql } from '../../lib/sql/objectSql';
import { engineOf } from '../../lib/sql/serverSql';
import { moveSql, SPACES } from '../../lib/sql/spaces';
import { traits } from '../../lib/traits';
import { formatCount } from '../../lib/units';
import { catalog } from '../../state/catalog.svelte';
import { connections } from '../../state/connections.svelte';
import { journal } from '../../state/journal.svelte';
import { ui } from '../../state/ui.svelte';
import { workspace } from '../../state/workspace.svelte';
import { NOUN } from './objects';
import { tree } from './tree.svelte';

/** Runs one change from the tree in a session of its own, then reloads the schema. */
async function runChange(c: SavedConnection, schema: string, sql: string, done: string, gone?: string) {
  const session = `tree-${Date.now()}`;
  const at = Date.now();
  try {
    await connections.ensureConnected(c.id);
    const r = await rpc('query', { id: c.id, session, sql, mode: 'exact', limit: 1 });
    const rs = r.results[0];
    journal.remember({ sql, connId: c.id, at, ms: rs?.durationMs ?? 0, ok: !rs?.error });
    if (rs?.error) throw new Error(rs.error.message);
    if (gone) {
      for (const t of workspace.tabs.filter((t) => t.kind === 'table' && t.connId === c.id && t.schema === schema && t.name === gone)) workspace.closeTab(t.id);
      delete catalog.tableCache[`${c.id}|${schema}|${gone}`];
    }
    await catalog.loadObjects(c.id, schema, true);
    ui.notify(done, 'ok');
  } catch (e) {
    ui.notify(String((e as Error).message ?? e), 'error');
  } finally {
    void rpc('closeSession', { id: c.id, session }).catch(() => {});
  }
}

export async function dropObject(c: SavedConnection, schema: string, o: ObjectInfo) {
  let sql: string;
  try {
    const ddl = o.kind === 'trigger' ? (await catalog.tableDetails(c.id, schema, o.name)).ddl : null;
    sql = dropSql(c.driver, schema, o, ddl);
  } catch (e) {
    ui.notify(String((e as Error).message ?? e), 'error');
    return;
  }
  const tables = o.kind === 'table' || o.kind === 'partitioned';
  ui.confirm({
    title: tr(`Excluir ${o.name}?`, `Delete ${o.name}?`),
    body: tr(`${NOUN[o.kind][0].toUpperCase() + NOUN[o.kind].slice(1)} sai do banco${tables ? ' com todos os dados' : ''}. Não dá para desfazer.${traits(c.driver).guardsDependents ? ' Se outros objetos dependerem disso, o banco recusa.' : ''}`, `${NOUN[o.kind][0].toUpperCase() + NOUN[o.kind].slice(1)} is removed from the database${tables ? ' with all its data' : ''}. This can't be undone.${traits(c.driver).guardsDependents ? ' If other objects depend on it, the database refuses.' : ''}`),
    sql,
    input: tables ? ui.typeToConfirm(c.id, [o.name]) : undefined,
    buttons: [{ label: tr('Excluir', 'Delete'), tone: 'danger', action: () => runChange(c, schema, sql, tr(`${o.name} saiu do banco.`, `${o.name} was deleted.`), o.name) }],
  });
}

/** The tablespaces come up in the same place as the menu. */
export async function moveObject(at: { x: number; y: number }, c: SavedConnection, schema: string, o: ObjectInfo) {
  const engine = engineOf(c);
  try {
    const { results } = await rpc('query', { id: c.id, session: `spaces:${c.id}`, sql: SPACES[engine], mode: 'exact', schema: null, limit: 500 });
    if (results[0]?.error) throw new Error(results[0].error.message);
    const names = (results[0]?.rows ?? []).map((r) => String(r[0])).filter((n) => n !== 'pg_global');
    const items = names.map((name) => ({
      label: name,
      icon: 'folder',
      action: () => {
        const sql = moveSql(engine, qualified(schema, o.name, c.driver), name, c.driver);
        ui.confirm({
          title: tr(`Mover ${o.name} para ${name}?`, `Move ${o.name} to ${name}?`),
          body: tr('A tabela fica travada enquanto é copiada.', 'The table is locked while it is copied.'),
          sql,
          buttons: [{ label: tr('Mover', 'Move'), tone: 'primary', action: () => runChange(c, schema, sql, tr(`${o.name} agora está em ${name}.`, `${o.name} is now in ${name}.`)) }],
        });
      },
    }));
    if (items.length) tree.open(at, items);
  } catch (e) {
    ui.notify(String((e as Error).message ?? e), 'error');
  }
}

export function truncateObject(c: SavedConnection, schema: string, o: ObjectInfo) {
  const sql = emptySql(c.driver, schema, o);
  const n = o.rowEstimate ? tr(` (cerca de ${formatCount(o.rowEstimate)})`, ` (about ${formatCount(o.rowEstimate)})`) : '';
  ui.confirm({
    title: tr(`Esvaziar ${o.name}?`, `Empty ${o.name}?`),
    body: tr(`Todas as linhas${n} são apagadas e a estrutura fica. Não dá para desfazer.`, `All rows${n} are deleted and the structure stays. This can't be undone.`),
    sql,
    input: ui.typeToConfirm(c.id, [o.name]),
    buttons: [{ label: tr('Esvaziar', 'Empty'), tone: 'danger', action: () => runChange(c, schema, sql, tr(`${o.name} foi esvaziada.`, `${o.name} was emptied.`)) }],
  });
}

export function renameObject(c: SavedConnection, schema: string, o: ObjectInfo) {
  ui.confirm({
    title: tr(`Renomear ${o.name}`, `Rename ${o.name}`),
    body: tr('Consultas, views e programas que usam o nome antigo deixam de funcionar.', 'Queries, views and programs that use the old name stop working.'),
    input: { label: tr('Novo nome', 'New name'), value: o.name },
    buttons: [
      {
        label: tr('Renomear', 'Rename'),
        tone: 'primary',
        action: (to) => {
          to = to.trim();
          if (!to || to === o.name) return;
          return runChange(c, schema, renameSql(c.driver, schema, o, to, c.jdbc?.driver), tr(`${o.name} agora se chama ${to}.`, `${o.name} is now called ${to}.`), o.name);
        },
      },
    ],
  });
}
