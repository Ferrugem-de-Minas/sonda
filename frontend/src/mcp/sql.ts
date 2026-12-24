import { traits } from '../lib/traits';
import { rpc } from '../api';
import { tr } from '../lib/i18n';
import { catalog } from '../state/catalog.svelte';
import { MAKERS, chance, make, suggest, type Maker } from '../features/table/mock';
import { tools as maintenanceTools } from '../lib/sql/maintenance';
import { canAnalyze, explainSql, quoteIdent } from '../lib/dialects.svelte';
import { canDrop, canRename, dropSql, emptySql, renameSql } from '../lib/sql/objectSql';
import type { Cell, SavedConnection } from '../api/types';
import type { ForeignKeyDesign } from '../api/generated/ForeignKeyDesign';
import type { IndexDesign } from '../api/generated/IndexDesign';
import type { RowChange } from '../api/generated/RowChange';
import type { TableDesign } from '../api/generated/TableDesign';
import { type Args, type Call, type Handler } from './bridge';
import { change, columnsOf, confirmChange, errorText, fullName, label, noHidden, object, open, plural, read, readOne, refresh, refreshTables, resultText, rowsText, sqlItem, writable } from './common';

/** The session that keeps a transaction open between calls. */
const SESSION = 'terminal';
const openTransactions = new Set<string>();

const where = (c: SavedConnection, schema?: string) => tr(`Em ${label(c)}${schema ? `, ${schema}` : ''}`, `In ${label(c)}${schema ? `, ${schema}` : ''}`);
const asScript = (list: string[]) => list.map((s) => `${s.trim().replace(/;$/, '')};`).join('\n\n');

/** Shows the statements, and runs them after the confirmation. */
async function confirmAndRun(c: SavedConnection, schema: string, title: string, yes: string, statements: string[], note: string[], call: Call) {
  const script = asScript(statements);
  await confirmChange(c, title, [where(c), ...note, sqlItem(script)], yes, script, call);
  for (const [i, sql] of statements.entries()) {
    try {
      await change(c, sql, call, schema);
    } catch (e) {
      throw new Error(`${(e as Error).message}. ${i} of ${statements.length} statement(s) ran before this one`);
    }
  }
}

const index = (x: Args, table: string): IndexDesign => ({ original: null, name: x.name ?? `${table}_${x.columns.join('_')}_${x.unique ? 'key' : 'idx'}`, columns: x.columns, unique: !!x.unique });
const foreignKey = (x: Args, table: string, schema: string): ForeignKeyDesign => ({ original: null, name: x.name ?? `${table}_${x.columns.join('_')}_fkey`, columns: x.columns, refSchema: x.ref_schema ?? schema, refTable: x.ref_table, refColumns: x.ref_columns, onDelete: x.on_delete ?? null, onUpdate: x.on_update ?? null });
const column = (x: Args) => ({ original: null, name: x.name, dataType: x.type, nullable: x.nullable ?? true, default: x.default || null, comment: x.comment || null });

async function saveDesign(c: SavedConnection, design: TableDesign, title: string, done: string, call: Call): Promise<string> {
  const plan = await rpc('designTable', { id: c.id, design, dryRun: true });
  if (plan.error) throw new Error(errorText(plan.error));
  if (!plan.statements.length) return 'nothing to change';
  await call.confirm(title, [where(c), ...(plan.note ? [plan.note] : []), ...(plan.transactional ? [] : [tr('Se um comando falhar, os anteriores ficam.', 'If a statement fails, the previous ones stay.')]), sqlItem(asScript(plan.statements))], tr('Rodar', 'Run'));
  const r = await rpc('designTable', { id: c.id, design });
  if (r.error) throw new Error(`${errorText(r.error)}${r.failed ? ` (statement ${r.failed})` : ''}. ${r.transactional ? 'Nothing was changed' : 'The previous statements ran'}`);
  call.done(done);
  refresh(c, design.schema, [design.original, design.name].filter((x): x is string => !!x));
  return `done:\n${asScript(r.statements)}`;
}

/** Takes named items out of a list, refusing names that aren't there. */
function without<T>(list: T[], names: string[] | undefined, name: (x: T) => string, what: string): T[] {
  const missing = names?.find((n) => !list.some((x) => name(x) === n));
  if (missing) throw new Error(`${what} not found: "${missing}". There is: ${list.map(name).join(', ') || 'none'}`);
  return list.filter((x) => !names?.includes(name(x)));
}

export const sql: Record<string, Handler> = {
  run_sql: async (a, call) => {
    const c = await open(a.connection, call);
    noHidden(a.sql);
    const statements = await rpc('split', { sql: a.sql, dialect: c.driver });
    if (!statements.length) throw new Error('there is no statement to run');
    const reads = !a.changes && (await rpc('onlyReads', { sql: a.sql, dialect: c.driver }));
    const key = c.id;
    const text = (list: string[]) => (list.length === 1 ? list[0] : list.map((t, i) => `-- ${i + 1}\n${t}`).join('\n\n'));
    // With an open transaction, reads go to its session, to see what it changed.
    if (reads && !openTransactions.has(key)) {
      const results = await read(c, a.sql, call, { schema: a.schema, limit: a.limit, offset: a.offset });
      const out = text(results.map(resultText));
      if (results.length === 1 && results[0].error) throw new Error(results[0].error.code === '25006' ? `${out}. If it is meant to write, use "changes"` : out);
      return out;
    }
    if (!reads) {
      writable(c);
      if (a.keep_open && !traits(c.driver).transactions) throw new Error('ClickHouse has no transactions: use it without keep_open');
      await confirmChange(
        c,
        statements.length === 1 ? tr('Rodar este comando?', 'Run this statement?') : tr(`Rodar estes ${statements.length} comandos?`, `Run these ${statements.length} statements?`),
        [where(c, a.schema), sqlItem(a.sql.trim(), 20_000), ...(a.keep_open ? [tr('Fica numa transação aberta, até confirmar ou desfazer.', 'It stays in an open transaction, until it is committed or rolled back.')] : [])],
        tr('Rodar', 'Run'),
        a.sql,
        call,
      );
    }
    call.onCancel(() => void rpc('cancel', { id: c.id, session: SESSION }).catch(() => {}));
    const r = await rpc('query', { id: c.id, session: SESSION, sql: a.sql, mode: 'all', schema: a.schema ?? null, limit: a.limit ?? 100, offset: a.offset, manualCommit: !!a.keep_open || openTransactions.has(key), continueOnError: !!a.continue_on_error });
    if (r.inTransaction) openTransactions.add(key);
    else openTransactions.delete(key);
    if (!reads) {
      call.done(tr(`SQL em "${c.name}": ${a.sql.trim().slice(0, 120)}`, `SQL in "${c.name}": ${a.sql.trim().slice(0, 120)}`));
      if (a.schema) refresh(c, a.schema);
      else if (/^\s*(create|drop|alter|rename)\b/im.test(a.sql)) {
        void catalog.loadSchemas(c.id);
        // The open schemas too: the new table shows up in the tree.
        for (const key of Object.keys(catalog.objects)) if (key.startsWith(`${c.id}|`)) void catalog.loadObjects(c.id, key.slice(c.id.length + 1), true);
      }
      // What is still in an open transaction only shows up after the commit.
      if (!r.inTransaction) refreshTables(c);
    }
    const ran = r.results.length < statements.length ? `\n\n${statements.length - r.results.length} statement(s) did not run` : '';
    const out = `${text(r.results.map(resultText))}${ran}${r.inTransaction ? '\n\nThe transaction is open: use end_transaction.' : ''}`;
    if (r.results.length === 1 && r.results[0].error) throw new Error(out);
    return out;
  },

  end_transaction: async (a, call) => {
    const c = await open(a.connection, call);
    if (!openTransactions.has(c.id)) throw new Error('there is no transaction opened by run_sql in this connection');
    if (a.commit) await call.confirm(tr('Confirmar as alterações da transação aberta?', 'Commit the changes of the open transaction?'), [where(c)], tr('Confirmar', 'Commit'));
    await rpc('endTransaction', { id: c.id, session: SESSION, commit: a.commit });
    openTransactions.delete(c.id);
    if (a.commit) refreshTables(c);
    call.done(a.commit ? tr(`Transação confirmada em "${c.name}"`, `Transaction committed in "${c.name}"`) : tr(`Transação desfeita em "${c.name}"`, `Transaction rolled back in "${c.name}"`));
    return a.commit ? 'committed' : 'rolled back';
  },

  explain_sql: async (a, call) => {
    const c = await open(a.connection, call);
    const statements = await rpc('split', { sql: a.sql, dialect: c.driver });
    if (statements.length !== 1) throw new Error('send one statement');
    const body = statements[0].text.trim().replace(/;\s*$/, '');
    if (a.analyze && !(await rpc('onlyReads', { sql: body, dialect: c.driver }))) throw new Error('with analyze the statement runs, so it must only read');
    if (/^\s*explain\b/i.test(body)) throw new Error('send the statement without EXPLAIN');
    if (a.analyze && !canAnalyze(c.driver) && !traits(c.driver).file) throw new Error('"analyze" does not work with this database');
    // Read as text, the plan of PostgreSQL is much shorter than its JSON.
    const text = explainSql(c.driver, body, !!a.analyze).replace(/, FORMAT JSON\)|FORMAT JSON\)/, (m) => (m.startsWith(',') ? ')' : 'COSTS)'));
    const results = await read(c, text, call, { schema: a.schema, limit: 5000 });
    const failed = results.find((r) => r.error);
    if (failed) throw new Error(errorText(failed.error!));
    const plan = results.find((r) => r.isQuery);
    if (!plan) throw new Error('the database did not send a plan');
    return rowsTextOf(plan);
  },

  change_rows: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    noHidden(a.changes);
    const { name } = await object(c, a.schema, a.table);
    const columns = await columnsOf(c, a.schema, name, call);
    const pairs = (o: Args | undefined, what: string) => {
      const list = Object.entries(o ?? {});
      if (!list.length) throw new Error(`missing "${what}"`);
      const unknown = list.find(([k]) => !columns.some((x) => x.name === k));
      if (unknown) throw new Error(`column not found: "${unknown[0]}". There is: ${columns.map((x) => x.name).join(', ')}`);
      return list.map(([column, v]) => ({ column, value: (v !== null && typeof v === 'object' ? JSON.stringify(v) : v) as Cell }));
    };
    const changes = (a.changes as Args[]).map((x): RowChange => {
      if (x.action === 'insert') return { kind: 'insert', values: pairs(x.values, 'values') };
      const key = pairs(x.key, 'key');
      return x.action === 'delete' ? { kind: 'delete', key } : { kind: 'update', key, values: pairs(x.values, 'values') };
    });
    const arg = { id: c.id, schema: a.schema, table: name, columns, changes };
    const plan = await rpc('saveChanges', { ...arg, dryRun: true });
    if (plan.error) throw new Error(errorText(plan.error));
    await call.confirm(tr(`Salvar ${plural(changes.length, 'alteração', 'alterações')} em ${name}?`, `Save ${plural(changes.length, 'change', 'changes')} to ${name}?`), [where(c), sqlItem(asScript(plan.statements), 20_000)], tr('Salvar', 'Save'));
    const r = await rpc('saveChanges', arg);
    if (!r.saved || r.error) throw new Error(`${r.error ? errorText(r.error) : 'not saved'}${r.failed ? ` (change ${r.failed})` : ''}`);
    call.done(tr(`${plural(changes.length, 'linha alterada', 'linhas alteradas')} em ${a.schema}.${name}`, `${plural(changes.length, 'row', 'rows')} changed in ${a.schema}.${name}`));
    refresh(c, a.schema, [name]);
    return `saved ${changes.length} change(s)`;
  },

  create_table: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    const design: TableDesign = {
      schema: a.schema, original: null, name: a.name, comment: a.comment || null, columns: a.columns.map(column), primaryKey: a.primary_key ?? [],
      indexes: (a.indexes ?? []).map((x: Args) => index(x, a.name)), foreignKeys: (a.foreign_keys ?? []).map((x: Args) => foreignKey(x, a.name, a.schema)),
    };
    return saveDesign(c, design, tr(`Criar a tabela ${a.name}?`, `Create the table ${a.name}?`), tr(`Tabela ${a.schema}.${a.name} criada`, `Table ${a.schema}.${a.name} created`), call);
  },

  edit_table: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    const { name } = await object(c, a.schema, a.table);
    const d = await rpc('tableDesign', { id: c.id, schema: a.schema, name });
    d.columns = without(d.columns, a.drop_columns, (x) => x.name, 'column');
    for (const x of a.change_columns ?? []) {
      const col = d.columns.find((k) => k.name === x.column);
      if (!col) throw new Error(`column not found: "${x.column}". There is: ${d.columns.map((k) => k.name).join(', ')}`);
      if (x.new_name) {
        // Keys and indexes name the column too.
        const rename = (n: string) => (n === x.column ? x.new_name : n);
        d.primaryKey = d.primaryKey.map(rename);
        d.indexes.forEach((i) => (i.columns = i.columns.map(rename)));
        d.foreignKeys.forEach((f) => (f.columns = f.columns.map(rename)));
        col.name = x.new_name;
      }
      if (x.type !== undefined) col.dataType = x.type;
      if (x.nullable !== undefined) col.nullable = x.nullable;
      if (x.default !== undefined) col.default = x.default || null;
      if (x.comment !== undefined) col.comment = x.comment || null;
    }
    d.columns.push(...(a.add_columns ?? []).map(column));
    if (a.primary_key) d.primaryKey = a.primary_key;
    d.indexes = [...without(d.indexes, a.drop_indexes, (x) => x.name, 'index'), ...(a.add_indexes ?? []).map((x: Args) => index(x, name))];
    d.foreignKeys = [...without(d.foreignKeys, a.drop_foreign_keys, (x) => x.name, 'foreign key'), ...(a.add_foreign_keys ?? []).map((x: Args) => foreignKey(x, name, a.schema))];
    if (a.new_name) d.name = a.new_name;
    if (a.comment !== undefined) d.comment = a.comment || null;
    return saveDesign(c, d, tr(`Mudar a estrutura de ${name}?`, `Change the structure of ${name}?`), tr(`Estrutura de ${a.schema}.${name} alterada`, `Structure of ${a.schema}.${name} changed`), call);
  },

  drop_objects: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    const list = await Promise.all([...new Set(a.names as string[])].map((n) => object(c, a.schema, n)));
    const other = list.find((o) => !canDrop(c.driver, o.kind));
    if (other) throw new Error(`"${other.name}" is a ${other.kind}; delete it with run_sql`);
    const statements = await Promise.all(list.map(async (o) => dropSql(c.driver, a.schema, o, o.kind === 'trigger' ? (await rpc('table', { id: c.id, schema: a.schema, name: o.name })).ddl : null)));
    await confirmAndRun(c, a.schema, list.length === 1 ? tr(`Excluir ${list[0].name}?`, `Delete ${list[0].name}?`) : tr(`Excluir ${list.length} objetos?`, `Delete ${list.length} objects?`), tr('Excluir', 'Delete'), statements, [tr('Os dados somem junto. Não dá para desfazer.', "The data goes too. This can't be undone.")], call);
    call.done(tr(`Excluído de ${a.schema}: ${list.map((o) => o.name).join(', ')}`, `Deleted from ${a.schema}: ${list.map((o) => o.name).join(', ')}`));
    refresh(c, a.schema, list.map((o) => o.name), true);
    return `deleted: ${list.map((o) => o.name).join(', ')}`;
  },

  empty_tables: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    const list = await Promise.all([...new Set(a.tables as string[])].map((n) => object(c, a.schema, n)));
    const other = list.find((o) => o.kind !== 'table' && o.kind !== 'partitioned');
    if (other) throw new Error(`"${other.name}" is a ${other.kind}, not a table`);
    const rows = list.map((o) => `${o.name}${o.rowEstimate ? tr(`: cerca de ${o.rowEstimate} linhas`, `: about ${o.rowEstimate} rows`) : ''}`);
    await confirmAndRun(c, a.schema, list.length === 1 ? tr(`Esvaziar ${list[0].name}?`, `Empty ${list[0].name}?`) : tr(`Esvaziar ${list.length} tabelas?`, `Empty ${list.length} tables?`), tr('Esvaziar', 'Empty'), list.map((o) => emptySql(c.driver, a.schema, o)), [...rows, tr('Todas as linhas são apagadas. Não dá para desfazer.', "All the rows are deleted. This can't be undone.")], call);
    call.done(tr(`Esvaziado em ${a.schema}: ${list.map((o) => o.name).join(', ')}`, `Emptied in ${a.schema}: ${list.map((o) => o.name).join(', ')}`));
    refresh(c, a.schema, list.map((o) => o.name));
    return `emptied: ${list.map((o) => o.name).join(', ')}`;
  },

  maintain_tables: async (a, call) => {
    const c = await open(a.connection, call);
    const names: (string | null)[] = a.tables?.length ? await Promise.all(a.tables.map(async (n: string) => (await object(c, a.schema, n)).name)) : [null];
    const list = maintenanceTools(c.driver, a.schema, names[0]);
    const what = (t: (typeof list)[number]) => `${t.id}: ${t.sql.replace(/\s+/g, ' ')}${t.blocks ? ' (locks the table while it runs)' : ''}`;
    if (!a.action) return list.map(what).join('\n') || `There is nothing to do on ${names[0] ? 'a table' : 'a whole schema'} in this database.`;
    writable(c);
    if (!list.some((t) => t.id === a.action)) throw new Error(`there is no "${a.action}" here. There is: ${list.map((t) => t.id).join(', ') || 'nothing'}`);
    const chosen = names.map((n) => maintenanceTools(c.driver, a.schema, n).find((t) => t.id === a.action)!);
    await call.confirm(`${chosen[0].label}?`, [where(c, a.schema), chosen[0].what, ...(chosen[0].blocks ? [tr('Trava a tabela enquanto roda.', 'It locks the table while it runs.')] : []), sqlItem(asScript(chosen.map((t) => t.sql)))], tr('Rodar', 'Run'));
    const out: string[] = [];
    for (const [i, t] of chosen.entries()) {
      const session = 'terminal:change';
      call.onCancel(() => void rpc('cancel', { id: c.id, session }).catch(() => {}));
      const r = await rpc('query', { id: c.id, session, sql: t.sql, mode: 'all', limit: 200, schema: null });
      out.push(`${names[i] ?? a.schema}:\n${r.results.map(resultText).join('\n')}`);
      if (r.results.some((x) => x.error)) throw new Error(out.join('\n\n'));
    }
    call.done(tr(`${chosen[0].label} em ${names[0] ? names.join(', ') : a.schema}`, `${chosen[0].label} in ${names[0] ? names.join(', ') : a.schema}`));
    return out.join('\n\n');
  },

  generate_rows: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    if (!traits(c.driver).editsRows) throw new Error('in ClickHouse use run_sql with generateRandom or numbers');
    const { name } = await object(c, a.schema, a.table);
    const d = await rpc('table', { id: c.id, schema: a.schema, name });
    const columns = await columnsOf(c, a.schema, name, call);
    const refs: Record<string, Cell[]> = {};
    for (const k of d.constraints) {
      if (k.kind !== 'foreign' || k.columns.length !== 1 || !k.refTable) continue;
      const q = quoteIdent(k.refColumns[0] ?? k.columns[0], c.driver);
      refs[k.columns[0]] = (await readOne(c, `SELECT ${q} FROM ${fullName(c, k.refSchema ?? a.schema, k.refTable)}`, call, { limit: 1000 })).rows.map((r) => r[0]);
    }
    const wanted: Record<string, Args> = a.columns ?? {};
    const unknown = Object.keys(wanted).find((n) => !d.columns.some((x) => x.name === n));
    if (unknown) throw new Error(`column not found: "${unknown}"`);
    const makers: Record<string, Maker> = {};
    for (const x of d.columns) {
      const w = wanted[x.name] ?? {};
      if (w.kind && !MAKERS.some(([id]) => id === w.kind)) throw new Error(`"${w.kind}" is not a kind of content. There is: ${MAKERS.map(([id]) => id).join(', ')}`);
      makers[x.name] = { ...suggest(x, x.name in refs), ...(w.kind ? { id: w.kind } : {}), ...(w.values ? { id: 'list' as const, options: w.values.join('\n') } : {}), ...(w.min !== undefined ? { min: w.min } : {}), ...(w.max !== undefined ? { max: w.max } : {}), ...(w.null_percent !== undefined ? { nulls: w.null_percent } : {}) };
      if (makers[x.name].id === 'sequence' && w.min === undefined) makers[x.name].min = Number((await readOne(c, `SELECT MAX(${quoteIdent(x.name, c.driver)}) FROM ${fullName(c, a.schema, name)}`, call)).rows[0]?.[0] ?? 0) + 1;
      if (makers[x.name].id === 'reference' && !refs[x.name]?.length && !x.nullable) throw new Error(`"${x.name}" needs rows in the table it references`);
    }
    const used = d.columns.filter((x) => makers[x.name].id !== 'skip');
    if (!used.length) throw new Error('every column was left with its default');
    const total = a.rows ?? 100;
    const rnd = chance(a.seed ?? Math.floor(Math.random() * 1e9));
    const rows = Array.from({ length: total }, (_, i) => used.map((x) => make(makers[x.name], i, rnd, x.dataType, refs[x.name])));
    await call.confirm(tr(`Criar ${total} linhas de teste em ${name}?`, `Create ${total} test rows in ${name}?`), [where(c, a.schema), rowsText(used.map((x) => x.name), rows.slice(0, 5))], tr('Criar', 'Create'));
    for (let i = 0; i < total; i += 500) {
      if (call.cancelled()) throw new Error(`canceled after ${i} rows`);
      const r = await rpc('saveChanges', { id: c.id, schema: a.schema, table: name, columns, changes: rows.slice(i, i + 500).map((v) => ({ kind: 'insert' as const, values: used.map((x, k) => ({ column: x.name, value: v[k] })) })), dryRun: false });
      if (!r.saved) throw new Error(`${r.error ? errorText(r.error) : 'not saved'}. ${i} rows were already saved`);
    }
    call.done(tr(`${total} linhas de teste em ${a.schema}.${name}`, `${total} test rows in ${a.schema}.${name}`));
    refresh(c, a.schema, [name]);
    return `created ${total} rows`;
  },

  rename_object: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    const o = await object(c, a.schema, a.name);
    if (!canRename(c.driver, o.kind, c.jdbc?.driver)) throw new Error(`"${o.name}" is a ${o.kind}; rename it with run_sql`);
    await confirmAndRun(c, a.schema, tr(`Renomear ${o.name} para ${a.new_name}?`, `Rename ${o.name} to ${a.new_name}?`), tr('Renomear', 'Rename'), [renameSql(c.driver, a.schema, o, a.new_name, c.jdbc?.driver)], [tr('Consultas, views e programas que usam o nome antigo deixam de funcionar.', 'Queries, views and programs that use the old name stop working.')], call);
    call.done(tr(`${o.name} agora se chama ${a.new_name}`, `${o.name} is now called ${a.new_name}`));
    refresh(c, a.schema, [o.name], true);
    return `renamed to ${a.new_name}`;
  },
};

const rowsTextOf = (rs: { columns: { name: string }[]; rows: Cell[][] }) => (rs.columns.length === 1 ? rs.rows.map((r) => String(r[0])).join('\n') : rowsText(rs.columns.map((c) => c.name), rs.rows));
