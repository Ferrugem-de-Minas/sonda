/** JDBC drivers, and the connections kept by DBeaver. */
import { rpc } from '../api';
import { tr } from '../lib/i18n';
import { connections } from '../state/connections.svelte';
import { drivers as state, megabytes } from '../state/drivers.svelte';
import type { DriverFile } from '../api/generated/DriverFile';
import type { DriverStatus } from '../api/generated/DriverStatus';
import type { JdbcDriver } from '../api/generated/JdbcDriver';
import { absolute, find, show, type Args, type Handler } from './bridge';
import { given, plain } from './common';

export async function driver(wanted: string): Promise<DriverStatus> {
  await state.load();
  return find(state.list, wanted, (d) => [d.id, d.name], 'driver');
}

const file = (text: string): DriverFile => {
  if (/^https:\/\//i.test(text)) return { link: text, sha256: '', size: 0 };
  if (/^[\w.-]+:[\w.-]+:[\w.-]+(:[\w.-]+)?$/.test(text)) return { maven: text, sha256: '', size: 0 };
  return { path: absolute(text), sha256: '', size: 0 };
};
const fileText = (f: DriverFile) => f.path ?? f.maven ?? f.link ?? '';

export const drivers: Record<string, Handler> = {
  list_drivers: async (a) => {
    await state.load();
    const q = String(a.search ?? '').toLowerCase();
    const list = state.list.filter((d) => (!a.installed || d.installed) && (!q || `${d.id} ${d.name} ${d.class}`.toLowerCase().includes(q)));
    if (a.properties) {
      if (list.length !== 1) throw new Error(`"properties" needs a "search" that finds one driver; it found ${list.length}`);
      return (await rpc('driverProperties', { id: list[0].id })).map((p) => show({ name: p.name, default: p.value, required: p.required || null, choices: p.choices?.join(', '), description: p.description })).join('\n') || 'The driver does not say which properties it takes.';
    }
    const line = (d: DriverStatus) => show({ id: d.id, name: d.name, address: d.url, reaches: d.kind, sql: d.dialect, installed: d.installed, comes_with_sonda: d.bundled || null, added_by_user: d.custom || null, files: d.custom ? d.files.map(fileText).join(', ') : null });
    return [`java: ${state.java ? `${state.java.version}, ${state.java.path}` : 'none; it is downloaded with the first driver'}`, ...list.map(line)].join('\n');
  },

  install_driver: async (a, call) => {
    const d = await driver(a.driver);
    if (d.installed && state.java) return 'it was already installed';
    const size = state.pending(d);
    await call.confirm(tr(`Baixar o driver ${d.name}?`, `Download the driver ${d.name}?`), [...d.files.map(fileText), ...(size ? [megabytes(size)] : []), ...(state.java ? [] : [tr('O Java vem junto, porque não há um neste computador.', 'Java comes along, as this computer has none.')])], tr('Baixar', 'Download'));
    await state.install(d.id);
    call.done(tr(`Driver ${d.name} instalado`, `Driver ${d.name} installed`));
    return 'installed';
  },

  save_driver: async (a, call) => {
    const old = a.driver ? await driver(a.driver) : null;
    if (old && !old.custom) throw new Error(`"${old.name}" comes with Sonda; create another one without "driver"`);
    const base: JdbcDriver = old ? plain(old) : { id: '', name: '', dialect: 'ansi', kind: 'server', class: '', url: '', port: null, database: null, files: [], custom: true };
    const next: JdbcDriver = { ...base, ...given({ name: a.name, class: a.class, url: a.url, port: a.port, kind: a.reaches, dialect: a.sql, files: a.files?.map(file) }) };
    delete (next as Args).installed;
    if (!next.name) throw new Error('missing "name"');
    if (!next.files.length) throw new Error('missing "files"');
    const jars = next.files.flatMap((f) => (f.path ? [f.path] : []));
    if (!next.class && jars.length) next.class = (await rpc('driverClasses', { jars }))[0] ?? '';
    await call.confirm(old ? tr(`Mudar o driver ${old.name}?`, `Change the driver ${old.name}?`) : tr(`Adicionar o driver ${next.name}?`, `Add the driver ${next.name}?`), [tr('O driver é um programa: ele roda neste computador quando você conectar.', 'A driver is a program: it runs on this computer when you connect.'), ...next.files.map(fileText), next.class || tr('A classe é a que o arquivo indicar.', 'The class is the one the file names.')], tr('Salvar', 'Save'));
    const saved = await state.save(next);
    call.done(tr(`Driver ${saved.name} salvo`, `Driver ${saved.name} saved`));
    return `saved ${saved.id}, class ${saved.class || 'read from the file when it connects'}`;
  },

  delete_driver: async (a, call) => {
    const d = await driver(a.driver);
    if (d.bundled) throw new Error(`"${d.name}" comes with Sonda and can't be deleted`);
    const users = connections.all.filter((c) => c.jdbc?.driver === d.id).map((c) => c.name);
    await call.confirm(
      d.custom ? tr(`Excluir o driver ${d.name}?`, `Delete the driver ${d.name}?`) : tr(`Apagar os arquivos de ${d.name}?`, `Delete the files of ${d.name}?`),
      [d.custom ? (users.length ? tr(`Estas conexões param de funcionar: ${users.join(', ')}.`, `These connections will stop working: ${users.join(', ')}.`) : tr('Nenhuma conexão usa este driver.', 'No connection uses this driver.')) : tr('O Sonda baixa de novo quando uma conexão precisar.', 'Sonda downloads them again when a connection needs them.')],
      tr('Excluir', 'Delete'),
    );
    await (d.custom ? state.remove(d.id) : state.removeFiles(d.id));
    call.done(tr(`Driver ${d.name} excluído`, `Driver ${d.name} deleted`));
    return d.custom ? 'deleted' : 'its files were deleted; it stays in the list';
  },

  import_dbeaver: async (a, call) => {
    const folder = a.folder ? absolute(a.folder) : null;
    const found = await rpc('dbeaverConnections', { folder });
    const line = (c: (typeof found)[number]) => show({ id: c.id, name: c.name, database: c.database, address: c.address, folder: c.folder, password: c.hasPassword, problem: c.problem });
    if (!a.connections) return found.map(line).join('\n') || 'No DBeaver connections were found.';
    const list = (a.connections as string[]).map((w) => find(found, w, (c) => [c.id, c.name], 'DBeaver connection'));
    const bad = list.find((c) => c.problem);
    if (bad) throw new Error(`"${bad.name}": ${bad.problem}`);
    const passwords = a.passwords ?? true;
    await call.confirm(tr(`Trazer ${list.length} conexões do DBeaver?`, `Bring ${list.length} connections from DBeaver?`), [...list.map((c) => `${c.name} (${c.address})`), passwords ? tr('As senhas salvas vêm junto.', 'The saved passwords come along.') : tr('As senhas não vêm.', "The passwords don't come.")], tr('Trazer', 'Bring'));
    const saved = await rpc('importDbeaver', { folder, ids: list.map((c) => c.id), passwords });
    await connections.load();
    call.done(tr(`${saved.length} conexões do DBeaver`, `${saved.length} connections from DBeaver`), async () => {
      for (const c of saved) await connections.remove(c.id);
      return true;
    });
    return `brought: ${saved.map((c) => c.name).join(', ')}`;
  },
};
