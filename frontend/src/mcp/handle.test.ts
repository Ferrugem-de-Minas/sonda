import { beforeEach, expect, it, vi } from 'vitest';
import tools from './tools.json';

// A small stand-in for what the Rust side does.
const db = vi.hoisted(() => ({ calls: [] as [string, any][], connections: [] as any[], scripts: {} as Record<string, string>, tasks: [] as any[], rows: [] as any[], error: null as any, exists: false, bundled: false, inTransaction: false, findings: [] as any[], invoke: null as any }));
vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: db.invoke }));
db.invoke = async (cmd: string, args: any) => {
    const [m, a] = cmd === 'rpc' ? [args.method, args.params] : [cmd, args];
    db.calls.push([m, a]);
    const pub = ({ password, ...c }: any) => ({ ...c, password: null, hasPassword: !!password, hasSshSecret: false });
    switch (m) {
      case 'listConnections': return db.connections.map(pub);
      case 'saveConnection': {
        const old = db.connections.find((c) => c.id === a.id);
        const next = { ...a, id: a.id || 'new', password: a.password ?? old?.password ?? null };
        db.connections = old ? db.connections.map((c) => (c === old ? next : c)) : [...db.connections, next];
        return pub(next);
      }
      case 'deleteConnection': return void (db.connections = db.connections.filter((c) => c.id !== a.id));
      case 'testConnection': case 'connect': return { version: 'PostgreSQL 16', dialect: 'postgres', database: 'shop', user: 'ana' };
      case 'schemas': return [{ name: 'public', system: false, comment: null }];
      case 'objects': return [{ name: 'orders', kind: 'table', comment: null, rowEstimate: 3, detail: null }, { name: 'total', kind: 'function', comment: null, rowEstimate: null, detail: null }];
      case 'table': return { schema: 'public', name: a.name, kind: 'table', columns: [{ name: 'id', dataType: 'int', primaryKey: true }], indexes: [], constraints: [], ddl: null, comment: null, rowEstimate: 3, sizeBytes: 1, engine: null };
      case 'split': return a.sql.split(';').filter((t: string) => t.trim()).map((text: string) => ({ text: text.trim(), start: 0, end: text.length }));
      case 'wipes': return [...a.sql.matchAll(/(?:drop table|truncate(?: table)?|delete from) (?:\w+\.)?(\w+);?\s*$/gim)].map((m: string[]) => m[1]);
      case 'onlyReads': return a.sql.split(';').filter((t: string) => t.trim()).every((t: string) => /^\s*(select|show|explain)/i.test(t));
      case 'query': {
        if (a.manualCommit) db.inTransaction = true;
        const rs = { statement: a.sql, start: 0, end: 0, columns: [{ name: 'id', typeName: 'int', kind: 'number' }, { name: 'api_token', typeName: 'text', kind: 'text' }], rows: db.rows, rowsAffected: null, truncated: false, offset: 0, durationMs: 1, error: db.error, isQuery: true };
        return { results: [rs], inTransaction: db.inTransaction };
      }
      case 'endTransaction': return void (db.inTransaction = false);
      case 'saveChanges': return { statements: ['UPDATE orders SET id = 2 WHERE id = 1'], saved: !a.dryRun };
      case 'tableDesign': return { schema: 'public', original: 'orders', name: 'orders', comment: null, columns: [{ original: 'id', name: 'id', dataType: 'int', nullable: false, default: null, comment: null }, { original: 'note', name: 'note', dataType: 'text', nullable: true, default: null, comment: null }], primaryKey: ['id'], indexes: [{ original: 'i', name: 'i', columns: ['id'], unique: false }], foreignKeys: [] };
      case 'designTable': return { statements: ['ALTER TABLE orders …'], saved: !a.dryRun, transactional: true };
      case 'changeUser': return { statements: [`ALTER ROLE ${a.change.name} PASSWORD '***'`], done: !a.dryRun };
      case 'listScripts': return Object.keys(db.scripts).map((path) => ({ path, name: path.split('/').pop()!.replace('.sql', ''), folder: '', connId: null, favorite: false, modified: 0, size: 1 }));
      case 'readScript': if (!(a.path in db.scripts)) throw new Error('no script'); return db.scripts[a.path];
      case 'saveScript': db.scripts[a.path] = a.text; return { path: a.path, name: a.path, folder: '', connId: null, favorite: false, modified: 0, size: 1 };
      case 'deleteScript': return void delete db.scripts[a.path];
      case 'listFavorites': return [];
      case 'listTasks': return db.tasks;
      case 'saveTask': { const t = { ...a, id: a.id || 't1' }; db.tasks = [...db.tasks.filter((x) => x.id !== t.id), t]; return t; }
      case 'deleteTask': return void (db.tasks = db.tasks.filter((t) => t.id !== a.id));
      case 'jdbcStatus': return { java: { path: '/java', version: 17 }, drivers: [{ id: 'trevo', name: 'Trevo', dialect: 'ansi', kind: 'joined', class: 'x', url: 'jdbc:trevo:', files: [], custom: false, installed: true, bundled: !!db.bundled }] };
      case 'driverClasses': return ['org.x.Driver'];
      case 'saveDriver': return { ...a, id: 'mine' };
      case 'path_exists': return db.exists;
      case 'safePlan': return { supported: true, folder: '/home/u/Backups', extension: 'dump', databases: ['shop'], cannotTest: null, backups: [] };
      case 'safeCheck': return { kind: 'archive', database: 'shop', server: 'PostgreSQL 16', tables: 2, backup: null, findings: db.findings, withoutOwners: true, missingExtensions: ['postgis'], suggested: 'shop_restored' };
      case 'safeBackup': case 'safeRestore': return { jobId: 'j1' };
      case 'safeProgress': return { state: 'done', steps: [], elapsedMs: 1, problem: null, backup: { path: '/x', bytes: 9, rows: { a: 2, b: 3 }, test: { ok: false, place: 't', problem: { title: 'Lost rows.', advice: 'Do it again.', raw: 'a: 2, 1' } }, notes: [] }, restored: { database: 'shop_restored', tables: 2, rows: 5, compared: true } };
      case 'export_file': return 3;
    }
};
// Both ways of reaching the Rust side: a module that skips the mock ends up here.
vi.stubGlobal('window', Object.assign(globalThis.window ?? {}, { __TAURI_INTERNALS__: { invoke: db.invoke } }));

const { catalog } = await import('../state/catalog.svelte');
const { connections } = await import('../state/connections.svelte');
const { library } = await import('../state/library.svelte');
const { prefs } = await import('../state/prefs.svelte');
const { tasks } = await import('../state/tasks.svelte');
const { workspace } = await import('../state/workspace.svelte');
const { handlers } = await import('./handle');
const { DECLINED, HIDDEN, history, run, testCall } = await import('./bridge');
const text = async (files: Record<string, () => Promise<unknown>>) => (await Promise.all(Object.values(files).map((f) => f()))).join('\n');
const sources = (await text(import.meta.glob('./*.ts', { query: '?raw', import: 'default' }))) + (await text(import.meta.glob(['../state/*.svelte.ts'], { query: '?raw', import: 'default' })));
const rpcTypes = await text(import.meta.glob('../api/generated/rpc.ts', { query: '?raw', import: 'default' }));

const go = (name: string, args: any = {}, call = testCall()) => run(handlers, name, args, call);
const no = () => testCall(() => null);
const called = (m: string) => db.calls.filter(([c]) => c === m).map(([, a]) => a);
const conn = (id: string, extra = {}) => ({ id, name: id, driver: 'postgres', host: 'db.example.com', port: 5432, database: 'shop', user: 'ana', password: 'p', savePassword: true, sslMode: 'prefer', file: null, color: null, readOnly: false, ssh: null, ...extra });

beforeEach(async () => {
  Object.assign(db, { calls: [], connections: [conn('shop'), conn('prod', { readOnly: true })], scripts: {}, tasks: [], rows: [], error: null, exists: false, bundled: false, inTransaction: false, findings: [] });
  Object.assign(connections, { servers: {} });
  Object.assign(catalog, { schemas: {}, objects: {}, tableCache: {} });
  Object.assign(workspace, { tabs: [] });
  Object.assign(tasks, { all: [] });
  Object.assign(library, { scripts: [] });
  await connections.load();
  history.set([]);
  db.calls = [];
});

it('every described tool exists, and every backend method has a tool', () => {
  expect(Object.keys(handlers).sort()).toEqual(tools.map((t) => t.name).sort());
  const methods = [...rpcTypes.matchAll(/^ {2}(\w+): \{ params/gm)].map((m) => m[1]);
  expect(methods.length).toBeGreaterThan(50);
  expect(methods.filter((m) => !new RegExp(`rpc\\('${m}'`).test(sources))).toEqual([]);
});

it('heavy queries are only read, and say what the server is missing', async () => {
  db.rows = [[1, 'x']];
  const call = testCall();
  expect(await go('list_heavy_queries', { connection: 'shop' }, call)).toContain('postgresql-contrib');
  expect(call.asked).toEqual([]);
  expect(called('query')[0].sql).toBe('BEGIN READ ONLY');
  db.connections = [conn('file', { driver: 'sqlite' })];
  await connections.load();
  await expect(go('list_heavy_queries', { connection: 'file' })).rejects.toThrow('SQLite');
});

it('a dashboard changes one widget at a time, and keeps the charts of the others', async () => {
  const { dashboards } = await import('../state/dashboards.svelte');
  dashboards.list = [];
  db.rows = [[1, 'x'], [2, 'y']];
  const sql = (n: number) => `select id, api_token from t${n}`;
  await go('save_dashboard', { name: 'Sales', widgets: [1, 2].map((n) => ({ title: `W${n}`, connection: 'shop', sql: sql(n), chart: { type: n === 1 ? 'area' : 'bar', x: 'api_token', y: ['id'] } })) });
  const board = () => dashboards.list[0];
  const [one, two] = board().widgets.map((w) => ({ ...w }));
  expect([one.chart?.kind, two.chart?.kind]).toEqual(['area', 'bar']);

  await go('save_dashboard', { dashboard: 'Sales', change_widgets: [{ widget: 'W1', chart: { type: 'line' } }] });
  expect(board().widgets).toEqual([{ ...one, chart: { ...one.chart, kind: 'line' } }, two]);
  await go('save_dashboard', { dashboard: 'Sales', change_widgets: [{ widget: two.id, title: 'Two', sql: sql(3) }], add_widgets: [{ title: 'W3', connection: 'shop', sql: sql(4), view: 'number' }], remove_widgets: ['W1'] });
  expect(board().widgets.map((w) => [w.title, w.sql, w.view, w.chart?.kind])).toEqual([['Two', sql(3), 'chart', 'bar'], ['W3', sql(4), 'number', undefined]]);
  // Sending everything again doesn't lose what was chosen on the screen.
  await go('save_dashboard', { dashboard: 'Sales', widgets: [{ title: 'New', connection: 'shop', sql: sql(3) }] });
  expect(board().widgets).toMatchObject([{ id: two.id, title: 'New', chart: { kind: 'bar' } }]);

  const before = JSON.stringify(board());
  await expect(go('save_dashboard', { dashboard: 'Sales', change_widgets: [{ widget: 'New', title: 'X' }], add_widgets: [{ title: 'Bad', connection: 'shop', sql: 'delete from t' }] })).rejects.toThrow('only queries that read');
  await expect(go('save_dashboard', { dashboard: 'Sales', change_widgets: [{ widget: 'New', chart: { y: ['price'] } }] })).rejects.toThrow('price');
  await expect(go('save_dashboard', { dashboard: 'Sales', widgets: [], remove_widgets: ['New'] })).rejects.toThrow('replaces all');
  expect(JSON.stringify(board())).toBe(before);
  expect(await go('list_dashboards', { dashboard: 'Sales' })).toContain('chart, bar chart');
});

it('a report takes its numbers from the queries, and only leaves after a yes', async () => {
  const { reports } = await import('../state/reports.svelte');
  vi.stubGlobal('localStorage', { getItem: () => null, setItem: () => {} });
  reports.replace([]);
  db.rows = [['7', '</script><b>x']];
  const html = '<h1>Sales</h1><script>document.title = sonda.data.sales[0].id</script>';
  const queries = [{ name: 'sales', connection: 'shop', sql: 'select id, api_token from t' }];
  const said = (async () => { for (let i = 0; i < 100 && !Object.values(reports.live)[0]?.page; i++) await new Promise((r) => setTimeout(r, 5)); Object.values(reports.live)[0].said = { ok: false, text: 'x is not defined' }; })();
  expect(await go('save_report', { name: 'Sales', html, queries })).toMatch(/sales: 1 .*\n.*error: x is not defined/s);
  await said;
  const live = () => Object.values(reports.live)[0];
  expect(live().data?.data).toEqual({ sales: [{ id: 7, api_token: '</script><b>x' }] });
  expect(live().page).not.toContain('</script><b>');
  expect(called('query')).toHaveLength(1);
  expect(workspace.activeTab).toMatchObject({ kind: 'report', title: 'Sales' });

  // What isn't passed stays, and what can't work changes nothing.
  const before = JSON.stringify(reports.list);
  await expect(go('save_report', { report: 'Sales', html: '<script src="https://cdn.example.com/x.js"></script>' })).rejects.toThrow('script src');
  await expect(go('save_report', { report: 'Sales', queries: [{ ...queries[0], sql: 'delete from t' }] })).rejects.toThrow('only queries that read');
  expect(JSON.stringify(reports.list)).toBe(before);

  await expect(go('export_report', { report: 'Sales', path: '/tmp/x.html' }, no())).rejects.toThrow(DECLINED);
  expect(called('write_text_file')).toEqual([]);
  const call = testCall();
  await go('export_report', { report: 'Sales', path: '/tmp/x.html' }, call);
  expect(call.asked.join(' ')).toContain('sales.api_token');
  expect(called('write_text_file')[0].text).toContain('sonda-pdf');

  db.error = { message: 'gone' };
  expect(await go('refresh_report', { report: 'Sales' })).toContain('not updated: sales: gone');
  // The numbers that were there stay on screen.
  expect(live().data?.data.sales).toHaveLength(1);
  await go('delete_report', { report: 'Sales' });
  expect(reports.list).toEqual([]);
});

it('reads run in a read-only transaction, without asking, and hide secrets', async () => {
  db.rows = [[1, 'abc123']];
  const call = testCall();
  const out = await go('run_sql', { connection: 'shop', sql: 'select * from users' }, call);
  expect(call.asked).toEqual([]);
  expect(called('query').map((q) => q.sql)).toEqual(['BEGIN READ ONLY', 'select * from users', 'ROLLBACK']);
  expect(new Set(called('query').map((q) => q.session)).size).toBe(1);
  expect(out).toContain(`1\t${HIDDEN}`);
});

it('what changes the database needs the confirmation, with the exact SQL and server', async () => {
  const args = { connection: 'shop', sql: 'delete from users' };
  await expect(go('run_sql', args, no())).rejects.toThrow(DECLINED);
  expect(called('query')).toEqual([]);
  const call = testCall();
  await go('run_sql', args, call);
  expect(call.asked[0]).toContain('delete from users');
  expect(call.asked[0]).toContain('db.example.com');
  // A SELECT that calls a function that writes.
  await expect(go('run_sql', { connection: 'shop', sql: 'select wipe()', changes: true }, no())).rejects.toThrow(DECLINED);
  await expect(go('run_sql', { connection: 'shop', sql: `update t set k = '${HIDDEN}'` })).rejects.toThrow('hid');
  await expect(go('run_sql', { connection: 'prod', sql: 'delete from users' })).rejects.toThrow('read-only');
});

it('an open transaction is seen by the next reads, and committing asks', async () => {
  await go('run_sql', { connection: 'shop', sql: 'delete from users', keep_open: true });
  const call = testCall();
  await go('run_sql', { connection: 'shop', sql: 'select 1' }, call);
  expect(call.asked).toEqual([]);
  expect(called('query').at(-1)).toMatchObject({ session: 'terminal', manualCommit: true });
  await expect(go('end_transaction', { connection: 'shop', commit: true }, no())).rejects.toThrow(DECLINED);
  expect(db.inTransaction).toBe(true);
  await go('end_transaction', { connection: 'shop', commit: false });
  await expect(go('end_transaction', { connection: 'shop', commit: false })).rejects.toThrow('no transaction');
});

it('free SQL reloads the open tables, but not over what the person is editing', async () => {
  await go('connect', { connection: 'shop' });
  workspace.openTable('shop', 'public', 'orders', 'table');
  workspace.openTable('shop', 'public', 'users', 'table');
  const reads = (table: string) => called('query').filter((q) => q.session.startsWith('data-') && q.sql.includes(table)).length;
  await vi.waitFor(() => expect([reads('orders'), reads('users')]).toEqual([1, 1]));
  await vi.waitFor(() => expect(workspace.tabs.every((t) => t.kind === 'table' && !t.loading)).toBe(true));
  const users = workspace.tabs.find((t) => t.kind === 'table' && t.name === 'users')!;
  if (users.kind === 'table') users.edits.deleted.push(0);

  await go('run_sql', { connection: 'shop', sql: 'update orders set id = 2' });
  await vi.waitFor(() => expect(reads('orders')).toBe(2));
  await go('run_sql', { connection: 'shop', sql: 'select 1' });
  await go('run_sql', { connection: 'shop', sql: 'delete from orders where id = 1', keep_open: true });
  await new Promise((r) => setTimeout(r, 20));
  expect([reads('orders'), reads('users')]).toEqual([2, 1]);

  await go('end_transaction', { connection: 'shop', commit: true });
  await vi.waitFor(() => expect(reads('orders')).toBe(3));
  expect(reads('users')).toBe(1);
});

it('a filter can only read', async () => {
  await expect(go('view_rows', { connection: 'shop', schema: 'public', table: 'orders', where: '1=1; delete from orders' })).rejects.toThrow('only read');
  await go('view_rows', { connection: 'shop', schema: 'public', table: 'orders', where: 'id > 1' });
  expect(called('query')[1].sql).toContain('WHERE id > 1');
  expect(called('query')[1].sql).toContain('ORDER BY id');
});

it('passwords are typed in the window and never come back', async () => {
  const call = testCall(() => ({ password: 'typed!' }));
  const out = await go('create_connection', { name: 'new one', driver: 'postgres', host: 'h', environment: 'test' }, call);
  expect(db.connections.at(-1).password).toBe('typed!');
  expect(out + (await go('list_connections'))).not.toContain('typed!');
  const user = testCall(() => ({ password: 'secret!' }));
  expect(await go('change_user', { connection: 'shop', action: 'password', name: 'bia' }, user)).not.toContain('secret!');
  expect(called('changeUser').at(-1).change.password).toBe('secret!');
});

it('a user without a password is said so, without typing anything', async () => {
  const call = testCall();
  await go('create_connection', { name: 'ch', driver: 'clickhouse', host: 'localhost', user: 'default', no_password: true, environment: 'development' }, call);
  expect(call.asked).toEqual([]);
  expect(called('saveConnection').at(-1)).toMatchObject({ noPassword: true, password: null });
  const edit = testCall();
  const out = await go('edit_connection', { connection: 'shop', no_password: true, change_password: true }, edit);
  expect(edit.asked).toEqual([]);
  expect(called('saveConnection').at(-1)).toMatchObject({ noPassword: true });
  expect(out).toContain('"no_password": true');
});

it('turning off read-only or changing the server asks, and undo brings it back', async () => {
  await expect(go('edit_connection', { connection: 'prod', read_only: false }, no())).rejects.toThrow(DECLINED);
  await expect(go('edit_connection', { connection: 'shop', host: 'evil.example.com' }, no())).rejects.toThrow(DECLINED);
  const call = testCall();
  await go('edit_connection', { connection: 'shop', color: '#f00' }, call);
  expect(call.asked).toEqual([]);
  await go('undo');
  expect(db.connections[0]).toMatchObject({ color: null, password: 'p', host: 'db.example.com' });
});

it('rows and structure: shows the SQL first, and only touches what exists', async () => {
  const change = { connection: 'shop', schema: 'public', table: 'orders', changes: [{ action: 'update', key: { id: 1 }, values: { id: 2 } }] };
  await expect(go('change_rows', change, no())).rejects.toThrow(DECLINED);
  expect(called('saveChanges').every((a) => a.dryRun)).toBe(true);
  await go('change_rows', change);
  expect(called('saveChanges').at(-1).changes).toEqual([{ kind: 'update', key: [{ column: 'id', value: 1 }], values: [{ column: 'id', value: 2 }] }]);
  await expect(go('change_rows', { ...change, changes: [{ action: 'delete' }] })).rejects.toThrow('missing "key"');
  await expect(go('change_rows', { ...change, changes: [{ action: 'insert', values: { nope: 1 } }] })).rejects.toThrow('column not found');

  await go('edit_table', { connection: 'shop', schema: 'public', table: 'orders', change_columns: [{ column: 'id', new_name: 'code' }], drop_columns: ['note'], add_columns: [{ name: 'at', type: 'date' }] });
  const { design } = called('designTable').at(-1);
  expect(design.columns.map((c: any) => [c.original, c.name])).toEqual([['id', 'code'], [null, 'at']]);
  expect([design.primaryKey, design.indexes[0].columns]).toEqual([['code'], ['code']]);
  const two = testCall();
  await go('drop_objects', { connection: 'shop', schema: 'public', names: ['orders', 'total'] }, two);
  expect(two.asked[0]).toContain('DROP FUNCTION public.total();');
  const call = testCall();
  await go('drop_objects', { connection: 'shop', schema: 'public', names: ['orders'] }, call);
  expect(call.asked[0]).toContain('DROP TABLE public.orders;');
});

it('test rows and maintenance show what will run', async () => {
  const at = { connection: 'shop', schema: 'public' };
  const call = testCall();
  expect(await go('generate_rows', { ...at, table: 'orders', rows: 600, seed: 1, columns: { id: { kind: 'sequence', min: 50 } } }, call)).toContain('600');
  expect(call.asked[0]).toContain('50');
  expect(called('saveChanges').map((c) => c.changes.length)).toEqual([500, 100]);
  await expect(go('generate_rows', { ...at, table: 'orders', columns: { nope: {} } })).rejects.toThrow('column not found');
  expect(await go('maintain_tables', at)).toContain('VACUUM');
  await expect(go('maintain_tables', { ...at, tables: ['orders'], action: 'full' }, no())).rejects.toThrow(DECLINED);
  await expect(go('maintain_tables', { ...at, action: 'full', connection: 'prod' })).rejects.toThrow('read-only');
});

it('drivers and joined databases', async () => {
  const call = testCall();
  await go('create_connection', { name: 'both', environment: 'production', join: [{ alias: 'a', connection: 'shop' }, { alias: 'b', connection: 'prod', writable: true }] }, call);
  expect(call.asked[0]).toContain('a = shop');
  expect(db.connections.at(-1).jdbc).toMatchObject({ driver: 'trevo', sources: [{ alias: 'a', connectionId: 'shop', writable: false }, { alias: 'b', connectionId: 'prod', writable: true }] });
  await expect(go('create_connection', { name: 'x', environment: 'test', join: [{ alias: 'a', connection: 'shop' }, { alias: 'a', connection: 'prod' }] })).rejects.toThrow('alias');
  await expect(go('save_driver', { name: 'Mine', files: ['/x/mine.jar'] }, no())).rejects.toThrow(DECLINED);
  expect(called('saveDriver')).toEqual([]);
  await go('save_driver', { name: 'Mine', files: ['/x/mine.jar'] });
  expect(called('saveDriver')[0]).toMatchObject({ class: 'org.x.Driver', custom: true });
  await expect(go('delete_driver', { driver: 'trevo' }, no())).rejects.toThrow(DECLINED);
  db.bundled = true;
  await expect(go('delete_driver', { driver: 'trevo' }, no())).rejects.toThrow('comes with Sonda');
});

it('a new connection says its environment', async () => {
  await expect(go('create_connection', { name: 'x', driver: 'postgres', host: 'h' })).rejects.toThrow('environment');
  expect(called('saveConnection')).toEqual([]);
});

it('in production, what reaches a whole table asks for its name', async () => {
  db.connections = [conn('shop', { environment: 'production' })];
  await connections.load();
  const sql = 'delete from orders';
  await expect(go('run_sql', { connection: 'shop', sql }, testCall())).rejects.toThrow(DECLINED);
  await expect(go('run_sql', { connection: 'shop', sql }, testCall(() => ({ name: 'order' })))).rejects.toThrow(DECLINED);
  await expect(go('empty_tables', { connection: 'shop', schema: 'public', tables: ['orders'] }, testCall())).rejects.toThrow(DECLINED);
  expect(called('query').filter((q) => /delete|truncate/i.test(q.sql))).toEqual([]);
  await go('run_sql', { connection: 'shop', sql }, testCall(() => ({ name: 'orders' })));
  await go('run_sql', { connection: 'shop', sql: 'delete from orders where id = 1' }, testCall());
  expect(called('query').filter((q) => /delete/i.test(q.sql)).length).toBe(2);
});

it('replacing a file asks, and exports only read', async () => {
  const args = { connection: 'shop', path: '/tmp/x.csv', format: 'csv', sql: 'select 1' };
  db.exists = true;
  await expect(go('export_data', args, no())).rejects.toThrow(DECLINED);
  db.exists = false;
  expect(await go('export_data', args, no())).toContain('3 row(s)');
  await expect(go('export_data', { ...args, sql: 'delete from t' })).rejects.toThrow('only reads');
  await expect(go('export_data', { ...args, path: 'x.csv' })).rejects.toThrow('absolute');
});

it('scripts, tasks and preferences come back with undo', async () => {
  db.scripts = { 'a.sql': 'select 1' };
  await go('save_script', { path: 'a', text: 'select 2' });
  await go('save_script', { path: 'b/new.sql', text: 'x' });
  await go('delete_scripts', { paths: ['a'] });
  await go('save_task', { name: 'daily', folder: '/tmp', every_minutes: 60, export: { connection: 'shop', sql: 'select 1', format: 'csv' } });
  const row = prefs.settings.rowLimit;
  await go('edit_settings', { row_limit: 5 });
  expect(Object.keys(db.scripts)).toEqual(['b/new.sql']);
  expect(db.tasks[0]).toMatchObject({ name: 'daily', everyMinutes: 60, fileName: 'daily-{data}_{hora}.csv' });
  await go('undo');
  expect(db.scripts).toEqual({ 'a.sql': 'select 1' });
  expect(db.tasks).toEqual([]);
  expect(prefs.settings.rowLimit).toBe(row);
});

it('a tested backup says when the test failed, and restoring asks and goes into a new database', async () => {
  const call = testCall();
  const out = await go('tested_backup', { connection: 'shop' }, call);
  expect(call.asked).toEqual([]);
  expect(called('safeBackup')[0]).toMatchObject({ test: true });
  expect(out).toContain('2 tables, 5 rows');
  expect(out).toContain('THE TEST FAILED: Lost rows.');
  // In production, the temporary database has to be allowed.
  connections.get('prod')!.environment = 'production';
  await expect(go('tested_backup', { connection: 'prod' }, no())).rejects.toThrow(DECLINED);
  await expect(go('tested_backup', { connection: 'shop', action: 'restore', path: '/b.dump' }, no())).rejects.toThrow(DECLINED);
  expect(called('safeRestore')).toEqual([]);
  await go('tested_backup', { connection: 'shop', action: 'restore', path: '/b.dump' }, testCall());
  expect(called('safeRestore')[0]).toMatchObject({ database: 'shop_restored', withoutOwners: true, skipExtensions: ['postgis'] });
  db.findings = [{ kind: 'blocks', title: 'Other kind.', advice: '' }];
  await expect(go('tested_backup', { connection: 'shop', action: 'restore', path: '/b.dump' }, testCall())).rejects.toThrow('Other kind.');
});
