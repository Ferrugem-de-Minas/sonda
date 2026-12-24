import { traits } from '../lib/traits';
import { rpc } from '../api';
import { tr } from '../lib/i18n';
import { DEFAULT_PORT } from '../lib/dialects.svelte';
import { connections } from '../state/connections.svelte';
import { library } from '../state/library.svelte';
import { projects } from '../state/projects.svelte';
import { tasks } from '../state/tasks.svelte';
import type { ConnectionConfig, Dialect, SavedConnection } from '../api/types';
import { absolute, hide, hideText, restore, show, type Args, type Call, type Field, type Handler } from './bridge';
import { driver } from './drivers';
import { connection, given, label, message, open, plain } from './common';


/** The saved connection as it is written back: an empty password keeps the saved one. */
const config = ({ hasPassword: _, hasSshSecret: __, hasProxySecret: ___, ...c }: SavedConnection): ConnectionConfig => plain(c);
const current = async (id: string) => config((await rpc('listConnections')).find((c) => c.id === id)!);

async function apply(base: ConnectionConfig, a: Args): Promise<ConnectionConfig> {
  const c: ConnectionConfig = {
    ...base,
    ...given({ project: a.project?.trim(), folder: a.folder, environment: a.environment, initSql: a.init_sql, keepAlive: a.keep_alive, manualCommit: a.manual_commit }),
    ...given({ name: a.name, host: a.host, port: a.port, database: a.database, user: a.user, sslMode: a.ssl_mode, file: a.file && absolute(a.file), color: a.color, readOnly: a.read_only, savePassword: a.save_password, noPassword: a.no_password }),
  };
  if (a.ssh) {
    const same = base.ssh?.host === a.ssh.host && (a.ssh.port ?? 22) === (base.ssh?.port ?? 22);
    c.ssh = a.ssh.host
      ? { host: a.ssh.host, port: a.ssh.port ?? 22, user: a.ssh.user ?? (same ? base.ssh!.user : ''), keyFile: a.ssh.key_file ? absolute(a.ssh.key_file) : null, password: null, passphrase: null, hostKey: same ? base.ssh!.hostKey : null, agent: !!a.ssh.agent, jump: a.ssh.jump ? { host: a.ssh.jump.host, port: a.ssh.jump.port ?? 22, user: a.ssh.jump.user ?? '', hostKey: base.ssh?.jump?.host === a.ssh.jump.host ? (base.ssh!.jump!.hostKey ?? null) : null } : null }
      : null;
  }
  if (a.ssl) {
    const file = (k: 'ca' | 'cert' | 'key') => (a.ssl[k] === undefined ? (base.ssl?.[k] ?? '') : a.ssl[k] && absolute(a.ssl[k]));
    c.ssl = { ca: file('ca'), cert: file('cert'), key: file('key') };
    if (!c.ssl.cert !== !c.ssl.key) throw new Error('"cert" and "key" go together');
    if (!c.ssl.ca && !c.ssl.cert) c.ssl = null;
  }
  if (a.proxy) c.proxy = a.proxy.host ? { kind: a.proxy.kind ?? 'socks5', host: a.proxy.host, port: a.proxy.port ?? (a.proxy.kind === 'http' ? 8080 : 1080), user: a.proxy.user ?? '', password: null } : null;
  if (a.join || a.jdbc_driver || a.url !== undefined || a.properties) {
    const d = await driver(a.join ? 'trevo' : (a.jdbc_driver ?? base.jdbc?.driver ?? ''));
    c.driver = d.dialect;
    const same = base.jdbc?.driver === d.id ? base.jdbc : null;
    if (!same && a.port === undefined) c.port = d.port ?? null;
    c.jdbc = { driver: d.id, url: a.url === undefined ? (same?.url ?? null) : a.url || null, properties: { ...same?.properties, ...a.properties }, kerberos: same?.kerberos ?? null, sources: same?.sources ?? [] };
    for (const [k, v] of Object.entries(c.jdbc.properties)) if (v === '') delete c.jdbc.properties[k];
    if (a.join) {
      c.jdbc.sources = a.join.map((j: Args) => ({ alias: j.alias, connectionId: connection(j.connection).id, writable: !!j.writable }));
      const names = c.jdbc.sources!.map((s) => s.alias);
      const bad = names.find((n, i) => !/^[a-z][a-z0-9_]*$/i.test(n) || names.indexOf(n) !== i);
      if (bad !== undefined) throw new Error(`"${bad}" can't be an alias: use different names with letters, numbers and _`);
      c.noPassword = true;
    }
  }
  if (a.kerberos) {
    if (!c.jdbc) throw new Error('Kerberos needs a JDBC driver; for PostgreSQL use jdbc_driver "postgresql"');
    const k = a.kerberos;
    c.jdbc.kerberos = k.enabled === false ? null : { principal: k.principal ?? '', keytab: k.keytab ? absolute(k.keytab) : '', conf: k.conf ? absolute(k.conf) : '' };
    if (c.jdbc.kerberos) c.noPassword = true;
  }
  if (traits(c.driver).file && !c.file) throw new Error('missing "file"');
  if (!c.name.trim()) throw new Error('the name is empty');
  return c;
}

const describe = (c: ConnectionConfig) => [
  c.jdbc?.sources?.length ? c.jdbc.sources.map((s) => `${s.alias} = ${connections.get(s.connectionId)?.name}${s.writable ? tr(' (grava)', ' (writes)') : ''}`).join(', ') : c.jdbc ? `${c.jdbc.driver}: ${c.jdbc.url ?? c.file ?? `${c.host}:${c.port ?? ''}/${c.database}`}` : traits(c.driver).file ? String(c.file) : `${c.driver}: ${c.user ? `${c.user}@` : ''}${c.host}:${c.port ?? ''}${c.database ? `/${c.database}` : ''}`,
  ...(c.ssh ? [`SSH: ${c.ssh.user ? `${c.ssh.user}@` : ''}${c.ssh.host}:${c.ssh.port ?? 22}${c.ssh.jump ? tr(` passando por ${c.ssh.jump.host}`, ` through ${c.ssh.jump.host}`) : ''}`] : []),
  ...(c.proxy ? [`Proxy ${c.proxy.kind}: ${c.proxy.user ? `${c.proxy.user}@` : ''}${c.proxy.host}:${c.proxy.port ?? ''}`] : []),
  ...(c.ssl ? [`SSL ${c.sslMode}: ${[c.ssl.ca, c.ssl.cert, c.ssl.key].filter(Boolean).join(', ')}`] : []),
  ...(c.jdbc?.kerberos ? [`Kerberos: ${c.jdbc.kerberos.principal || tr('tíquete do sistema', "the system's ticket")}${c.jdbc.kerberos.keytab ? `, ${c.jdbc.kerberos.keytab}` : ''}`] : []),
  // A driver's settings can make it run things, so they are always shown.
  ...(c.jdbc && Object.keys(c.jdbc.properties).length ? [Object.entries(c.jdbc.properties).map(([k, v]) => `${k}=${v}`).join(', ')] : []),
  ...(c.initSql ? [tr(`Ao conectar, roda: ${c.initSql}`, `When it connects, it runs: ${c.initSql}`)] : []),
];

/** The passwords this connection needs, typed in the window. */
async function secrets(c: ConnectionConfig, database: boolean, ssh: boolean, title: string, call: Call): Promise<ConnectionConfig> {
  const fields: Field[] = [];
  if (database) fields.push({ key: 'password', label: tr('Senha do banco', 'Database password'), secret: true, optional: true });
  if (ssh && c.ssh && !c.ssh.agent) fields.push({ key: 'ssh', label: c.ssh.keyFile ? tr('Senha da chave SSH', 'SSH key passphrase') : tr('Senha do SSH', 'SSH password'), secret: true, optional: true });
  if (ssh && c.proxy?.user) fields.push({ key: 'proxy', label: tr('Senha do proxy', 'Proxy password'), secret: true, optional: true });
  if (!fields.length) return c;
  const v = await call.ask(title, describe(c), tr('Salvar', 'Save'), fields);
  return {
    ...c,
    password: v.password || null,
    proxy: c.proxy && { ...c.proxy, password: v.proxy || null },
    ssh: c.ssh && { ...c.ssh, ...(c.ssh.keyFile ? { passphrase: v.ssh || null } : { password: v.ssh || null }) },
  };
}

const text = (c: SavedConnection) =>
  show({
    id: c.id, name: c.name, driver: c.driver, host: traits(c.driver).file ? null : c.host, port: c.port, database: c.database, user: c.user, file: c.file, ssl_mode: traits(c.driver).file ? null : c.sslMode,
    color: c.color, read_only: c.readOnly, project: c.project || null, folder: c.folder || null, environment: c.environment === 'none' ? null : c.environment, init_sql: c.initSql || null, keep_alive: c.keepAlive || null, manual_commit: c.manualCommit ?? null,
    jdbc_driver: c.jdbc?.driver, url: c.jdbc?.url && hideText(c.jdbc.url), properties: c.jdbc && Object.keys(c.jdbc.properties).length ? hide(plain(c.jdbc.properties)) : null, joins: c.jdbc?.sources?.map((s) => `${s.alias} = ${connections.get(s.connectionId)?.name ?? 'deleted connection'}${s.writable ? ' (writable)' : ''}`).join(', ') || null,
    saved_in_this_computer: c.hasPassword, no_password: c.noPassword || null, ssh: c.ssh && { host: c.ssh.host, port: c.ssh.port, user: c.ssh.user, key_file: c.ssh.keyFile, agent: c.ssh.agent || null, jump: c.ssh.jump?.host },
    ssl: c.ssl, proxy: c.proxy && { kind: c.proxy.kind, host: c.proxy.host, port: c.proxy.port, user: c.proxy.user || null }, kerberos: c.jdbc?.kerberos,
    open: !!connections.servers[c.id], version: connections.servers[c.id]?.version,
  });

export const connectionTools: Record<string, Handler> = {
  list_connections: async () => connections.all.map(text).join('\n') || 'There are no connections yet; use create_connection.',

  list_projects: async () =>
    projects.all.map((p) => show({ name: p, connections: connections.all.filter((c) => c.project === p).map((c) => c.name), on_screen: p === projects.current })).join('\n') || 'There are no projects; use edit_project.',

  edit_project: async (a, call) => {
    const all = a.action === 'open' && !a.project;
    const old = all ? '' : a.action === 'create' ? '' : projects.all.find((p) => p.toLowerCase() === String(a.project).trim().toLowerCase());
    if (old === undefined) throw new Error(`there is no project "${a.project}"; there are: ${projects.all.join(', ') || 'none'}`);
    if (a.action === 'open') return projects.open(old), all ? 'showing every project' : `showing ${old}`;
    if (a.action === 'create') {
      const name = projects.create(a.project ?? '');
      call.done(tr(`Projeto "${name}" criado`, `Project "${name}" created`));
      return 'created; put connections in it with "project" in edit_connection';
    }
    if (a.action === 'rename' && !a.new_name?.trim()) throw new Error('missing "new_name"');
    await projects.rename(old, a.action === 'rename' ? a.new_name : '');
    call.done(a.action === 'rename' ? tr(`Projeto "${old}" agora é "${a.new_name}"`, `Project "${old}" is now "${a.new_name}"`) : tr(`Projeto "${old}" desfeito`, `Project "${old}" removed`));
    return a.action === 'rename' ? 'renamed' : 'removed; its connections stay, without a project';
  },

  create_connection: async (a, call) => {
    const base: ConnectionConfig = { id: '', name: '', driver: a.driver ?? 'ansi', host: 'localhost', port: DEFAULT_PORT[a.driver as Dialect], database: '', user: '', password: null, savePassword: true, sslMode: traits(a.driver).overHttp ? 'disable' : 'prefer', file: null, color: null, readOnly: false, ssh: null };
    if (!a.driver && !a.jdbc_driver && !a.join) throw new Error('missing "driver", "jdbc_driver" or "join"');
    // A production database that enters as any other runs changes without asking.
    if (!a.environment || a.environment === 'none') {
      if (!traits(a.driver).file) throw new Error('missing "environment": ask the user whether this database is of development, test or production');
      base.environment = 'development';
    }
    let c = await apply(base, a);
    if (c.jdbc && (c.noPassword || a.ask_password === false) && !c.ssh && !c.proxy?.user) await call.confirm(tr(`Criar a conexão ${c.name}?`, `Create the connection ${c.name}?`), describe(c), tr('Criar', 'Create'));
    if (!traits(c.driver).file) c = await secrets(c, a.ask_password !== false && !c.noPassword, true, tr(`Criar a conexão ${c.name}`, `Create the connection ${c.name}`), call);
    const saved = await connections.save(c);
    const after = await current(saved.id);
    call.done(tr(`Conexão "${saved.name}" criada`, `Connection "${saved.name}" created`), restore(() => current(saved.id).catch(() => null), after, () => connections.remove(saved.id)));
    try {
      const info = await rpc('testConnection', c.password || c.ssh || c.proxy ? { ...c, id: saved.id } : await current(saved.id));
      return `created ${saved.id}. It works: ${info.version}`;
    } catch (e) {
      return `created ${saved.id}, but the test failed: ${message(e)}`;
    }
  },

  edit_connection: async (a, call) => {
    const c = connection(a.connection);
    const before = config(c);
    let next = await apply(before, a);
    const moved = describe(next).join() !== describe(before).join();
    const unlocked = before.readOnly && !next.readOnly;
    const typePassword = !!a.change_password && !next.noPassword;
    if (typePassword || a.ssh?.host || a.proxy?.host) next = await secrets(next, typePassword, !!(a.ssh?.host || a.proxy?.host), tr(`Mudar a conexão ${c.name}`, `Change the connection ${c.name}`), call);
    // The saved password goes to whatever server is here, and read-only is what protects production.
    if (moved || unlocked) {
      await call.confirm(
        tr(`Mudar a conexão ${c.name}?`, `Change the connection ${c.name}?`),
        [...(moved ? [tr(`Passa a usar: ${describe(next).join(', ')}`, `It will use: ${describe(next).join(', ')}`)] : []), ...(unlocked ? [tr('Deixa de ser somente leitura.', 'It will no longer be read-only.')] : [])],
        tr('Mudar', 'Change'),
      );
    }
    await connections.save(next);
    const after = await current(c.id);
    call.done(tr(`Conexão "${next.name}" alterada`, `Connection "${next.name}" changed`), restore(() => current(c.id), after, () => connections.save(before)));
    const now = connection(c.id);
    const missing = !traits(now.driver).file && now.savePassword && !now.hasPassword && !now.noPassword;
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
      await connections.remove(c.id);
      call.done(tr(`Conexão "${c.name}" excluída`, `Connection "${c.name}" deleted`));
    }
    await Promise.all([tasks.load(), library.loadFavorites()]);
    return `deleted: ${list.map((c) => c.name).join(', ')}`;
  },

  test_connection: async (a, call) => {
    const c = connection(a.connection);
    let cfg = config(c);
    if (connections.needsPassword(c.id)) cfg = await secrets(cfg, true, false, tr(`Testar a conexão ${c.name}`, `Test the connection ${c.name}`), call);
    const info = await rpc('testConnection', cfg);
    return `it works: ${info.version}, database ${info.database || '-'}, user ${info.user || '-'}`;
  },

  connect: async (a, call) => {
    const c = await open(a.connection, call);
    const s = connections.servers[c.id];
    return `connected to "${c.name}": ${s.version}, database ${s.database || '-'}, user ${s.user || '-'}${c.readOnly ? ', read-only' : ''}`;
  },

  disconnect: async (a) => {
    const c = connection(a.connection);
    if (!connections.servers[c.id]) return 'it was not connected';
    await connections.disconnect(c.id);
    return 'disconnected';
  },
};
