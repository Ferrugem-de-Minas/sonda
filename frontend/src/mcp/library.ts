import { rpc } from '../api';
import { around, lineDiff } from '../lib/lineDiff';
import { git } from '../state/git.svelte';
import { tr } from '../lib/i18n';
import { connections } from '../state/connections.svelte';
import { library } from '../state/library.svelte';
import { projects } from '../state/projects.svelte';
import { tasks } from '../state/tasks.svelte';
import { ui } from '../state/ui.svelte';
import { workspace } from '../state/workspace.svelte';
import type { ScriptInfo } from '../api/generated/ScriptInfo';
import type { Task } from '../api/generated/Task';
import type { TaskJob } from '../api/generated/TaskJob';
import { absolute, find, hideText, restore, show, type Args, type Call, type Handler } from './bridge';
import { connection, label, noHidden, object, open, plain, sqlItem } from './common';

const connName = (id: string | null | undefined) => connections.get(id)?.name ?? null;

async function script(path: string): Promise<ScriptInfo> {
  const wanted = path.replace(/\.sql$/i, '');
  return find(await rpc('listScripts'), wanted, (s) => [s.path.replace(/\.sql$/i, ''), s.name], 'script');
}
const readIf = (path: string) => rpc('readScript', { path }).catch(() => null);

/** The text as the app has it: an open tab writes its script a moment after typing. */
async function settle(path: string) {
  for (const t of workspace.tabs) if (t.kind === 'sql' && t.scriptPath === path) await library.flushScript(t);
}

async function write(path: string, text: string, connId?: string) {
  const info = await rpc('saveScript', { path, text, connId });
  for (const t of workspace.tabs) if (t.kind === 'sql' && t.scriptPath === path) [t.sql, t.savedText] = [text, text];
  await library.loadScripts();
  return info;
}

const task = async (wanted: string): Promise<Task> => find(await rpc('listTasks'), wanted, (t) => [t.id, t.name], 'task');

function jobText(job: TaskJob): string {
  if (job.export) return `export ${connName(job.export.id)} as ${job.export.format}: ${job.export.sql}`;
  if (job.backup) return `backup ${connName(job.backup.id)}, ${job.backup.schema}${job.backup.tables.length ? ` (${job.backup.tables.join(', ')})` : ''}`;
  const c = job.copy!;
  return `copy ${c.tables.join(', ')} from ${connName(c.sourceId)}, ${c.sourceSchema} to ${connName(c.targetId)}, ${c.targetSchema} (${c.mode ?? 'create'})`;
}

async function jobOf(a: Args, call: Call): Promise<TaskJob | null> {
  if ([a.export, a.backup, a.copy].filter(Boolean).length > 1) throw new Error('use only one of "export", "backup" and "copy"');
  const none = { export: null, backup: null, copy: null };
  if (a.export) {
    const c = connection(a.export.connection);
    noHidden(a.export.sql);
    if (!(await rpc('onlyReads', { sql: a.export.sql, dialect: c.driver }))) throw new Error('the query of an export must only read');
    return { ...none, export: { id: c.id, sql: a.export.sql, schema: a.export.schema ?? null, format: a.export.format, table: null } };
  }
  if (a.backup) {
    const b = a.backup;
    return { ...none, backup: { id: connection(b.connection).id, schema: b.schema, tables: b.tables ?? [], structure: b.structure ?? true, data: b.data ?? true, code: b.code ?? true, drop: !!b.drop_first } };
  }
  if (a.copy) {
    const k = a.copy;
    const src = await open(k.source, call);
    for (const t of k.tables) await object(src, k.source_schema, t);
    return { ...none, copy: { sourceId: src.id, sourceSchema: k.source_schema, tables: k.tables, targetId: connection(k.target).id, targetSchema: k.target_schema, mode: k.mode ?? 'create' } };
  }
  return null;
}

const when = (ms: number) => new Date(ms).toLocaleString('sv').slice(0, 16);

/** Without "project", the one on screen; an empty name is the whole folder. */
function place(wanted?: string): string {
  if (wanted === undefined) return projects.current;
  return wanted && find(projects.all, wanted, (p) => [p], 'project');
}

export const libraryTools: Record<string, Handler> = {
  view_versions: async (a) => {
    const project = place(a.project);
    const s = await git.refresh(project);
    if (!s.version) throw new Error('Git is not installed on this computer');
    if (s.folder === null) return 'These scripts have no versions yet; use edit_versions with "start".';
    if (a.path) {
      const files = s.files.find((f) => f.path === a.path);
      const t = await rpc('gitDiff', { project, path: a.path, oldPath: files?.oldPath ?? null, commit: a.version ?? null });
      return hideText(around(lineDiff(t.before, t.after)).map((l) => (l.kind === 'gap' ? `... ${l.text} equal lines` : `${l.kind === 'add' ? '+' : l.kind === 'del' ? '-' : ' '}${l.text}`)).join('\n')) || 'the text is the same';
    }
    const [log, branches] = await Promise.all([rpc('gitLog', { project, limit: a.limit ?? 20, path: null }), rpc('gitBranches', { project })]);
    return [
      show({ branch: s.branch, branches, server: s.remote, to_send: s.ahead, to_receive: s.behind, author: s.author, scripts_folder: s.folder || 'all' }),
      s.files.length ? `Changed since the last version:\n${s.files.map((f) => `${f.change} ${f.oldPath ? `${f.oldPath} -> ` : ''}${f.path}`).join('\n')}` : 'Nothing changed since the last version.',
      ...(log.length ? [`History:\n${log.map((c) => `${c.id.slice(0, 12)} ${new Date(c.at).toLocaleString('sv')} ${c.author}: ${c.message}\n  ${c.files.join(', ')}`).join('\n')}`] : []),
    ].join('\n\n');
  },

  edit_versions: async (a, call) => {
    const project = place(a.project);
    const s = await git.refresh(project);
    const where = project || tr('todos os scripts', 'every script');
    const paths: string[] = a.paths ?? s.files.map((f) => f.path);
    const wrong = paths.find((p) => !s.files.some((f) => f.path === p));
    if (wrong && ['save', 'undo'].includes(a.action)) throw new Error(`${wrong} did not change; use the paths view_versions shows`);
    switch (a.action) {
      case 'start':
        if (a.server) await call.confirm(tr('Trazer este repositório?', 'Bring this repository?'), [where, a.server], tr('Trazer', 'Bring'));
        await git.start(project, a.server ?? null);
        break;
      case 'save':
        if (!paths.length) throw new Error('nothing changed since the last version');
        if (!a.message?.trim()) throw new Error('missing "message"');
        if (!s.author) throw new Error('Git does not know who signs the versions: the user has to write their name and email in the Versions tab');
        noHidden(a.message);
        await git.commit(project, a.message, paths);
        break;
      case 'undo':
        if (!paths.length) throw new Error('nothing changed since the last version');
        await call.confirm(tr('Voltar à última versão?', 'Go back to the last version?'), [tr('O que mudou nestes arquivos se perde, e os novos são apagados.', 'What changed in these files is lost, and the new ones are deleted.'), paths.join('\n')], tr('Desfazer', 'Undo'));
        await git.discard(project, paths);
        break;
      case 'server':
        await call.confirm(tr('Mudar o servidor das versões?', 'Change the server of the versions?'), [where, a.server || tr('nenhum', 'none')], tr('Mudar', 'Change'));
        await git.setup(project, { remote: a.server ?? '' });
        break;
      case 'branch':
        if (!a.branch) throw new Error('missing "branch"');
        await git.switch(project, a.branch, !(await rpc('gitBranches', { project })).includes(a.branch));
        break;
      default: {
        if (!s.remote) throw new Error('there is no server; use "server" first');
        const push = a.action === 'send';
        if (push) await call.confirm(tr('Enviar as versões?', 'Send the versions?'), [where, `${s.branch} → ${s.remote}`, tr(`${s.ahead || 'Todas as'} versões`, `${s.ahead || 'All the'} versions`)], tr('Enviar', 'Send'));
        const clash = await git.sync(project, push ? 'push' : 'pull', a.prefer ?? null);
        if (clash) throw new Error(`both sides changed the same lines of ${clash.join(', ')}; nothing was changed. Ask the user what stays and use "prefer"`);
      }
    }
    call.done(tr(`Versões de ${where}: ${{ start: 'começo', save: 'nova versão', undo: 'desfeito', server: 'servidor', branch: `ramo ${a.branch}`, send: 'enviadas', receive: 'recebidas' }[a.action as string]}`, `Versions of ${where}: ${a.action}`));
    return 'done';
  },

  list_scripts: async (a) => {
    const list = (await rpc('listScripts')).filter((s) => !a.search || s.path.toLowerCase().includes(a.search.toLowerCase()));
    return list.map((s) => `${s.path}${s.favorite ? ' [favorite]' : ''}${s.connId ? ` (${connName(s.connId) ?? 'deleted connection'})` : ''}, ${s.size} bytes, ${when(s.modified)}`).join('\n') || 'No scripts found.';
  },

  read_script: async (a) => {
    const s = await script(a.path);
    await settle(s.path);
    return hideText(await rpc('readScript', { path: s.path }));
  },

  save_script: async (a, call) => {
    noHidden(a.text);
    const path = /\.sql$/i.test(a.path) ? a.path : `${a.path}.sql`;
    const connId = a.connection && connection(a.connection).id;
    await settle(path);
    const before = await readIf(path);
    await write(path, a.text, connId);
    call.done(
      before === null ? tr(`Script ${path} criado`, `Script ${path} created`) : tr(`Script ${path} alterado`, `Script ${path} changed`),
      restore(() => readIf(path), a.text, async () => {
        if (before === null) await library.deleteScript(await script(path));
        else await write(path, before);
      }),
    );
    return before === null ? `created ${path}` : `saved ${path}`;
  },

  edit_script: async (a, call) => {
    const s = await script(a.path);
    let path = s.path;
    if (a.new_path) {
      const r = await rpc('renameScript', { from: s.path, to: a.new_path });
      path = r.path;
      for (const t of workspace.tabs) if (t.kind === 'sql' && t.scriptPath === s.path) [t.scriptPath, t.title] = [r.path, r.name];
    }
    const meta = { favorite: a.favorite as boolean | undefined, connId: a.connection && connection(a.connection).id };
    if (meta.favorite !== undefined || meta.connId) await rpc('setScriptMeta', { path, ...meta });
    await library.loadScripts();
    const seen = async () => (await rpc('listScripts')).filter((x) => x.path === path).map((x) => [x.path, x.favorite, x.connId]);
    call.done(
      tr(`Script ${s.path} alterado`, `Script ${s.path} changed`),
      restore(seen, await seen(), async () => {
        if (path !== s.path) await library.renameScript(await script(path), s.path);
        await rpc('setScriptMeta', { path: s.path, favorite: s.favorite, connId: s.connId ?? undefined });
        await library.loadScripts();
      }),
    );
    return `saved ${path}`;
  },

  delete_scripts: async (a, call) => {
    const list = await Promise.all((a.paths as string[]).map(script));
    await call.confirm(list.length === 1 ? tr('Excluir este script?', 'Delete this script?') : tr(`Excluir ${list.length} scripts?`, `Delete ${list.length} scripts?`), list.map((s) => s.path), tr('Excluir', 'Delete'));
    for (const s of list) {
      await settle(s.path);
      const text = await rpc('readScript', { path: s.path });
      await rpc('deleteScript', { path: s.path });
      for (const t of workspace.tabs) if (t.kind === 'sql' && t.scriptPath === s.path) [t.scriptPath, t.savedText] = [null, ''];
      call.done(tr(`Script ${s.path} excluído`, `Script ${s.path} deleted`), restore(() => readIf(s.path), null, async () => {
        await write(s.path, text, s.connId ?? undefined);
        if (s.favorite) await rpc('setScriptMeta', { path: s.path, favorite: true });
      }));
    }
    await library.loadScripts();
    return `deleted: ${list.map((s) => s.path).join(', ')}`;
  },

  list_favorites: async () => (await rpc('listFavorites')).map((f) => `${connName(f.connId) ?? f.connId}: ${f.kind} ${f.schema}.${f.name}`).join('\n') || 'There are no favorites.',

  set_favorite: async (a, call) => {
    const c = await open(a.connection, call);
    const { name, kind } = await object(c, a.schema, a.name);
    if (library.isFavorite(c.id, a.schema, name) === a.on) return a.on ? 'it is already a favorite' : 'it is not a favorite';
    const set = async (on: boolean) => void (library.favorites = await rpc('setFavorite', { favorite: { connId: c.id, schema: a.schema, name, kind }, on }));
    await set(a.on);
    call.done(a.on ? tr(`${name} fixada`, `${name} pinned`) : tr(`${name} não está mais fixada`, `${name} unpinned`), restore(async () => library.isFavorite(c.id, a.schema, name), a.on, () => set(!a.on)));
    return a.on ? 'added' : 'removed';
  },

  list_tasks: async () => {
    const list = await rpc('listTasks');
    const one = (t: Task) =>
      hideText([`${t.id} ${t.name}${t.everyMinutes ? `, every ${t.everyMinutes} min` : ''}`, `  ${jobText(t.job)}`, ...(t.folder ? [`  to ${t.folder}/${t.fileName}`] : []), ...t.runs.slice(0, 3).map((r) => `  ${when(r.at)} ${r.ok ? 'ok' : 'failed'}${r.scheduled ? ' (scheduled)' : ''}: ${r.message}`)].join('\n'));
    return list.map(one).join('\n') || 'There are no tasks.';
  },

  save_task: async (a, call) => {
    const before = a.task ? plain(await task(a.task)) : null;
    const job = (await jobOf(a, call)) ?? before?.job;
    if (!job) throw new Error('missing "export", "backup" or "copy"');
    const next: Task = {
      id: before?.id ?? '', name: a.name ?? before?.name ?? '', job, folder: a.folder !== undefined ? absolute(a.folder) : (before?.folder ?? ''),
      fileName: a.file_name ?? before?.fileName ?? `${(a.name ?? 'task').replace(/[\\/:*?"<>|]+/g, '-')}-{data}_{hora}.${job.backup ? 'sql' : job.export?.format === 'markdown' ? 'md' : (job.export?.format ?? 'csv')}`,
      everyMinutes: a.every_minutes === undefined ? (before?.everyMinutes ?? null) : a.every_minutes || null, runs: [],
    };
    if (!next.name.trim()) throw new Error('missing "name"');
    if (!job.copy && !next.folder) throw new Error('missing "folder"');
    const ids = [job.export?.id, job.backup?.id, job.copy?.sourceId, job.copy?.targetId].filter((x): x is string => !!x);
    await call.confirm(
      before ? tr(`Mudar a tarefa ${before.name}?`, `Change the task ${before.name}?`) : tr(`Criar a tarefa ${next.name}?`, `Create the task ${next.name}?`),
      [
        ...new Set(ids.map((id) => label(connections.get(id)!))),
        sqlItem(jobText(job)),
        ...(job.copy?.mode === 'replace' ? [tr('A cada vez, apaga antes as linhas que estão no destino.', 'Each time, it deletes the rows at the target first.')] : []),
        ...(job.copy ? [] : [`${next.folder}/${next.fileName}`]),
        next.everyMinutes ? tr(`Roda sozinha a cada ${next.everyMinutes} minutos, com o app aberto.`, `Runs by itself every ${next.everyMinutes} minutes, while the app is open.`) : tr('Só roda quando alguém pedir.', 'Only runs when someone asks.'),
      ],
      tr('Salvar', 'Save'),
    );
    const saved = plain(await tasks.save(next));
    const seen = async () => (await rpc('listTasks')).filter((t) => t.id === saved.id).map((t) => ({ ...t, runs: [] }));
    call.done(tr(`Tarefa "${saved.name}" salva`, `Task "${saved.name}" saved`), restore(seen, [{ ...saved, runs: [] }], () => (before ? tasks.save(before) : tasks.remove(saved.id))));
    return `saved ${saved.id}`;
  },

  run_task: async (a, call) => {
    const t = await task(a.task);
    if (tasks.running[t.id]) throw new Error('it is already running');
    const copy = t.job.copy;
    if (copy) await call.confirm(tr(`Rodar a tarefa ${t.name}?`, `Run the task ${t.name}?`), [jobText(t.job), label(connections.get(copy.targetId)!)], tr('Rodar', 'Run'));
    for (const id of [t.job.export?.id, t.job.backup?.id, copy?.sourceId, copy?.targetId]) if (id) await open(id, call);
    await tasks.load();
    const r = await tasks.run(t.id);
    if (!r) throw new Error(ui.toast?.text ?? 'the task did not run');
    if (!r.ok) throw new Error(r.message);
    call.done(tr(`Tarefa "${t.name}" rodada`, `Task "${t.name}" run`));
    return `${r.message}${r.file ? ` ${r.file}` : ''}`;
  },

  delete_tasks: async (a, call) => {
    const list = await Promise.all((a.tasks as string[]).map(task));
    await call.confirm(list.length === 1 ? tr(`Excluir a tarefa ${list[0].name}?`, `Delete the task ${list[0].name}?`) : tr(`Excluir ${list.length} tarefas?`, `Delete ${list.length} tasks?`), [...list.map((t) => t.name), tr('Os arquivos já gerados ficam.', 'The files already made stay.')], tr('Excluir', 'Delete'));
    for (const t of list) {
      await rpc('deleteTask', { id: t.id });
      // It comes back with the same id, without the history of runs.
      call.done(tr(`Tarefa "${t.name}" excluída`, `Task "${t.name}" deleted`), restore(async () => (await rpc('listTasks')).some((x) => x.id === t.id), false, () => tasks.save(plain(t))));
    }
    await tasks.load();
    return `deleted: ${list.map((t) => t.name).join(', ')}`;
  },
};
