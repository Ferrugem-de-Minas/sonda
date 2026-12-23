/** Extensions made by other people. */
import { tr } from '../lib/i18n';
import { brings, extensions } from '../state/extensions.svelte';
import type { Extension } from '../api/generated/Extension';
import { find, show, type Handler } from './bridge';
import { connection, open } from './common';

async function extension(wanted: string): Promise<Extension> {
  await extensions.load();
  return find(extensions.list, wanted, (e) => [e.id, e.manifest?.name ?? e.id], 'extension');
}
const text = (e: Extension) => show({ id: e.id, name: e.manifest?.name, version: e.manifest?.version, author: e.manifest?.author || null, on: e.enabled, source: e.source, problem: e.problem, permissions: e.manifest?.permissions, commands: e.manifest?.commands.map((c) => `${c.id} (${c.on}): ${c.title}`), themes: e.manifest?.themes.map((t) => `${e.id}.${t.id}`), snippets: e.manifest?.snippets.map((s) => s.prefix), drivers: e.manifest?.drivers.map((d) => d.id) });

export const extensionTools: Record<string, Handler> = {
  list_extensions: async () => (await extensions.load(), extensions.list.map(text).join('\n') || 'There are no extensions; use edit_extension to install one.'),

  edit_extension: async (a, call) => {
    if (a.action === 'install') {
      if (!a.source) throw new Error('missing "source"');
      await call.confirm(tr('Instalar esta extensão?', 'Install this extension?'), [a.source, tr('Ela chega desligada.', 'It arrives turned off.')], tr('Instalar', 'Install'));
      const e = await extensions.install(a.source);
      call.done(tr(`Extensão ${e.id} instalada`, `Extension ${e.id} installed`));
      return `installed, turned off; use turn_on\n${text(e)}`;
    }
    if (!a.extension) throw new Error('missing "extension"');
    const e = await extension(a.extension);
    const name = e.manifest?.name ?? e.id;
    if (a.action === 'turn_on') {
      if (e.problem) throw new Error(e.problem);
      await call.confirm(tr(`Ligar ${name}?`, `Turn ${name} on?`), brings(e), tr('Ligar', 'Turn on'));
      await extensions.turn(e.id, true);
    } else if (a.action === 'turn_off') await extensions.turn(e.id, false);
    else {
      await call.confirm(tr(`Remover ${name}?`, `Remove ${name}?`), [e.source], tr('Remover', 'Remove'));
      await extensions.remove(e.id);
    }
    call.done(`${tr('Extensão', 'Extension')} ${name}: ${{ turn_on: tr('ligada', 'on'), turn_off: tr('desligada', 'off'), remove: tr('removida', 'removed') }[a.action as string]}`);
    return 'done';
  },

  run_extension: async (a, call) => {
    const e = await extension(a.extension);
    if (!e.enabled) throw new Error(`${e.id} is off; use edit_extension with turn_on`);
    const c = find(e.manifest!.commands, a.command, (x) => [x.id, x.title], 'command');
    const conn = await open(a.connection, call);
    if (c.on === 'table' && !a.table) throw new Error('missing "table"');
    if (c.on === 'result') throw new Error('this command works on a result on the screen: the user has to choose it in the Export menu');
    if (!extensions.commands(c.on, connection(conn.id)).some((x) => x.command === c || x.command.id === c.id)) throw new Error(`the command does not work in ${conn.name}`);
    const notes: string[] = [];
    const key = `${e.id}.${c.id}`;
    call.onCancel(() => extensions.running[key]?.());
    await extensions.start(e.id, c.id, { connId: conn.id, schema: a.schema ?? null, table: a.table, sql: a.sql }, (t) => notes.push(t));
    call.done(tr(`${e.manifest!.name}: ${c.title}`, `${e.manifest!.name}: ${c.title}`));
    return notes.join('\n') || 'done';
  },
};
