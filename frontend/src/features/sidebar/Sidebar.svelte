<script lang="ts">
  import { canDrop, canRename, dropSql, editableCode, emptySql, renameSql } from './objectSql';
  import { codeToEdit } from './editCode';
  import { connectionRows } from './connectionTree';
  import { tools } from '../admin/maintenance';
  import { placeOf, recipes } from '../objects/newObject';
  import { engineOf, hasAccounts, hasSessions } from '../admin/serverSql';
  import { colorOf } from '../connections/databases';
  import { isJoined, queryTogether } from '../connections/together';
  import { environmentOf } from '../connections/environments';
  import { tr } from '../../lib/i18n';
  import { app, formatCount, quoteIdent } from '../../state/app.svelte';
  import { badge, qualified, selectFirst } from '../../lib/dialects.svelte';
  import { rpc } from '../../api';
  import type { ObjectInfo, SavedConnection } from '../../api/types';
  import type { Favorite } from '../../api/generated/Favorite';
  import type { DbUser } from '../../api/generated/DbUser';
  import Icon from '../../components/Icon.svelte';
  import ContextMenu, { type MenuItem } from '../../components/ContextMenu.svelte';
  import { extensions } from '../../state/extensions.svelte';
  import { canMove, moveSql, SPACES } from '../admin/spaces';
  import ScriptsPanel from './ScriptsPanel.svelte';

  const GROUPS: { kinds: string[]; label: string; icon: string }[] = [
    { kinds: ['table', 'partitioned'], label: tr('Tabelas', 'Tables'), icon: 'table' },
    { kinds: ['view'], label: 'Views', icon: 'view' },
    { kinds: ['matview'], label: tr('Views materializadas', 'Materialized views'), icon: 'matview' },
    { kinds: ['dictionary'], label: tr('Dicionários', 'Dictionaries'), icon: 'dictionary' },
    { kinds: ['foreign'], label: tr('Tabelas estrangeiras', 'Foreign tables'), icon: 'foreign' },
    { kinds: ['function'], label: tr('Funções', 'Functions'), icon: 'function' },
    { kinds: ['procedure'], label: tr('Procedimentos', 'Procedures'), icon: 'procedure' },
    { kinds: ['package'], label: tr('Pacotes', 'Packages'), icon: 'package' },
    { kinds: ['sequence'], label: tr('Sequências', 'Sequences'), icon: 'sequence' },
    { kinds: ['trigger'], label: 'Triggers', icon: 'trigger' },
    { kinds: ['synonym'], label: tr('Sinônimos', 'Synonyms'), icon: 'link' },
    { kinds: ['type'], label: tr('Tipos', 'Types'), icon: 'braces' },
    { kinds: ['event'], label: tr('Eventos agendados', 'Scheduled events'), icon: 'event' },
    { kinds: ['extension'], label: tr('Extensões', 'Extensions'), icon: 'extension' },
    { kinds: ['system'], label: tr('Tabelas do sistema', 'System tables'), icon: 'table' },
  ];

  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);

  const filter = $derived(app.filter.trim().toLowerCase());

  function toggle(key: string, open?: boolean) {
    app.expanded[key] = open ?? !app.expanded[key];
  }

  // Connections picked with Ctrl, to be queried together.
  let chosen = $state<string[]>([]);
  const chosenOnes = $derived(chosen.flatMap((id) => app.conn(id) ?? []));
  function choose(c: SavedConnection) {
    if (isJoined(c)) return app.notify(tr(`${c.name} já junta bancos; escolha as conexões de cada um.`, `${c.name} already joins databases; pick the connection of each one.`), 'info');
    // As in a file manager, the one that was already selected counts.
    const active = app.mine.find((x) => x.id === app.activeConnId);
    if (!chosen.length && active && active.id !== c.id && !isJoined(active)) chosen = [active.id];
    chosen = chosen.includes(c.id) ? chosen.filter((x) => x !== c.id) : [...chosen, c.id];
  }
  function together() {
    const list = chosenOnes;
    chosen = [];
    void queryTogether(list);
  }
  function dragTable(e: DragEvent, connId: string, schema: string, name: string) {
    app.draggedTable = { connId, schema, name };
    e.dataTransfer?.setData('text/plain', name);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'copy';
  }

  async function clickConnection(c: SavedConnection, e?: MouseEvent) {
    if (e?.ctrlKey || e?.metaKey) return choose(c);
    chosen = [];
    const key = `c:${c.id}`;
    app.activeConnId = c.id;
    if (!app.servers[c.id]) {
      if (app.needsPassword(c.id)) app.dialog = { kind: 'password', connId: c.id };
      else await app.connect(c.id);
      return;
    }
    toggle(key);
  }

  function clickSchema(connId: string, schema: string) {
    const key = `s:${connId}|${schema}`;
    toggle(key);
    if (app.expanded[key]) void app.loadObjects(connId, schema);
  }

  /** The object marked in the tree: the last one clicked, or the one of the open tab. */
  let picked = $state('');
  const idOf = (connId: string, schema: string, kind: string, name: string) => JSON.stringify([connId, schema, kind, name]);
  const openTab = $derived(app.activeTab?.kind === 'table' ? idOf(app.activeTab.connId, app.activeTab.schema, app.activeTab.objKind, app.activeTab.name) : '');
  $effect(() => {
    if (openTab) picked = openTab;
  });

  function clickObject(connId: string, schema: string, o: ObjectInfo) {
    picked = idOf(connId, schema, o.kind, o.name);
    const key = `o:${connId}|${schema}|${o.kind}|${o.name}`;
    toggle(key);
    if (app.expanded[key] && hasColumns(o.kind)) void app.tableDetails(connId, schema, o.name).catch(() => {});
  }

  // Accounts of the server, read when their node opens.
  let accounts = $state<Record<string, DbUser[] | 'loading' | { error: string }>>({});
  async function loadAccounts(connId: string, force = false) {
    if (!force && Array.isArray(accounts[connId])) return;
    accounts[connId] = 'loading';
    try {
      const list = await rpc('users', { id: connId });
      accounts[connId] = list.users;
    } catch (e) {
      accounts[connId] = { error: String((e as Error).message ?? e) };
    }
  }
  function toggleAccounts(connId: string) {
    const key = `a:${connId}`;
    toggle(key);
    if (app.expanded[key]) void loadAccounts(connId);
  }
  const accountKey = (u: DbUser) => (u.host ? `${u.name}@${u.host}` : u.name);

  const hasColumns = (k: string) => ['table', 'partitioned', 'view', 'matview', 'foreign', 'system', 'dictionary'].includes(k);
  /** Objects whose detail is a description (when it fires, a version), not an argument list. */
  const isNote = (k: string) => ['trigger', 'event', 'extension'].includes(k);

  function objectsOf(connId: string, schema: string) {
    const v = app.objects[`${connId}|${schema}`];
    return Array.isArray(v) ? v : null;
  }

  function visible(list: ObjectInfo[], kinds: string[]) {
    return list.filter((o) => kinds.includes(o.kind) && (!filter || o.name.toLowerCase().includes(filter)));
  }

  function selectSql(c: SavedConnection, schema: string, name: string) {
    const d = app.tableCache[`${c.id}|${schema}|${name}`];
    const cols = d?.columns.length ? d.columns.map((x) => quoteIdent(x.name, c.driver)).join(', ') : '*';
    const q = qualified(schema, name, c.driver);
    return selectFirst(cols, q, 100, c.driver) + ';';
  }

  // A column becomes a :name variable when it can be one, so running the
  // generated statement asks for the values.
  const param = (col: string) => (/^[A-Za-z_][A-Za-z0-9_]*$/.test(col) ? `:${col}` : '?');

  async function generate(c: SavedConnection, schema: string, name: string, kind: 'insert' | 'update' | 'delete' | 'ddl') {
    const d = await app.tableDetails(c.id, schema, name).catch(() => null);
    if (!d) return app.notify(tr('Não consegui ler as colunas dessa tabela.', "Couldn't read this table's columns."), 'error');
    if (kind === 'ddl') {
      app.newSqlTab(c.id, (d.ddl ?? tr('-- Sem DDL disponível para este objeto.', '-- No DDL available for this object.')).trim() + '\n', schema);
      return;
    }
    const qi = (n: string) => quoteIdent(n, c.driver);
    const q = qualified(schema, name, c.driver);
    const keys = d.columns.filter((x) => x.primaryKey).map((x) => x.name);
    const where = keys.length ? keys.map((k) => `${qi(k)} = ${param(k)}`).join('\n  AND ') : tr('/* condição */', '/* condition */');
    let sql: string;
    if (kind === 'insert') {
      const cols = d.columns.filter((x) => !(x.default && /nextval|identity|auto_increment/i.test(x.default)) && !(x.extra && /identity|auto_increment|generated/i.test(x.extra)));
      sql = `INSERT INTO ${q}\n  (${cols.map((x) => qi(x.name)).join(', ')})\nVALUES\n  (${cols.map((x) => param(x.name)).join(', ')});`;
    } else if (kind === 'update') {
      const set = d.columns.filter((x) => !keys.includes(x.name));
      if (c.driver === 'clickhouse') sql = `ALTER TABLE ${q}\nUPDATE ${set.map((x) => `${qi(x.name)} = ${param(x.name)}`).join(',\n  ')}\nWHERE ${where};`;
      else sql = `UPDATE ${q}\nSET ${set.map((x) => `${qi(x.name)} = ${param(x.name)}`).join(',\n    ')}\nWHERE ${where};`;
    } else {
      sql = c.driver === 'clickhouse' ? `ALTER TABLE ${q}\nDELETE WHERE ${where};` : `DELETE FROM ${q}\nWHERE ${where};`;
    }
    app.newSqlTab(c.id, sql + '\n', schema);
  }

  /** Runs one change from the tree in a session of its own, then reloads the schema. */
  async function runChange(c: SavedConnection, schema: string, sql: string, done: string, gone?: string) {
    const session = `tree-${Date.now()}`;
    const at = Date.now();
    try {
      await app.ensureConnected(c.id);
      const r = await rpc('query', { id: c.id, session, sql, mode: 'exact', limit: 1 });
      const rs = r.results[0];
      app.remember({ sql, connId: c.id, at, ms: rs?.durationMs ?? 0, ok: !rs?.error });
      if (rs?.error) throw new Error(rs.error.message);
      if (gone) {
        for (const t of app.tabs.filter((t) => t.kind === 'table' && t.connId === c.id && t.schema === schema && t.name === gone)) app.closeTab(t.id);
        delete app.tableCache[`${c.id}|${schema}|${gone}`];
      }
      await app.loadObjects(c.id, schema, true);
      app.notify(done, 'ok');
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    } finally {
      void rpc('closeSession', { id: c.id, session }).catch(() => {});
    }
  }

  const NOUN: Record<string, string> = { table: tr('a tabela', 'the table'), partitioned: tr('a tabela', 'the table'), view: tr('a view', 'the view'), matview: tr('a view materializada', 'the materialized view'), dictionary: tr('o dicionário', 'the dictionary'), foreign: tr('a tabela estrangeira', 'the foreign table'),
    function: tr('a função', 'the function'), procedure: tr('o procedimento', 'the procedure'), sequence: tr('a sequência', 'the sequence'), trigger: tr('o trigger', 'the trigger'), package: tr('o pacote', 'the package'), synonym: tr('o sinônimo', 'the synonym'), type: tr('o tipo', 'the type'), event: tr('o evento', 'the event'), extension: tr('a extensão', 'the extension'),
  };

  async function dropObject(c: SavedConnection, schema: string, o: ObjectInfo) {
    let sql: string;
    try {
      const ddl = o.kind === 'trigger' ? (await app.tableDetails(c.id, schema, o.name)).ddl : null;
      sql = dropSql(c.driver, schema, o, ddl);
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
      return;
    }
    const tables = o.kind === 'table' || o.kind === 'partitioned';
    app.confirm({
      title: tr(`Excluir ${o.name}?`, `Delete ${o.name}?`),
      body: tr(`${NOUN[o.kind][0].toUpperCase() + NOUN[o.kind].slice(1)} sai do banco${tables ? ' com todos os dados' : ''}. Não dá para desfazer.${c.driver === 'postgres' ? ' Se outros objetos dependerem disso, o banco recusa.' : ''}`, `${NOUN[o.kind][0].toUpperCase() + NOUN[o.kind].slice(1)} is removed from the database${tables ? ' with all its data' : ''}. This can't be undone.${c.driver === 'postgres' ? ' If other objects depend on it, the database refuses.' : ''}`),
      sql,
      input: tables ? app.typeToConfirm(c.id, [o.name]) : undefined,
      buttons: [{ label: tr('Excluir', 'Delete'), tone: 'danger', action: () => runChange(c, schema, sql, tr(`${o.name} saiu do banco.`, `${o.name} was deleted.`), o.name) }],
    });
  }

  /** The tablespaces come up in the same place as the menu. */
  async function moveObject(at: { x: number; y: number }, c: SavedConnection, schema: string, o: ObjectInfo) {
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
          app.confirm({
            title: tr(`Mover ${o.name} para ${name}?`, `Move ${o.name} to ${name}?`),
            body: tr('A tabela fica travada enquanto é copiada.', 'The table is locked while it is copied.'),
            sql,
            buttons: [{ label: tr('Mover', 'Move'), tone: 'primary', action: () => runChange(c, schema, sql, tr(`${o.name} agora está em ${name}.`, `${o.name} is now in ${name}.`)) }],
          });
        },
      }));
      if (items.length) menu = { ...at, items };
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    }
  }

  function truncateObject(c: SavedConnection, schema: string, o: ObjectInfo) {
    const sql = emptySql(c.driver, schema, o);
    const n = o.rowEstimate ? tr(` (cerca de ${formatCount(o.rowEstimate)})`, ` (about ${formatCount(o.rowEstimate)})`) : '';
    app.confirm({
      title: tr(`Esvaziar ${o.name}?`, `Empty ${o.name}?`),
      body: tr(`Todas as linhas${n} são apagadas e a estrutura fica. Não dá para desfazer.`, `All rows${n} are deleted and the structure stays. This can't be undone.`),
      sql,
      input: app.typeToConfirm(c.id, [o.name]),
      buttons: [{ label: tr('Esvaziar', 'Empty'), tone: 'danger', action: () => runChange(c, schema, sql, tr(`${o.name} foi esvaziada.`, `${o.name} was emptied.`)) }],
    });
  }

  function renameObject(c: SavedConnection, schema: string, o: ObjectInfo) {
    app.confirm({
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

  function connMenu(e: MouseEvent, c: SavedConnection) {
    e.preventDefault();
    const on = !!app.servers[c.id];
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: tr('Novo editor SQL', 'New SQL editor'), icon: 'sql', hint: app.keys('new_editor'), action: () => app.newSqlTab(c.id) },
        ...(on ? [{ label: tr('Buscar no banco…', 'Search the database…'), icon: 'search', hint: app.keys('search'), action: () => app.openSearch(c.id) }] : []),
        on ? { label: tr('Desconectar', 'Disconnect'), icon: 'unplug', action: () => app.disconnect(c.id) } : { label: tr('Conectar', 'Connect'), icon: 'plug', action: () => clickConnection(c) },
        on ? { label: tr('Atualizar', 'Refresh'), icon: 'refresh', action: () => app.loadSchemas(c.id) } : '-',
        ...(on && !c.readOnly && recipes(placeOf(c, '')).some((r) => r.kind === 'schema') ? [{ label: tr('Novo esquema…', 'New schema…'), icon: 'schema', action: () => (app.dialog = { kind: 'newObject', connId: c.id, schema: '', what: 'schema' }) }] : []),
        ...(on ? [{ label: tr('Administração', 'Administration'), icon: 'gear', action: () => app.openAdmin(c.id) }] : []),
        ...(on && hasSessions(engineOf(c)) ? [{ label: tr('Sessões do servidor', 'Server sessions'), icon: 'activity', action: () => app.openSessions(c.id) }] : []),
        ...(on ? [{ label: tr('Backup e restauração', 'Backup and restore'), icon: 'save', action: () => app.openAdmin(c.id, 'backup') }] : []),
        ...extensions.menu('connection', c.id, () => ({})),
        ...(isJoined(c) || app.mine.length < 2 ? [] : [{ label: chosen.includes(c.id) ? tr('Tirar da consulta em conjunto', 'Take out of the joint query') : tr('Escolher para consultar junto', 'Pick to query together'), icon: 'link', hint: 'Ctrl+' + tr('clique', 'click'), action: () => choose(c) }]),
        '-',
        { label: tr('Mover para o projeto…', 'Move to project…'), icon: 'folder', action: () => toProject(e, c) },
        { label: tr('Mover para pasta…', 'Move to folder…'), icon: 'folder', action: () => moveTo(c) },
        { label: tr('Editar conexão', 'Edit connection'), icon: 'edit', action: () => (app.dialog = { kind: 'connection', config: { ...c } }) },
        { label: tr('Duplicar', 'Duplicate'), icon: 'copy', action: () => (app.dialog = { kind: 'connection', config: { ...c, id: '', name: c.name + tr(' (cópia)', ' (copy)') } }) },
        { label: tr('Excluir conexão', 'Delete connection'), icon: 'trash', danger: true, action: () => confirmDelete(c) },
      ],
    };
  }

  function toProject(e: MouseEvent, c: SavedConnection) {
    const at = { x: e.clientX, y: e.clientY };
    const move = (project: string) => void app.patchConnection(c, { project }).then(() => app.notify(project ? tr(`${c.name} agora está em ${project}`, `${c.name} is now in ${project}`) : tr(`${c.name} saiu do projeto`, `${c.name} left the project`), 'ok'), (x) => app.notify(String(x.message ?? x), 'error'));
    // After this menu closes.
    setTimeout(() => {
      menu = {
        ...at,
        items: [
          ...app.projects.map((p) => ({ label: p, icon: p === c.project ? 'check' : 'folder', action: () => move(p) })),
          ...(c.project ? [{ label: tr('Nenhum projeto', 'No project'), icon: 'close', action: () => move('') }] : []),
          ...(app.projects.length ? ['-' as const] : []),
          { label: tr('Novo projeto…', 'New project…'), icon: 'plus', action: () => askProject(move) },
        ],
      };
    });
  }

  function askProject(then: (name: string) => unknown) {
    app.confirm({
      title: tr('Novo projeto', 'New project'),
      body: tr('Reúne conexões, scripts, abas, tarefas e painéis que andam juntos.', 'Brings together connections, scripts, tabs, tasks and dashboards that belong together.'),
      input: { label: tr('Nome', 'Name'), value: '' },
      buttons: [{ label: tr('Criar', 'Create'), tone: 'primary', action: (name) => { try { then(app.createProject(name)); } catch (x) { app.notify((x as Error).message, 'error'); } } }],
    });
  }

  function projectMenu(e: MouseEvent) {
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const now = app.project;
    menu = {
      x: b.left,
      y: b.bottom + 4,
      items: [
        { label: tr('Todos os projetos', 'Every project'), icon: now ? 'db' : 'check', hint: String(app.connections.length), action: () => app.openProject('') },
        ...app.projects.map((p) => ({ label: p, icon: p === now ? 'check' : 'folder', hint: String(app.connections.filter((c) => c.project === p).length), action: () => app.openProject(p) })),
        '-',
        { label: tr('Novo projeto…', 'New project…'), icon: 'plus', action: () => askProject((n) => app.openProject(n)) },
        ...(now
          ? [
              { label: tr(`Renomear ${now}…`, `Rename ${now}…`), icon: 'edit', action: () => app.confirm({ title: tr('Renomear projeto', 'Rename project'), body: tr('A pasta dos scripts já salvos continua com o nome antigo.', 'The folder of the scripts already saved keeps the old name.'), input: { label: tr('Nome', 'Name'), value: now }, buttons: [{ label: tr('Renomear', 'Rename'), tone: 'primary', action: (to) => (to.trim() ? app.renameProject(now, to).catch((x) => app.notify(x.message, 'error')) : undefined) }] }) },
              { label: tr(`Desfazer ${now}…`, `Remove ${now}…`), icon: 'undo', action: () => app.confirm({ title: tr(`Desfazer o projeto ${now}?`, `Remove the project ${now}?`), body: tr('As conexões e os scripts continuam aqui, sem projeto.', 'The connections and scripts stay here, without a project.'), buttons: [{ label: tr('Desfazer', 'Remove'), tone: 'danger', action: () => app.renameProject(now, '').catch((x) => app.notify(x.message, 'error')) }] }) },
            ]
          : []),
      ],
    };
  }

  function moveTo(c: SavedConnection) {
    app.confirm({
      title: tr(`Mover ${c.name}`, `Move ${c.name}`),
      body: tr('Use / para criar pastas dentro de pastas. Um ponto (.) tira da pasta. Também dá para arrastar.', 'Use / to create folders inside folders. A dot (.) takes it out of the folder. You can also drag it.'),
      input: { label: tr('Pasta', 'Folder'), value: c.folder || '' },
      buttons: [{ label: tr('Mover', 'Move'), tone: 'primary', action: (to) => app.setFolder(c, to === '.' ? '' : to) }],
    });
  }

  function folderMenu(e: MouseEvent, folder: string) {
    e.preventDefault();
    const inside = (c: SavedConnection) => c.folder === folder || !!c.folder?.startsWith(folder + '/');
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: tr('Nova conexão aqui', 'New connection here'), icon: 'plus', action: () => (app.dialog = { kind: 'connection', config: { folder } }) },
        {
          label: tr('Renomear pasta…', 'Rename folder…'),
          icon: 'edit',
          action: () =>
            app.confirm({
              title: tr('Renomear pasta', 'Rename folder'),
              body: tr('As conexões vão junto.', 'The connections go along.'),
              input: { label: tr('Nome', 'Name'), value: folder },
              buttons: [{ label: tr('Renomear', 'Rename'), tone: 'primary', action: async (to) => { for (const c of app.connections.filter(inside)) await app.setFolder(c, to + c.folder!.slice(folder.length)); } }],
            }),
        },
        { label: tr('Desfazer a pasta', 'Remove the folder'), icon: 'undo', action: async () => { for (const c of app.connections.filter(inside)) await app.setFolder(c, c.folder!.slice(folder.length).replace(/^\//, '')); } },
      ],
    };
  }

  // Dragging a connection onto a folder, or onto the empty space, moves it.
  let dragged = $state<SavedConnection | null>(null);
  let over = $state<string | null>(null);
  function dropIn(e: DragEvent, folder: string) {
    e.preventDefault();
    e.stopPropagation();
    if (dragged && (dragged.folder ?? '') !== folder) void app.setFolder(dragged, folder);
    dragged = over = null;
  }
  const rows = $derived(connectionRows(app.mine, (f) => app.expanded[`d:${f}`] === false));

  let confirming = $state<string | null>(null);
  function confirmDelete(c: SavedConnection) {
    confirming = c.id;
  }

  function objectMenu(e: MouseEvent, c: SavedConnection, schema: string, o: ObjectInfo) {
    picked = idOf(c.id, schema, o.kind, o.name);
    e.preventDefault();
    const q = qualified(schema, o.name, c.driver);
    const items: (MenuItem | '-')[] = [];
    if (hasColumns(o.kind)) {
      items.push({ label: tr('Abrir dados', 'Open data'), icon: 'table', action: () => app.openTable(c.id, schema, o.name, o.kind) });
      items.push({ label: tr('Gerar SELECT', 'Generate SELECT'), icon: 'sql', action: async () => {
        await app.tableDetails(c.id, schema, o.name).catch(() => {});
        app.newSqlTab(c.id, selectSql(c, schema, o.name), schema);
      } });
      items.push({ label: tr('Contar linhas', 'Count rows'), icon: 'sql', action: () => {
        const t = app.newSqlTab(c.id, `SELECT count(*) FROM ${q};`, schema);
        if (t) void app.run(t, 'all', 0);
      } });
      items.push('-');
      const writable = ['table', 'partitioned', 'foreign'].includes(o.kind);
      if (writable) {
        items.push({ label: tr('Gerar INSERT', 'Generate INSERT'), icon: 'snippet', action: () => generate(c, schema, o.name, 'insert') });
        items.push({ label: tr('Gerar UPDATE', 'Generate UPDATE'), icon: 'snippet', action: () => generate(c, schema, o.name, 'update') });
        items.push({ label: tr('Gerar DELETE', 'Generate DELETE'), icon: 'snippet', action: () => generate(c, schema, o.name, 'delete') });
      }
      items.push({ label: tr('Abrir DDL no editor', 'Open DDL in editor'), icon: 'braces', action: () => generate(c, schema, o.name, 'ddl') });
      if (writable && (o.kind !== 'partitioned' || c.driver === 'postgres')) {
        items.push({ label: c.readOnly ? tr('Ver estrutura', 'View structure') : tr('Editar estrutura…', 'Edit structure…'), icon: 'edit', action: () => app.openDesign(c.id, schema, o.name) });
      }
      if (!writable && !c.readOnly && editableCode(c.driver, o.kind)) items.push({ label: tr('Editar código', 'Edit code'), icon: 'edit', action: () => editRoutine(c, schema, o) });
      items.push('-');
      if (writable && !c.readOnly && o.kind !== 'foreign')
        items.push({ label: tr('Importar CSV, JSON ou Excel…', 'Import CSV, JSON or Excel…'), icon: 'download', action: () => (app.dialog = { kind: 'import', connId: c.id, schema, table: o.name }) });
      items.push({ label: tr('Copiar para outra conexão…', 'Copy to another connection…'), icon: 'copy', action: () => (app.dialog = { kind: 'copy', connId: c.id, schema, tables: [o.name] }) });
      if (o.kind === 'table' || o.kind === 'partitioned') {
        items.push({ label: tr('Comparar dados com…', 'Compare data with…'), icon: 'compare', action: () => app.openCompare(c.id, schema, o.name) });
        if (c.driver !== 'clickhouse') items.push({ label: tr('Gerar dados de teste…', 'Generate test data…'), icon: 'dice', action: () => (app.dialog = { kind: 'mock', connId: c.id, schema, table: o.name }) });
        if (c.driver === 'postgres') items.push({ label: tr('Segurança por linha…', 'Row security…'), icon: 'lock', action: () => (app.dialog = { kind: 'rowSecurity', connId: c.id, schema, table: o.name }) });
        if (!c.readOnly && recipes(placeOf(c, schema)).some((r) => r.kind === 'trigger')) items.push({ label: tr('Novo trigger…', 'New trigger…'), icon: 'trigger', action: () => (app.dialog = { kind: 'newObject', connId: c.id, schema, what: 'trigger', values: { table: o.name } }) });
        if (tools(c.driver, schema, o.name).length) items.push({ label: tr('Manutenção…', 'Maintenance…'), icon: 'wrench', action: () => (app.dialog = { kind: 'maintenance', connId: c.id, schema, tables: [o.name] }) });
      }
      const extra = extensions.menu('table', c.id, () => ({ schema, table: o.name }));
      if (extra.length) items.push('-', ...extra);
    } else {
      items.push({ label: tr('Ver definição', 'View definition'), icon: 'braces', action: () => app.openTable(c.id, schema, o.name, o.kind) });
      if (editableCode(c.driver, o.kind) && !c.readOnly) {
        items.push({ label: tr('Editar código', 'Edit code'), icon: 'edit', action: () => editRoutine(c, schema, o) });
        if (c.driver === 'postgres' && o.kind !== 'trigger') items.push({ label: tr('Depurar…', 'Debug…'), icon: 'bug', action: () => app.openDebug(c.id, schema, o.name) });
      }
    }
    items.push('-');
    items.push({ label: app.isFavorite(c.id, schema, o.name) ? tr('Soltar do alto', 'Unpin from the top') : tr('Fixar no alto', 'Pin to the top'), icon: 'pin', action: () => app.toggleFavorite(c.id, schema, o.name, o.kind) });
    items.push({ label: tr('Copiar nome', 'Copy name'), icon: 'copy', action: () => navigator.clipboard?.writeText(q).catch(() => {}) });
    if (o.kind === 'matview' && c.driver === 'postgres')
      items.push({ label: tr('Atualizar view materializada', 'Refresh materialized view'), icon: 'refresh', action: () => app.newSqlTab(c.id, `REFRESH MATERIALIZED VIEW ${q};`, schema) });
    if (!c.readOnly && canDrop(c.driver, o.kind)) {
      items.push('-');
      if (canRename(c.driver, o.kind, c.jdbc?.driver)) items.push({ label: tr('Renomear…', 'Rename…'), icon: 'edit', action: () => renameObject(c, schema, o) });
      if (o.kind === 'table' && canMove(engineOf(c))) items.push({ label: tr('Mover para tablespace…', 'Move to tablespace…'), icon: 'folder', action: () => void moveObject({ x: e.clientX, y: e.clientY }, c, schema, o) });
      if (o.kind === 'table' || o.kind === 'partitioned') items.push({ label: tr('Esvaziar…', 'Empty…'), icon: 'undo', danger: true, action: () => truncateObject(c, schema, o) });
      items.push({ label: tr('Excluir…', 'Delete…'), icon: 'trash', danger: true, action: () => dropObject(c, schema, o) });
    }
    menu = { x: e.clientX, y: e.clientY, items };
  }

  /** Opens a routine's source ready to run again: what saving it means in each database. */
  async function editRoutine(c: SavedConnection, schema: string, o: ObjectInfo) {
    let d;
    try {
      d = await app.tableDetails(c.id, schema, o.name, true);
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
      return;
    }
    const ddl = (d.ddl ?? '').trim();
    if (!ddl || ddl.startsWith('--')) {
      app.notify(ddl.replace(/^--\s*/gm, '') || tr('O servidor não mostrou o código deste objeto.', "The server didn't show this object's code."), 'error');
      return;
    }
    let sql: string;
    try {
      sql = codeToEdit(c.driver, schema, o, ddl);
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
      return;
    }
    app.newSqlTab(c.id, sql, schema);
  }

  function schemaMenu(e: MouseEvent, c: SavedConnection, schema: string) {
    e.preventDefault();
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: tr('Novo editor SQL neste esquema', 'New SQL editor in this schema'), icon: 'sql', action: () => app.newSqlTab(c.id, '', schema) },
        { label: tr('Buscar texto nas tabelas…', 'Search text in the tables…'), icon: 'search', action: () => app.openSearch(c.id, schema, 'data') },
        { label: tr('Diagrama de tabelas', 'Table diagram'), icon: 'diagram', action: () => app.openDiagram(c.id, schema) },
        ...(c.readOnly ? [] : [{ label: tr('Nova tabela…', 'New table…'), icon: 'table', action: () => app.openDesign(c.id, schema, null) }]),
        ...(!c.readOnly && recipes(placeOf(c, schema)).length ? [{ label: tr('Criar outro objeto…', 'Create another object…'), icon: 'plus', action: () => (app.dialog = { kind: 'newObject', connId: c.id, schema }) }] : []),
        ...(c.readOnly ? [] : [{ label: tr('Importar arquivo para nova tabela…', 'Import file into a new table…'), icon: 'download', action: () => (app.dialog = { kind: 'import', connId: c.id, schema, table: null }) }]),
        { label: tr('Copiar tabelas…', 'Copy tables…'), icon: 'copy', action: () => (app.dialog = { kind: 'copy', connId: c.id, schema, tables: [] }) },
        { label: tr('Comparar com outro esquema…', 'Compare with another schema…'), icon: 'compare', action: () => app.openCompare(c.id, schema) },
        { label: tr('Montar consulta', 'Build a query'), icon: 'group', action: () => app.openBuilder(c.id, schema) },
        ...(tools(c.driver, schema, null).length && !c.readOnly ? [{ label: tr('Manutenção…', 'Maintenance…'), icon: 'wrench', action: () => (app.dialog = { kind: 'maintenance', connId: c.id, schema, tables: [] }) }] : []),
        { label: tr('Fazer backup…', 'Back up…'), icon: 'save', action: () => app.openAdmin(c.id, 'backup', schema) },
        { label: tr('Atualizar', 'Refresh'), icon: 'refresh', action: () => app.loadObjects(c.id, schema, true) },
        { label: tr('Copiar nome', 'Copy name'), icon: 'copy', action: () => navigator.clipboard?.writeText(schema).catch(() => {}) },
      ],
    };
  }
</script>

<aside class="side">
  <button class="project" onclick={projectMenu} aria-haspopup="menu" title={tr('Trocar de projeto', 'Switch project')}>
    <Icon name="folder" size={14} /><span>{app.project || tr('Todos os projetos', 'Every project')}</span><i><Icon name="chevron" size={11} /></i>
  </button>
  <div class="views" role="tablist" aria-label={tr('Painel lateral', 'Side panel')}>
    <button role="tab" aria-selected={app.sideView === 'tree'} class:on={app.sideView === 'tree'} onclick={() => app.setSideView('tree')}><Icon name="db" size={13} />{tr('Conexões', 'Connections')}</button>
    <button role="tab" aria-selected={app.sideView === 'scripts'} class:on={app.sideView === 'scripts'} onclick={() => app.setSideView('scripts')}><Icon name="script" size={13} />Scripts</button>
  </div>
  <div class="top">
    <div class="search">
      <Icon name="search" size={14} />
      <input class="input" placeholder={app.sideView === 'scripts' ? tr('Filtrar scripts', 'Filter scripts') : tr('Filtrar objetos', 'Filter objects')} bind:value={app.filter} aria-label={app.sideView === 'scripts' ? tr('Filtrar scripts', 'Filter scripts') : tr('Filtrar objetos', 'Filter objects')} />
      {#if app.filter}<button class="clear" aria-label={tr('Limpar filtro', 'Clear filter')} onclick={() => (app.filter = '')}><Icon name="close" size={12} /></button>{/if}
    </div>
    {#if app.sideView === 'tree'}<button class="btn icon ghost" title={tr('Nova conexão', 'New connection')} aria-label={tr('Nova conexão', 'New connection')} onclick={() => (app.dialog = { kind: 'connection', config: null })}><Icon name="plus" /></button>{/if}
  </div>

  {#if app.sideView === 'scripts'}
    <ScriptsPanel />
  {:else}
  <div class="tree scroll-thin" role="tree" tabindex="-1" ondragover={(e) => dragged && e.preventDefault()} ondrop={(e) => dropIn(e, '')}>
    {#if app.mine.length === 0}
      <div class="first">
        <p>{tr('Nenhuma conexão ainda.', 'No connections yet.')}</p>
        <button class="btn primary" onclick={() => (app.dialog = { kind: 'connection', config: null })}><Icon name="plus" />{tr('Nova conexão', 'New connection')}</button>
      </div>
    {/if}

    {#each rows as r ('folder' in r ? `d:${r.folder}` : r.conn.id)}
      {#if 'folder' in r}
        {@const fOpen = app.expanded[`d:${r.folder}`] !== false}
        <div class="node lvl0 folder" class:over={over === r.folder} style:--d={r.depth} role="treeitem" aria-selected="false" aria-expanded={fOpen} tabindex="-1" ondragover={(e) => dragged && (e.preventDefault(), (over = r.folder))} ondragleave={() => (over = null)} ondrop={(e) => dropIn(e, r.folder)}>
          <button class="row" onclick={() => (app.expanded[`d:${r.folder}`] = !fOpen)} oncontextmenu={(e) => folderMenu(e, r.folder)}>
            <span class="chev" class:open={fOpen}><Icon name="chevron" size={12} /></span>
            <span class="ico"><Icon name="folder" size={15} /></span>
            <span class="name">{r.label}</span>
            <span class="count">{r.count}</span>
          </button>
        </div>
      {:else}
      {@const c = r.conn}
      {@const env = environmentOf(c.environment)}
      {@const on = !!app.servers[c.id]}
      {@const open = on && app.expanded[`c:${c.id}`]}
      <div class="branch" style:--d={r.depth}>
      <div class="node lvl0" class:active={app.activeConnId === c.id} class:chosen={chosen.includes(c.id)} role="treeitem" aria-selected={app.activeConnId === c.id} aria-expanded={open}>
        <button class="row" draggable="true" ondragstart={() => (dragged = c)} ondragend={() => (dragged = over = null)} onclick={(e) => clickConnection(c, e)} ondblclick={(e) => on && !e.ctrlKey && !e.metaKey && app.newSqlTab(c.id)} oncontextmenu={(e) => connMenu(e, c)}>
          <span class="chev" class:open><Icon name="chevron" size={12} /></span>
          <span class="badge" style:--b={colorOf(c.jdbc?.driver, c.driver)} style:--tag={c.color ?? 'transparent'}>{badge(c)}</span>
          <span class="name">{c.name}</span>
          {#if env}<span class="env" style:--e={env.color}>{env.short}</span>{/if}
          {#if c.readOnly}<span class="ro" title={tr('Somente leitura', 'Read-only')}><Icon name="lock" size={12} /></span>{/if}
          {#if app.connecting[c.id]}<span class="spin"></span>
          {:else if on}<span class="live" title={tr('Conectado', 'Connected')}></span>
          {:else if app.connectErrors[c.id]}<span class="bad" title={app.connectErrors[c.id]}>!</span>{/if}
        </button>
        <button class="more" aria-label={tr('Ações da conexão', 'Connection actions')} onclick={(e) => connMenu(e, c)}><Icon name="dots" size={14} /></button>
      </div>

      {#if confirming === c.id}
        <div class="confirm">
          <span>{tr('Excluir “', 'Delete “')}{c.name}”?</span>
          <button class="btn sm danger" onclick={() => { confirming = null; void app.deleteConnection(c.id); }}>{tr('Excluir', 'Delete')}</button>
          <button class="btn sm ghost" onclick={() => (confirming = null)}>{tr('Cancelar', 'Cancel')}</button>
        </div>
      {/if}

      {#if open}
        {@const found = (f: { name: string }) => !filter || f.name.toLowerCase().includes(filter)}
        {@render quick(c, 'f', tr('Fixadas', 'Pinned'), 'pin', app.favorites.filter((f) => f.connId === c.id && found(f)))}
        {@render quick(c, 'r', tr('Recentes', 'Recent'), 'history', app.recentOf(c.id).filter(found))}
        {#each (app.schemas[c.id] ?? []).filter((s) => app.showSystem || !s.system) as s (s.name)}
          {@const sk = `s:${c.id}|${s.name}`}
          {@const sOpen = app.expanded[sk] || (!!filter && !!objectsOf(c.id, s.name))}
          <div class="node lvl1" role="treeitem" aria-selected="false" aria-expanded={sOpen}>
            <button class="row" onclick={() => clickSchema(c.id, s.name)} oncontextmenu={(e) => schemaMenu(e, c, s.name)} title={s.comment ?? s.name}>
              <span class="chev" class:open={sOpen}><Icon name="chevron" size={12} /></span>
              <span class="ico schema"><Icon name="schema" size={15} /></span>
              <span class="name">{s.name}</span>
              {#if s.system}<span class="tag">{tr('sistema', 'system')}</span>{/if}
            </button>
          </div>
          {#if sOpen}
            {@const objs = app.objects[`${c.id}|${s.name}`]}
            {#if objs === 'loading'}
              <div class="hint lvl2"><span class="spin"></span>{tr('Carregando', 'Loading')}</div>
            {:else if objs && !Array.isArray(objs)}
              <div class="hint lvl2 err">{objs.error}</div>
            {:else if Array.isArray(objs)}
              {#if objs.length === 0}<div class="hint lvl2">{tr('Esquema vazio', 'Empty schema')}</div>{/if}
              {#each GROUPS as g (g.label)}
                {@const items = visible(objs, g.kinds)}
                {#if items.length}
                  {@const gk = `g:${c.id}|${s.name}|${g.label}`}
                  {@const gOpen = app.expanded[gk] ?? (g.kinds.includes('table') || !!filter)}
                  <div class="node lvl2" role="treeitem" aria-selected="false" aria-expanded={gOpen}>
                    <button class="row group" onclick={() => toggle(gk, !gOpen)}>
                      <span class="chev" class:open={gOpen}><Icon name="chevron" size={12} /></span>
                      <span class="name">{g.label}</span>
                      <span class="count">{items.length}</span>
                    </button>
                  </div>
                  {#if gOpen}
                    {#each items as o (o.kind + o.name + (o.detail ?? ''))}
                      {@const ok = `o:${c.id}|${s.name}|${o.kind}|${o.name}`}
                      {@const oOpen = app.expanded[ok]}
                      {@const on = picked === idOf(c.id, s.name, o.kind, o.name)}
                      <div class="node lvl3" class:picked={on} role="treeitem" aria-selected={on} aria-expanded={hasColumns(o.kind) ? !!oOpen : undefined}>
                        <button
                          class="row"
                          draggable={hasColumns(o.kind)}
                          ondragstart={(e) => dragTable(e, c.id, s.name, o.name)}
                          ondragend={() => (app.draggedTable = null)}
                          onclick={() => clickObject(c.id, s.name, o)}
                          ondblclick={() => app.openTable(c.id, s.name, o.name, o.kind)}
                          oncontextmenu={(e) => objectMenu(e, c, s.name, o)}
                          title={[o.name + (o.detail ? (isNote(o.kind) ? ` · ${o.detail}` : `(${o.detail})`) : ''), o.comment].filter(Boolean).join('\n')}
                        >
                          <span class="chev" class:open={oOpen} class:hide={!hasColumns(o.kind)}><Icon name="chevron" size={12} /></span>
                          <span class="ico k-{o.kind}"><Icon name={o.kind === 'system' ? 'table' : o.kind} size={15} /></span>
                          <span class="name">{o.name}{#if o.detail && isNote(o.kind)}<span class="note">{o.detail}</span>{:else if o.detail}<span class="args">({o.detail})</span>{/if}</span>
                          {#if o.rowEstimate}<span class="count" title={tr('Linhas (estimativa)', 'Rows (estimate)')}>{formatCount(o.rowEstimate)}</span>{/if}
                        </button>
                        {@render pinButton(c.id, s.name, o.name, o.kind)}
                      </div>
                      {#if oOpen && hasColumns(o.kind)}
                        {@const d = app.tableCache[`${c.id}|${s.name}|${o.name}`]}
                        {#if !d}
                          <div class="hint lvl4"><span class="spin"></span>{tr('Carregando', 'Loading')}</div>
                        {:else}
                          {#each d.columns as col (col.name)}
                            {@const fk = d.constraints.find((k) => k.kind === 'foreign' && k.columns.includes(col.name))}
                            <div class="node lvl4 col" role="treeitem" aria-selected="false" title={[col.name + ' ' + col.dataType, col.nullable ? '' : 'NOT NULL', col.default ? 'DEFAULT ' + col.default : '', col.comment ?? '', fk ? `→ ${fk.refTable}(${fk.refColumns.join(', ')})` : ''].filter(Boolean).join('\n')}>
                              <span class="ico" class:pk={col.primaryKey} class:fk={!!fk}><Icon name={col.primaryKey ? 'key' : fk ? 'link' : 'column'} size={13} /></span>
                              <span class="name">{col.name}</span>
                              <span class="type">{col.dataType}</span>
                            </div>
                          {/each}
                        {/if}
                      {/if}
                    {/each}
                  {/if}
                {/if}
              {/each}
            {/if}
          {/if}
        {/each}
        {#if hasAccounts(c) && app.schemas[c.id]}
          {@const ak = `a:${c.id}`}
          {@const aOpen = !!app.expanded[ak]}
          {@const acc = accounts[c.id]}
          <div class="node lvl1" role="treeitem" aria-selected="false" aria-expanded={aOpen}>
            <button class="row" onclick={() => toggleAccounts(c.id)} oncontextmenu={(e) => { e.preventDefault(); menu = { x: e.clientX, y: e.clientY, items: [{ label: tr('Abrir contas e permissões', 'Open accounts and permissions'), icon: 'users', action: () => app.openAdmin(c.id, 'usuarios') }, { label: tr('Atualizar', 'Refresh'), icon: 'refresh', action: () => loadAccounts(c.id, true) }] }; }}>
              <span class="chev" class:open={aOpen}><Icon name="chevron" size={12} /></span>
              <span class="ico acc"><Icon name="users" size={15} /></span>
              <span class="name">{tr('Contas', 'Accounts')}</span>
              {#if Array.isArray(acc)}<span class="count">{acc.length}</span>{/if}
            </button>
          </div>
          {#if aOpen}
            {#if acc === 'loading'}
              <div class="hint lvl2"><span class="spin"></span>{tr('Carregando', 'Loading')}</div>
            {:else if acc && !Array.isArray(acc)}
              <div class="hint lvl2 err">{acc.error}</div>
            {:else if Array.isArray(acc)}
              {#each acc.filter((u) => !filter || u.name.toLowerCase().includes(filter)) as u (accountKey(u))}
                <div class="node lvl2" role="treeitem" aria-selected="false">
                  <button class="row" onclick={() => app.openAdmin(c.id, 'usuarios', null, accountKey(u))} title={[accountKey(u), u.superuser ? tr('superusuário', 'superuser') : '', u.canLogin ? '' : tr('papel (não entra)', "role (can't log in)"), ...u.flags].filter(Boolean).join('\n')}>
                    <span class="chev hide"><Icon name="chevron" size={12} /></span>
                    <span class="ico" class:acc={u.canLogin}><Icon name={u.canLogin ? 'user' : 'users'} size={14} /></span>
                    <span class="name">{u.name}{#if u.host}<span class="args">@{u.host}</span>{/if}</span>
                    {#if u.current}<span class="tag">{tr('você', 'you')}</span>{:else if u.superuser}<span class="tag">super</span>{/if}
                  </button>
                </div>
              {/each}
            {/if}
          {/if}
        {/if}
        {#if (app.schemas[c.id] ?? []).some((s) => s.system)}
          <button class="sys lvl1" onclick={() => (app.showSystem = !app.showSystem)}>{app.showSystem ? tr('Ocultar', 'Hide') : tr('Mostrar', 'Show')} {tr('esquemas do sistema', 'system schemas')}</button>
        {/if}
      {/if}
      </div>
      {/if}
    {/each}
  </div>
  {#if chosenOnes.length}
    <div class="chosenbar">
      <span>{chosenOnes.length === 1 ? tr('Ctrl+clique em outra conexão', 'Ctrl+click another connection') : tr(`${chosenOnes.length} conexões escolhidas`, `${chosenOnes.length} connections picked`)}</span>
      {#if chosenOnes.length > 1}<button class="btn sm primary" onclick={together}><Icon name="link" size={13} />{tr('Consultar juntos', 'Query together')}</button>{/if}
      <button class="btn sm icon ghost" aria-label={tr('Desmarcar', 'Clear the selection')} title={tr('Desmarcar', 'Clear the selection')} onclick={() => (chosen = [])}><Icon name="close" size={12} /></button>
    </div>
  {/if}
  {/if}
</aside>

{#snippet pinButton(connId: string, schema: string, name: string, kind: string)}
  {@const on = app.isFavorite(connId, schema, name)}
  <button class="pin" class:on aria-pressed={on} aria-label={on ? tr(`Soltar ${name}`, `Unpin ${name}`) : tr(`Fixar ${name}`, `Pin ${name}`)} title={on ? tr('Soltar do alto', 'Unpin from the top') : tr('Fixar no alto', 'Pin to the top')} onclick={() => app.toggleFavorite(connId, schema, name, kind)}><Icon name="pin" size={12} /></button>
{/snippet}

{#snippet quick(c: SavedConnection, id: string, label: string, icon: string, list: Favorite[])}
  {#if list.length}
    {@const key = `${id}:${c.id}`}
    {@const open = app.expanded[key] ?? true}
    <div class="node lvl1" role="treeitem" aria-selected="false" aria-expanded={open}>
      <button class="row" onclick={() => toggle(key, !open)}>
        <span class="chev" class:open><Icon name="chevron" size={12} /></span>
        <span class="ico"><Icon name={icon} size={14} /></span>
        <span class="name">{label}</span>
        <span class="count">{list.length}</span>
      </button>
    </div>
    {#if open}
      {#each list as f (f.schema + '.' + f.name)}
        {@const o = objectsOf(c.id, f.schema)?.find((x) => x.name === f.name)}
        {@const on = picked === idOf(c.id, f.schema, f.kind, f.name)}
        <div class="node lvl2" class:picked={on} role="treeitem" aria-selected={on}>
          <button class="row" draggable={hasColumns(f.kind)} ondragstart={(e) => dragTable(e, c.id, f.schema, f.name)} ondragend={() => (app.draggedTable = null)} onclick={() => app.openTable(c.id, f.schema, f.name, f.kind)} oncontextmenu={(e) => objectMenu(e, c, f.schema, o ?? { name: f.name, kind: f.kind, comment: null, rowEstimate: null, detail: null })} title="{f.schema}.{f.name}">
            <span class="chev hide"><Icon name="chevron" size={12} /></span>
            <span class="ico k-{f.kind}"><Icon name={f.kind === 'system' ? 'table' : f.kind} size={14} /></span>
            <span class="name">{f.name}<span class="note">{f.schema}</span></span>
          </button>
          {@render pinButton(c.id, f.schema, f.name, f.kind)}
        </div>
      {/each}
    {/if}
  {/if}
{/snippet}

{#if menu}<ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />{/if}

<style>
  .pin {
    all: unset;
    flex: none;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 5px;
    color: var(--muted);
    cursor: pointer;
    opacity: 0;
  }
  .node:hover .pin,
  .pin:focus-visible,
  .pin.on {
    opacity: 1;
  }
  .pin.on {
    color: var(--accent);
  }
  .pin:hover {
    color: var(--ink);
    background: var(--panel-3);
  }
  .pin:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .project {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 8px 10px 0;
    padding: 6px 9px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--ink);
    font: 600 13px var(--font);
    text-align: left;
    cursor: pointer;
  }
  .project:hover {
    border-color: var(--line);
    background: var(--panel-2);
  }
  .project:focus-visible {
    outline: 2px solid var(--accent);
  }
  .project span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .project i {
    display: flex;
    color: var(--faint);
    transform: rotate(90deg);
  }
  .side {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--panel);
    border-right: 1px solid var(--line);
  }
  .views {
    display: flex;
    gap: 2px;
    margin: 10px 10px 0;
    padding: 2px;
    border-radius: 8px;
    background: var(--panel-2);
    border: 1px solid var(--line-soft);
  }
  .views button {
    all: unset;
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    height: 24px;
    border-radius: 6px;
    font-size: 12px;
    color: var(--muted);
    cursor: pointer;
    transition: background 0.12s, color 0.12s;
  }
  .views button:hover {
    color: var(--ink-2);
  }
  .views button.on {
    background: var(--panel-3);
    color: var(--ink);
    box-shadow: 0 1px 0 var(--line);
  }
  .views button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  @media (prefers-reduced-motion: reduce) {
    .views button {
      transition: none;
    }
  }
  .top {
    display: flex;
    gap: 6px;
    padding: 10px 10px 8px;
    align-items: center;
  }
  .search {
    position: relative;
    flex: 1;
    display: flex;
    align-items: center;
    color: var(--faint);
  }
  .search :global(svg) {
    position: absolute;
    left: 9px;
  }
  .search .input {
    width: 100%;
    padding-left: 29px;
    height: 30px;
    font-size: 13px;
  }
  .clear {
    all: unset;
    position: absolute;
    right: 7px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 4px;
    cursor: pointer;
  }
  .clear :global(svg) {
    position: static;
  }
  .clear:hover {
    color: var(--ink);
    background: var(--panel-3);
  }
  .tree {
    flex: 1;
    overflow: auto;
    padding: 2px 6px 16px;
    font-size: 13px;
  }
  .first {
    padding: 24px 10px;
    color: var(--muted);
    display: grid;
    gap: 10px;
    justify-items: start;
  }
  .first p {
    margin: 0;
  }
  .node {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: 6px;
  }
  .row {
    all: unset;
    box-sizing: border-box;
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 27px;
    padding-right: 8px;
    border-radius: 6px;
    cursor: pointer;
    color: var(--ink-2);
    white-space: nowrap;
  }
  .row:hover {
    background: var(--panel-3);
    color: var(--ink);
  }
  .row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .lvl0 .row {
    height: 32px;
    color: var(--ink);
    font-weight: 500;
    padding-left: 2px;
  }
  .node.picked {
    background: color-mix(in srgb, var(--accent) 24%, transparent);
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .picked .row,
  .picked .row:hover {
    background: none;
    color: var(--ink);
    font-weight: 500;
  }
  .lvl0.chosen .row,
  .lvl0.chosen.active .row {
    background: color-mix(in srgb, var(--accent) 24%, transparent);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .chosenbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 8px 8px 12px;
    border-top: 1px solid var(--line);
    background: var(--panel-2);
    font-size: 12.5px;
  }
  .chosenbar span {
    flex: 1;
    min-width: 0;
  }
  .lvl0.active .row {
    background: var(--accent-soft);
  }
  .lvl1 .row, .lvl1.sys { padding-left: 16px; }
  .lvl2 .row, .hint.lvl2 { padding-left: 30px; }
  .lvl3 .row { padding-left: 44px; }
  .lvl4, .hint.lvl4 { padding-left: 76px; }
  .chev {
    width: 14px;
    display: grid;
    place-items: center;
    color: var(--faint);
    transition: transform 0.12s;
    flex: none;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .chev.hide {
    visibility: hidden;
  }
  .badge {
    flex: none;
    font: 600 9.5px/1 var(--mono);
    letter-spacing: 0.02em;
    width: 24px;
    height: 18px;
    display: grid;
    place-items: center;
    border-radius: 4px;
    color: color-mix(in srgb, var(--b) 70%, var(--ink));
    background: color-mix(in srgb, var(--b) 24%, var(--panel));
    position: relative;
  }
  .branch,
  .folder {
    margin-left: calc(var(--d, 0) * 13px);
  }
  .folder .ico {
    color: var(--muted);
  }
  .folder.over .row {
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .env {
    flex: none;
    padding: 1px 5px;
    border-radius: 4px;
    font: 600 9.5px var(--font);
    letter-spacing: 0.03em;
    color: color-mix(in srgb, var(--e) 78%, var(--ink));
    background: color-mix(in srgb, var(--e) 18%, transparent);
  }
  .badge::after {
    content: '';
    position: absolute;
    left: -5px;
    top: 3px;
    bottom: 3px;
    width: 3px;
    border-radius: 2px;
    background: var(--tag);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .ico.fav :global(path) {
    fill: color-mix(in srgb, var(--yellow) 35%, transparent);
  }
  .note {
    margin-left: 6px;
    font-size: 11.5px;
    color: var(--faint);
  }
  .args {
    color: var(--faint);
    font-size: 12px;
  }
  .count {
    font: 11px var(--mono);
    color: var(--faint);
  }
  .tag {
    font-size: 10.5px;
    color: var(--faint);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 0 4px;
  }
  .group .name {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    letter-spacing: 0.01em;
  }
  .ico {
    flex: none;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .ico.schema { color: var(--accent); }
  .k-table, .k-partitioned { color: var(--teal); }
  .k-view, .k-matview { color: #8f9cff; }
  .k-function, .k-procedure { color: var(--yellow); }
  .k-sequence, .k-trigger { color: #e7a6ff; }
  .k-event { color: var(--teal); }
  .k-extension { color: var(--green); }
  .ico.acc { color: var(--ink-2); }
  .col {
    gap: 6px;
    height: 24px;
    font-size: 12.5px;
    color: var(--ink-2);
    padding-right: 8px;
  }
  .col .ico { color: var(--faint); }
  .col .ico.pk { color: var(--yellow); }
  .col .ico.fk { color: var(--teal); }
  .type {
    font: 11px var(--mono);
    color: var(--faint);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 45%;
  }
  .live {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--green);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--green) 22%, transparent);
  }
  .bad {
    color: var(--red);
    font-weight: 700;
  }
  .ro { color: var(--muted); display: grid; }
  .more {
    all: unset;
    position: absolute;
    right: 4px;
    display: none;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 5px;
    cursor: pointer;
    color: var(--muted);
    background: var(--panel-3);
  }
  .lvl0:hover .more, .more:focus-visible { display: grid; }
  .lvl0:hover .live, .lvl0:hover .ro { visibility: hidden; }
  .more:hover { color: var(--ink); }
  .hint {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    color: var(--faint);
    font-size: 12.5px;
  }
  .hint.err {
    color: var(--red);
    height: auto;
    padding-top: 4px;
    padding-bottom: 4px;
  }
  .sys {
    all: unset;
    display: block;
    font-size: 12px;
    color: var(--muted);
    padding: 4px 0 6px 38px;
    cursor: pointer;
  }
  .sys:hover { color: var(--accent); }
  .confirm {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    margin: 2px 0 6px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--red) 12%, transparent);
    font-size: 12.5px;
  }
  .confirm span { flex: 1; }
  .spin {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    border: 2px solid var(--line);
    border-top-color: var(--teal);
    animation: rot 0.7s linear infinite;
  }
  @keyframes rot { to { transform: rotate(360deg); } }
</style>
