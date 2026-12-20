import { rpc } from '../api';
import { tr } from '../lib/i18n';
import { app } from '../state/app.svelte';
import type { ConnectionConfig, Dialect, SavedConnection } from '../api/types';
import { absolute, restore, show, type Args, type Call, type Field, type Handler } from './bridge';
import { connection, given, label, message, open, plain } from './common';

const PORT: Record<Dialect, number | null> = { postgres: 5432, mysql: 3306, sqlite: null, clickhouse: 8123 };

/** The saved connection as it is written back: an empty password keeps the saved one. */
const config = ({ hasPassword: _, hasSshSecret: __, ...c }: SavedConnection): ConnectionConfig => plain(c);
const current = async (id: string) => config((await rpc('listConnections')).find((c) => c.id === id)!);

function apply(base: ConnectionConfig, a: Args): ConnectionConfig {
  const c: ConnectionConfig = {
    ...base,
    ...given({ name: a.name, host: a.host, port: a.port, database: a.database, user: a.user, sslMode: a.ssl_mode, file: a.file && absolute(a.file), color: a.color, readOnly: a.read_only, savePassword: a.save_password, noPassword: a.no_password }),
  };
  if (a.ssh) {
    const same = base.ssh?.host === a.ssh.host && (a.ssh.port ?? 22) === (base.ssh?.port ?? 22);
    c.ssh = a.ssh.host
      ? { host: a.ssh.host, port: a.ssh.port ?? 22, user: a.ssh.user ?? (same ? base.ssh!.user : ''), keyFile: a.ssh.key_file ? absolute(a.ssh.key_file) : null, password: null, passphrase: null, hostKey: same ? base.ssh!.hostKey : null }
      : null;
  }
  if (c.driver === 'sqlite' && !c.file) throw new Error('missing "file"');
  if (!c.name.trim()) throw new Error('the name is empty');
  return c;
}

const describe = (c: ConnectionConfig) => [
  c.driver === 'sqlite' ? String(c.file) : `${c.driver}: ${c.user ? `${c.user}@` : ''}${c.host}:${c.port ?? ''}${c.database ? `/${c.database}` : ''}`,
  ...(c.ssh ? [`SSH: ${c.ssh.user ? `${c.ssh.user}@` : ''}${c.ssh.host}:${c.ssh.port ?? 22}`] : []),
];

/** The passwords this connection needs, typed in the window. */
async function secrets(c: ConnectionConfig, database: boolean, ssh: boolean, title: string, call: Call): Promise<ConnectionConfig> {
  const fields: Field[] = [];
  if (database) fields.push({ key: 'password', label: tr('Senha do banco', 'Database password'), secret: true, optional: true });
  if (ssh && c.ssh) fields.push({ key: 'ssh', label: c.ssh.keyFile ? tr('Senha da chave SSH', 'SSH key passphrase') : tr('Senha do SSH', 'SSH password'), secret: true, optional: true });
  if (!fields.length) return c;
  const v = await call.ask(title, describe(c), tr('Salvar', 'Save'), fields);
  return {
    ...c,
    password: v.password || null,
    ssh: c.ssh && { ...c.ssh, ...(c.ssh.keyFile ? { passphrase: v.ssh || null } : { password: v.ssh || null }) },
  };
}

const text = (c: SavedConnection) =>
  show({
    id: c.id, name: c.name, driver: c.driver, host: c.driver === 'sqlite' ? null : c.host, port: c.port, database: c.database, user: c.user, file: c.file, ssl_mode: c.driver === 'sqlite' ? null : c.sslMode,
    color: c.color, read_only: c.readOnly, saved_in_this_computer: c.hasPassword, no_password: c.noPassword || null, ssh: c.ssh && { host: c.ssh.host, port: c.ssh.port, user: c.ssh.user, key_file: c.ssh.keyFile },
    open: !!app.servers[c.id], version: app.servers[c.id]?.version,
  });

export const connections: Record<string, Handler> = {
  list_connections: async () => app.connections.map(text).join('\n') || 'There are no connections yet; use create_connection.',

  create_connection: async (a, call) => {
    const base: ConnectionConfig = { id: '', name: '', driver: a.driver, host: 'localhost', port: PORT[a.driver as Dialect], database: '', user: '', password: null, savePassword: true, sslMode: a.driver === 'clickhouse' ? 'disable' : 'prefer', file: null, color: null, readOnly: false, ssh: null };
    let c = apply(base, a);
    if (c.driver !== 'sqlite') c = await secrets(c, a.ask_password !== false && !c.noPassword, true, tr(`Criar a conexão ${c.name}`, `Create the connection ${c.name}`), call);
    const saved = await app.saveConnection(c);
    const after = await current(saved.id);
    call.done(tr(`Conexão "${saved.name}" criada`, `Connection "${saved.name}" created`), restore(() => current(saved.id).catch(() => null), after, () => app.deleteConnection(saved.id)));
    try {
      const info = await rpc('testConnection', c.password || c.ssh ? { ...c, id: saved.id } : await current(saved.id));
      return `created ${saved.id}. It works: ${info.version}`;
    } catch (e) {
      return `created ${saved.id}, but the test failed: ${message(e)}`;
    }
  },

  edit_connection: async (a, call) => {
    const c = connection(a.connection);
    const before = config(c);
    let next = apply(before, a);
    const moved = describe(next).join() !== describe(before).join();
    const unlocked = before.readOnly && !next.readOnly;
    const typePassword = !!a.change_password && !next.noPassword;
    if (typePassword || a.ssh?.host) next = await secrets(next, typePassword, !!a.ssh?.host, tr(`Mudar a conexão ${c.name}`, `Change the connection ${c.name}`), call);
    // The saved password goes to whatever server is here, and read-only is what protects production.
    if (moved || unlocked) {
      await call.confirm(
        tr(`Mudar a conexão ${c.name}?`, `Change the connection ${c.name}?`),
        [...(moved ? [tr(`Passa a usar: ${describe(next).join(', ')}`, `It will use: ${describe(next).join(', ')}`)] : []), ...(unlocked ? [tr('Deixa de ser somente leitura.', 'It will no longer be read-only.')] : [])],
        tr('Mudar', 'Change'),
      );
    }
    await app.saveConnection(next);
    const after = await current(c.id);
    call.done(tr(`Conexão "${next.name}" alterada`, `Connection "${next.name}" changed`), restore(() => current(c.id), after, () => app.saveConnection(before)));
    const now = connection(c.id);
    const missing = now.driver !== 'sqlite' && now.savePassword && !now.hasPassword && !now.noPassword;
    return text(now) + (missing ? '\nNo password is saved yet: use change_password so the user types it, or no_password if this user has none.' : '');
  },

  delete_connections: async (a, call) => {
    const list = [...new Set((a.connections as string[]).map(connection))];
    await call.confirm(
      list.length === 1 ? tr(`Excluir a conexão ${list[0].name}?`, `Delete the connection ${list[0].name}?`) : tr(`Excluir ${list.length} conexões?`, `Delete ${list.length} connections?`),
      [...list.map(label), tr('Os favoritos e as tarefas delas também saem. Os bancos continuam como estão.', 'Their favorites and tasks go too. The databases stay as they are.')],
      tr('Excluir', 'Delete'),
    );
    for (const c of list) {
      await app.deleteConnection(c.id);
      call.done(tr(`Conexão "${c.name}" excluída`, `Connection "${c.name}" deleted`));
    }
    await Promise.all([app.loadTasks(), app.loadFavorites()]);
    return `deleted: ${list.map((c) => c.name).join(', ')}`;
  },

  test_connection: async (a, call) => {
    const c = connection(a.connection);
    let cfg = config(c);
    if (app.needsPassword(c.id)) cfg = await secrets(cfg, true, false, tr(`Testar a conexão ${c.name}`, `Test the connection ${c.name}`), call);
    const info = await rpc('testConnection', cfg);
    return `it works: ${info.version}, database ${info.database || '-'}, user ${info.user || '-'}`;
  },

  connect: async (a, call) => {
    const c = await open(a.connection, call);
    const s = app.servers[c.id];
    return `connected to "${c.name}": ${s.version}, database ${s.database || '-'}, user ${s.user || '-'}${c.readOnly ? ', read-only' : ''}`;
  },

  disconnect: async (a) => {
    const c = connection(a.connection);
    if (!app.servers[c.id]) return 'it was not connected';
    await app.disconnect(c.id);
    return 'disconnected';
  },
};
