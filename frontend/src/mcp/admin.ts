import { traits } from '../lib/traits';
import { rpc } from '../api';
import { tr } from '../lib/i18n';
import { canCancelQuery, canEndSession, endSessionSql, engineOf, hasAccounts, hasCharts, hasHeavy, hasLocks, hasMutations, HELD, onlyRunning, SESSIONS, WAITS } from '../lib/sql/serverSql';
import { chartPoints, chartSql, readCharts, readHeavy, type HeavySort } from '../lib/sql/heavy';
import type { UserChange } from '../api/generated/UserChange';
import type { Cell, SavedConnection } from '../api/types';
import { find, hideText, show, type Handler } from './bridge';
import { change, label, message, open, readOne, records, rowsText, sqlItem, writable } from './common';

/** Which databases show their sessions. */
const withSessions = (c: SavedConnection) => {
  notSqlite(c);
  if (!SESSIONS[engineOf(c)]) throw new Error('Sonda does not know how to list the sessions of this database; use run_sql');
};
const withAccounts = (c: SavedConnection) => {
  notSqlite(c);
  if (!hasAccounts(c)) throw new Error('users are managed with run_sql in this database');
};
const notSqlite = (c: SavedConnection) => {
  if (traits(c.driver).file) throw new Error('SQLite is a file: it has no server, sessions or users');
};
/** The screens use these Portuguese column names; Claude gets English ones. */
const ENGLISH: Record<string, string> = { usuario: 'user', banco: 'database', aplicacao: 'application', cliente: 'client', estado: 'state', espera: 'waiting', segundos: 'seconds', transacao: 'transaction_seconds', consulta: 'query', objeto: 'object', modo: 'mode', concedida: 'granted', quantas: 'count', w_id: 'waiting_session', w_user: 'waiting_user', w_query: 'waiting_query', w_secs: 'waiting_seconds', b_id: 'blocking_session', b_user: 'blocking_user', b_state: 'blocking_state', b_query: 'blocking_query', b_xact: 'blocking_transaction_seconds' };
const table = (rows: Record<string, Cell>[]) => (rows.length ? hideText(rowsText(Object.keys(rows[0]).map((k) => ENGLISH[k] ?? k), rows.map((r) => Object.values(r)))) : 'none');

const account = (u: { name: string; host?: string | null }) => `${u.name}${u.host ? `@${u.host}` : ''}`;

export const admin: Record<string, Handler> = {
  view_server: async (a, call) => {
    const c = await open(a.connection, call);
    const s = await rpc('serverStats', { id: c.id });
    let history: string[] | undefined;
    if (a.history_minutes) {
      if (!hasCharts(engineOf(c))) throw new Error('only ClickHouse keeps its metrics over time');
      const line = (v: number[]) => (v.length ? `last ${+v[v.length - 1].toFixed(2)}, average ${+(v.reduce((x, y) => x + y, 0) / v.length).toFixed(2)}, max ${+v.reduce((x, y) => Math.max(x, y), -Infinity).toFixed(2)}` : 'no data');
      history = [];
      for (const m of await readCharts((sql) => readOne(c, sql, call, { limit: 200 })))
        history.push(...(await readOne(c, chartSql(m, a.history_minutes * 60), call, { limit: 5000 }).then((rs) => chartPoints(rs).series.map((s, _, all) => `${m.title}${all.length > 1 ? ` (${s.name})` : ''}: ${line(s.values)}`), (e) => [`${m.title}: ${message(e)}`])));
    }
    const settings = a.settings ? s.settings.filter(([k]) => k.toLowerCase().includes(a.settings.toLowerCase())) : [];
    return show({
      version: s.version, uptime_seconds: s.uptimeSecs, max_connections: s.maxConnections, metrics: Object.fromEntries(s.metrics.map((m) => [m.key, `${m.value} ${m.unit}`])),
      sizes: s.sizes.map((x) => `${x.name}: ${x.bytes} bytes`), settings: settings.map(([k, v]) => `${k} = ${v}`), notes: s.notes, history,
    });
  },

  list_sessions: async (a, call) => {
    const c = await open(a.connection, call);
    withSessions(c);
    const rows = records(await readOne(c, SESSIONS[engineOf(c)], call, { limit: 2000 }));
    return table(rows.filter((r) => !a.only_active || onlyRunning(engineOf(c)) || (r.estado ?? 'idle') !== 'idle'));
  },

  list_locks: async (a, call) => {
    const c = await open(a.connection, call);
    notSqlite(c);
    const engine = engineOf(c);
    if (!hasLocks(engine)) throw new Error('Sonda does not know how to list the locks of this database; use run_sql');
    if (hasMutations(engine)) return `pending mutations:\n${table(records(await readOne(c, HELD.clickhouse, call, { limit: 2000 })))}`;
    const waits = WAITS[engine] ? records(await readOne(c, WAITS[engine], call, { limit: 2000 })) : [];
    const held = !HELD[engine] ? 'not available in this database' : await readOne(c, HELD[engine], call, { limit: 500 }).then((r) => table(records(r)), (e) => `couldn't be read: ${message(e)}`);
    return `who waits for whom:\n${table(waits)}\n\nlocks held:\n${held}`;
  },

  list_heavy_queries: async (a, call) => {
    const c = await open(a.connection, call);
    notSqlite(c);
    const engine = engineOf(c);
    if (!hasHeavy(engine)) throw new Error('Sonda does not know how to list the heavy queries of this database; use run_sql');
    const sort = ({ total: 'total_ms', average: 'media_ms', calls: 'vezes', read: 'lidas' } as Record<string, HeavySort>)[a.sort ?? 'total'];
    const h = await readHeavy((sql) => readOne(c, sql, call, { limit: 200 }), engine, sort, a.hours ?? 24);
    if (h.kind === 'off') {
      const why = {
        create: 'the pg_stat_statements extension is loaded, but was not created in this database. Run:',
        config: 'PostgreSQL only counts queries with pg_stat_statements in shared_preload_libraries, and the server restarted. Add it, keeping the libraries already there:',
        missing: 'pg_stat_statements is not installed on the server (package postgresql-contrib).',
        performance_schema: 'performance_schema is off. Turn it on in the configuration file and restart the server:',
        log: 'system.query_log does not exist: the server has the log turned off, or has not written it yet.',
      }[h.why];
      return [`not available: ${why}`, h.sql, ...(h.after ? [`after the restart: ${h.after}`] : [])].filter(Boolean).join('\n');
    }
    const rows = h.queries.slice(0, a.limit ?? 20).map((q): Record<string, Cell> => ({
      total_ms: +q.totalMs.toFixed(1), average_ms: +q.meanMs.toFixed(2), max_ms: q.maxMs == null ? null : +q.maxMs.toFixed(1), calls: q.calls, rows: q.rows, read: q.read, errors: q.errors,
      no_index: q.noIndex, by_sonda: q.ours, user: q.user, database: q.database, last: q.last, query: q.text.replace(/\s+/g, ' ').slice(0, 1500),
    }));
    return `${h.byPeriod ? `last ${a.hours ?? 24} hours` : 'since the statistics were last reset, or the query left the memory of the server'}:\n${table(rows)}`;
  },

  end_session: async (a, call) => {
    const c = await open(a.connection, call);
    withSessions(c);
    writable(c);
    const engine = engineOf(c);
    if (a.whole && !canEndSession(engine)) throw new Error('in this database only the query can be canceled');
    if (!a.whole && !canCancelQuery(engine)) throw new Error('this database can only end the whole session: pass "whole"');
    const s = find(records(await readOne(c, SESSIONS[engineOf(c)], call, { limit: 5000 })), a.session, (r) => [String(r.id)], 'session');
    const sql = endSessionSql(engine, String(s.id), !!a.whole);
    await call.confirm(
      a.whole ? tr(`Encerrar a sessão ${s.id}?`, `End session ${s.id}?`) : tr(`Cancelar a consulta da sessão ${s.id}?`, `Cancel the query of session ${s.id}?`),
      [label(c), [s.usuario, s.aplicacao ?? s.cliente].filter(Boolean).join(' · '), ...(s.consulta ? [sqlItem(String(s.consulta), 1500)] : []), a.whole ? tr('A conexão cai e a transação aberta dela é desfeita.', 'The connection drops and its open transaction is undone.') : tr('A consulta para com erro. A conexão continua aberta.', 'The query stops with an error. The connection stays open.'), sql],
      a.whole ? tr('Encerrar sessão', 'End session') : tr('Cancelar consulta', 'Cancel query'),
    );
    const rs = await change(c, sql, call);
    const v = rs.rows[0]?.[0];
    if (v === false || v === 0) return `session ${s.id} had already ended`;
    call.done(a.whole ? tr(`Sessão ${s.id} encerrada em "${c.name}"`, `Session ${s.id} ended in "${c.name}"`) : tr(`Consulta da sessão ${s.id} cancelada em "${c.name}"`, `Query of session ${s.id} canceled in "${c.name}"`));
    return a.whole ? 'ended' : 'canceled';
  },

  list_users: async (a, call) => {
    const c = await open(a.connection, call);
    withAccounts(c);
    const r = await rpc('users', { id: c.id });
    return [
      ...r.users.map((u) => `${account(u)}${u.current ? ' (this connection)' : ''}${u.canLogin ? '' : ', role'}${u.superuser ? ', superuser' : ''}${u.flags.length ? `, ${u.flags.join(', ')}` : ''}${u.memberOf.length ? `, member of ${u.memberOf.join(', ')}` : ''}${u.comment ? ` — ${u.comment}` : ''}`),
      ...(r.note ? [r.note] : []),
    ].join('\n');
  },

  view_user: async (a, call) => {
    const c = await open(a.connection, call);
    withAccounts(c);
    const u = find((await rpc('users', { id: c.id })).users.filter((x) => !a.host || x.host === a.host), a.name, (x) => [account(x), x.name], 'user');
    const list = await rpc('userPrivileges', { id: c.id, name: u.name, host: u.host });
    return list.map((p) => `${p.scope} ${p.object || '(whole server)'}: ${p.privileges.join(', ')}${p.grantable ? ', can pass on' : ''}`).join('\n') || 'It has no privileges.';
  },

  change_user: async (a, call) => {
    const c = await open(a.connection, call);
    withAccounts(c);
    writable(c);
    const who = { name: a.name as string, host: (a.host ?? (traits(c.driver).accountHost ? '%' : null)) as string | null };
    let make: (password: string) => UserChange;
    switch (a.action) {
      case 'create':
        make = (password) => ({ action: 'create', ...who, password: password || null, login: a.login ?? true, options: a.options ?? [] });
        break;
      case 'password':
        make = (password) => ({ action: 'password', ...who, password });
        break;
      case 'drop':
        make = () => ({ action: 'drop', ...who, role: a.login === false });
        break;
      case 'grant':
      case 'revoke':
        if (!a.privileges?.length || !a.scope) throw new Error('missing "privileges" or "scope"');
        if (a.scope !== 'server' && !a.object) throw new Error('missing "object"');
        make = () => ({ action: 'grant', ...who, privileges: a.privileges, scope: a.scope, object: a.object ?? '', grantable: !!a.grantable, revoke: a.action === 'revoke' });
        break;
      default:
        if (!a.role) throw new Error('missing "role"');
        make = () => ({ action: 'role', ...who, role: a.role, revoke: a.action === 'remove_role' });
    }
    // The plan never shows the password, so a stand-in is enough to build it.
    const plan = await rpc('changeUser', { id: c.id, change: make('x'), dryRun: true });
    const needsPassword = a.action === 'password' || (a.action === 'create' && a.login !== false);
    const typed = await call.ask(
      tr(`Mudar o usuário ${account(who)}?`, `Change the user ${account(who)}?`),
      [label(c), sqlItem(plan.statements.join(';\n'))],
      tr('Rodar', 'Run'),
      needsPassword ? [{ key: 'password', label: tr('Senha do usuário', 'Password of the user'), secret: true, optional: a.action === 'create' }] : [],
    );
    const r = await rpc('changeUser', { id: c.id, change: make(typed.password ?? ''), dryRun: false });
    call.done(tr(`Usuário ${account(who)} em "${c.name}": ${a.action}`, `User ${account(who)} in "${c.name}": ${a.action}`));
    return `done:\n${hideText(r.statements.join(';\n'))}`;
  },
};
