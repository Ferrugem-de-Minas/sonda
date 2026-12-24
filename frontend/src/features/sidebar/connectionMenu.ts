/** What can be done with a connection, its folder and its project. */
import { type SavedConnection } from '../../api/types';
import { isJoined } from '../../lib/dialects.svelte';
import { tr } from '../../lib/i18n';
import { placeOf, recipes } from '../../lib/sql/newObject';
import { engineOf, hasSessions } from '../../lib/sql/serverSql';
import { catalog } from '../../state/catalog.svelte';
import { connections } from '../../state/connections.svelte';
import { extensions } from '../../state/extensions.svelte';
import { library } from '../../state/library.svelte';
import { prefs } from '../../state/prefs.svelte';
import { projects } from '../../state/projects.svelte';
import { ui } from '../../state/ui.svelte';
import { workspace } from '../../state/workspace.svelte';
import { tree } from './tree.svelte';

const at = (e: MouseEvent) => ({ x: e.clientX, y: e.clientY });

export function connectionMenu(e: MouseEvent, c: SavedConnection) {
  e.preventDefault();
  const on = !!connections.servers[c.id];
  tree.open(at(e), [
      { label: tr('Novo editor SQL', 'New SQL editor'), icon: 'sql', hint: prefs.keys('new_editor'), action: () => workspace.newSqlTab(c.id) },
      ...(on ? [{ label: tr('Buscar no banco…', 'Search the database…'), icon: 'search', hint: prefs.keys('search'), action: () => workspace.openSearch(c.id) }] : []),
      on ? { label: tr('Desconectar', 'Disconnect'), icon: 'unplug', action: () => connections.disconnect(c.id) } : { label: tr('Conectar', 'Connect'), icon: 'plug', action: () => tree.click(c) },
      on ? { label: tr('Atualizar', 'Refresh'), icon: 'refresh', action: () => catalog.loadSchemas(c.id) } : '-',
      ...(on && !c.readOnly && recipes(placeOf(c, '')).some((r) => r.kind === 'schema') ? [{ label: tr('Novo esquema…', 'New schema…'), icon: 'schema', action: () => (ui.dialog = { kind: 'newObject', connId: c.id, schema: '', what: 'schema' }) }] : []),
      ...(on ? [{ label: tr('Administração', 'Administration'), icon: 'gear', action: () => workspace.openAdmin(c.id) }] : []),
      ...(on && hasSessions(engineOf(c)) ? [{ label: tr('Sessões do servidor', 'Server sessions'), icon: 'activity', action: () => workspace.openSessions(c.id) }] : []),
      ...(on ? [{ label: tr('Backup e restauração', 'Backup and restore'), icon: 'save', action: () => workspace.openAdmin(c.id, 'backup') }] : []),
      ...extensions.menu('connection', c.id, () => ({})),
      ...(isJoined(c) || projects.mine.length < 2 ? [] : [{ label: tree.chosen.includes(c.id) ? tr('Tirar da consulta em conjunto', 'Take out of the joint query') : tr('Escolher para consultar junto', 'Pick to query together'), icon: 'link', hint: 'Ctrl+' + tr('clique', 'click'), action: () => tree.choose(c) }]),
      '-',
      { label: tr('Mover para o projeto…', 'Move to project…'), icon: 'folder', action: () => toProject(e, c) },
      { label: tr('Mover para pasta…', 'Move to folder…'), icon: 'folder', action: () => moveTo(c) },
      { label: tr('Editar conexão', 'Edit connection'), icon: 'edit', action: () => (ui.dialog = { kind: 'connection', config: { ...c } }) },
      { label: tr('Duplicar', 'Duplicate'), icon: 'copy', action: () => (ui.dialog = { kind: 'connection', config: { ...c, id: '', name: c.name + tr(' (cópia)', ' (copy)') } }) },
      { label: tr('Excluir conexão', 'Delete connection'), icon: 'trash', danger: true, action: () => (tree.confirming = c.id) },
  ]);
}

function toProject(e: MouseEvent, c: SavedConnection) {
  const where = at(e);
  const move = (project: string) => void connections.patch(c, { project }).then(() => ui.notify(project ? tr(`${c.name} agora está em ${project}`, `${c.name} is now in ${project}`) : tr(`${c.name} saiu do projeto`, `${c.name} left the project`), 'ok'), (x) => ui.notify(String(x.message ?? x), 'error'));
  // After this menu closes.
  setTimeout(() => {
    tree.open(where, [
        ...projects.all.map((p) => ({ label: p, icon: p === c.project ? 'check' : 'folder', action: () => move(p) })),
        ...(c.project ? [{ label: tr('Nenhum projeto', 'No project'), icon: 'close', action: () => move('') }] : []),
        ...(projects.all.length ? ['-' as const] : []),
        { label: tr('Novo projeto…', 'New project…'), icon: 'plus', action: () => askProject(move) },
    ]);
  });
}

function askProject(then: (name: string) => unknown) {
  ui.confirm({
    title: tr('Novo projeto', 'New project'),
    body: tr('Reúne conexões, scripts, abas, tarefas e painéis que andam juntos.', 'Brings together connections, scripts, tabs, tasks and dashboards that belong together.'),
    input: { label: tr('Nome', 'Name'), value: '' },
    buttons: [{ label: tr('Criar', 'Create'), tone: 'primary', action: (name) => { try { then(projects.create(name)); } catch (x) { ui.notify((x as Error).message, 'error'); } } }],
  });
}

export function projectMenu(e: MouseEvent) {
  const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
  const now = projects.current;
  tree.open({ x: b.left, y: b.bottom + 4 }, [
      { label: tr('Todos os projetos', 'Every project'), icon: now ? 'db' : 'check', hint: String(connections.all.length), action: () => projects.open('') },
      ...projects.all.map((p) => ({ label: p, icon: p === now ? 'check' : 'folder', hint: String(connections.all.filter((c) => c.project === p).length), action: () => projects.open(p) })),
      '-',
      { label: tr('Novo projeto…', 'New project…'), icon: 'plus', action: () => askProject((n) => projects.open(n)) },
      ...(now
        ? [
            { label: tr(`Renomear ${now}…`, `Rename ${now}…`), icon: 'edit', action: () => ui.confirm({ title: tr('Renomear projeto', 'Rename project'), body: tr('A pasta dos scripts já salvos continua com o nome antigo.', 'The folder of the scripts already saved keeps the old name.'), input: { label: tr('Nome', 'Name'), value: now }, buttons: [{ label: tr('Renomear', 'Rename'), tone: 'primary', action: (to) => (to.trim() ? projects.rename(now, to).catch((x) => ui.notify(x.message, 'error')) : undefined) }] }) },
            { label: tr(`Desfazer ${now}…`, `Remove ${now}…`), icon: 'undo', action: () => ui.confirm({ title: tr(`Desfazer o projeto ${now}?`, `Remove the project ${now}?`), body: tr('As conexões e os scripts continuam aqui, sem projeto.', 'The connections and scripts stay here, without a project.'), buttons: [{ label: tr('Desfazer', 'Remove'), tone: 'danger', action: () => projects.rename(now, '').catch((x) => ui.notify(x.message, 'error')) }] }) },
          ]
        : []),
  ]);
}

function moveTo(c: SavedConnection) {
  ui.confirm({
    title: tr(`Mover ${c.name}`, `Move ${c.name}`),
    body: tr('Use / para criar pastas dentro de pastas. Um ponto (.) tira da pasta. Também dá para arrastar.', 'Use / to create folders inside folders. A dot (.) takes it out of the folder. You can also drag it.'),
    input: { label: tr('Pasta', 'Folder'), value: c.folder || '' },
    buttons: [{ label: tr('Mover', 'Move'), tone: 'primary', action: (to) => library.setFolder(c, to === '.' ? '' : to) }],
  });
}

export function folderMenu(e: MouseEvent, folder: string) {
  e.preventDefault();
  const inside = (c: SavedConnection) => c.folder === folder || !!c.folder?.startsWith(folder + '/');
  tree.open(at(e), [
      { label: tr('Nova conexão aqui', 'New connection here'), icon: 'plus', action: () => (ui.dialog = { kind: 'connection', config: { folder } }) },
      {
        label: tr('Renomear pasta…', 'Rename folder…'),
        icon: 'edit',
        action: () =>
          ui.confirm({
            title: tr('Renomear pasta', 'Rename folder'),
            body: tr('As conexões vão junto.', 'The connections go along.'),
            input: { label: tr('Nome', 'Name'), value: folder },
            buttons: [{ label: tr('Renomear', 'Rename'), tone: 'primary', action: async (to) => { for (const c of connections.all.filter(inside)) await library.setFolder(c, to + c.folder!.slice(folder.length)); } }],
          }),
      },
      { label: tr('Desfazer a pasta', 'Remove the folder'), icon: 'undo', action: async () => { for (const c of connections.all.filter(inside)) await library.setFolder(c, c.folder!.slice(folder.length).replace(/^\//, '')); } },
  ]);
}
