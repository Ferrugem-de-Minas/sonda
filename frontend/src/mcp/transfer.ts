import { traits } from '../lib/traits';
import { invoke } from '@tauri-apps/api/core';
import { decodeText, rpc } from '../api';
import { tr } from '../lib/i18n';
import { nativeBackups, reason } from '../state/nativeBackups.svelte';
import { fileName, safeBackups, stamp } from '../state/safeBackups.svelte';
import { catalog } from '../state/catalog.svelte';
import { prefs } from '../state/prefs.svelte';
import type { CopyTableResult } from '../api/generated/CopyTableResult';
import type { CsvOptions } from '../api/generated/CsvOptions';
import type { CsvPreview } from '../api/generated/CsvPreview';
import type { DumpSummary } from '../api/generated/DumpSummary';
import { absolute, hideText, type Args, type Call, type Handler } from './bridge';
import { errorText, fullName, label, message, object, open, refresh, rowsText, sqlItem, target, writable } from './common';

const fold = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

function base64(bytes: Uint8Array) {
  let bin = '';
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin);
}

interface Loaded {
  text: string;
  options: CsvOptions;
  preview: CsvPreview;
  notes: string[];
}

async function load(a: Args, id: string): Promise<Loaded> {
  const raw = await invoke<ArrayBuffer>('read_file', { path: absolute(a.file) });
  const ext = a.file.split('.').pop()!.toLowerCase();
  const notes: string[] = [];
  let text: string;
  let options: CsvOptions;
  if (ext === 'json' || ['xlsx', 'xlsm', 'xls', 'ods'].includes(ext)) {
    const conv =
      ext === 'json'
        ? await rpc('convertImport', { format: 'json', text: decodeText(raw, 'utf-8').text, base64: null, sheet: null })
        : await rpc('convertImport', { format: 'excel', text: null, base64: base64(new Uint8Array(raw)), sheet: a.sheet ?? null });
    text = conv.csv;
    // A converted file is CSV with a header and \N for NULL.
    options = { delimiter: ',', header: true, emptyIsNull: false, trim: false, nullText: '\\N' };
    if (conv.sheets.length) notes.push(`sheets: ${conv.sheets.join(', ')} (read: ${conv.sheet})`);
    if (conv.note) notes.push(conv.note);
  } else {
    const d = decodeText(raw, a.encoding ?? 'auto');
    text = d.text;
    options = { delimiter: a.delimiter ?? null, header: a.header ?? true, emptyIsNull: a.empty_is_null ?? true, trim: false, nullText: a.null_text ?? null };
    notes.push(`encoding: ${d.encoding}`);
  }
  return { text, options, notes, preview: await rpc('csvPreview', { id, text, options }) };
}

const copied = (r: CopyTableResult) => `${r.table}: ${r.result.error ? `error, ${errorText(r.result.error)}` : `${r.result.rows} row(s)`}${r.result.note ? ` (${r.result.note})` : ''}`;

async function both(a: Args, call: Call) {
  const src = await open(a.source, call);
  const dst = await open(a.target, call);
  return { src, dst, arg: { sourceId: src.id, sourceSchema: a.source_schema as string, targetId: dst.id, targetSchema: a.target_schema as string } };
}

/** Statements sent at a time, so the run can stop between them. */
const CHUNK = 200;

export const transfer: Record<string, Handler> = {
  export_data: async (a, call) => {
    const c = await open(a.connection, call);
    const path = absolute(a.path);
    if (!a.sql === !a.table) throw new Error('use "sql" or "table"');
    if (a.table && !a.schema) throw new Error('missing "schema"');
    const name = a.table && fullName(c, a.schema, (await object(c, a.schema, a.table)).name);
    const sql: string = a.sql ?? `SELECT * FROM ${name}${a.where?.trim() ? `\nWHERE ${a.where}` : ''}`;
    if (!(await rpc('onlyReads', { sql, dialect: c.driver })) || (await rpc('split', { sql, dialect: c.driver })).length !== 1) throw new Error('export one query that only reads');
    await target(path, call);
    const rows = await invoke<number>('export_file', { req: { id: c.id, sql, schema: a.schema ?? null, format: a.format, table: name ?? null }, path });
    call.done(tr(`Exportado para ${path}`, `Exported to ${path}`));
    return `${rows} row(s) saved to ${path}`;
  },

  preview_import: async (a, call) => {
    const c = await open(a.connection, call);
    const { preview: p, notes } = await load(a, c.id);
    return hideText(
      [
        ...notes,
        `${p.totalRows} row(s)`,
        ...p.columns.map((x) => `  ${x.name}: ${x.guessed}, ${x.sqlType}${x.hasNull ? ', has NULL' : ''}`),
        rowsText(p.columns.map((x) => x.name), p.rows.slice(0, 10)),
      ].join('\n'),
    );
  },

  import_file: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    const { text, options, preview } = await load(a, c.id);
    const existing = a.create ? null : await rpc('table', { id: c.id, schema: a.schema, name: (await object(c, a.schema, a.table)).name });
    const table: string = existing?.name ?? a.table;
    const same = (x: string, y: string) => fold(x).replace(/[^a-z0-9]/g, '') === fold(y).replace(/[^a-z0-9]/g, '');
    const clean = (n: string) => fold(n).replace(/[^a-z0-9_]+/g, '_').replace(/^_+|_+$/g, '').replace(/^(\d)/, 'c_$1') || 'col';
    const chosen: Args[] = a.columns ?? preview.columns.map((x) => ({ from: x.name }));
    const columns = chosen.flatMap((x) => {
      const source = preview.columns.findIndex((k) => k.name === x.from);
      if (source < 0) throw new Error(`the file has no column "${x.from}". There is: ${preview.columns.map((k) => k.name).join(', ')}`);
      const to = x.to ?? (existing ? (existing.columns.find((k) => k.name === x.from) ?? existing.columns.find((k) => same(k.name, x.from)))?.name : clean(x.from));
      if (existing && to && !existing.columns.some((k) => k.name === to)) throw new Error(`the table has no column "${to}"`);
      return to ? [{ source, target: to as string, sqlType: existing ? null : ((x.type ?? preview.columns[source].sqlType) as string) }] : [];
    });
    if (!columns.length) throw new Error('no column of the file matches the table; use "columns"');
    const arg = { id: c.id, schema: a.schema, table, create: !existing, replace: !!existing && !!a.replace, text, options, columns };
    const plan = await rpc('importCsv', { ...arg, dryRun: true });
    if (plan.error) throw new Error(errorText(plan.error));
    const left = preview.columns.filter((_, i) => !columns.some((x) => x.source === i)).map((x) => x.name);
    await call.confirm(
      tr(`Importar ${preview.totalRows} linhas em ${table}?`, `Import ${preview.totalRows} rows into ${table}?`),
      [label(c), a.file, ...(arg.replace ? [tr('As linhas que já estão na tabela são apagadas antes.', 'The rows already in the table are deleted first.')] : []), ...(left.length ? [tr(`Colunas do arquivo que ficam de fora: ${left.join(', ')}`, `Columns of the file left out: ${left.join(', ')}`)] : []), sqlItem(plan.statements.map((s) => sqlItem(s, 1200)).join(';\n\n'))],
      tr('Importar', 'Import'),
    );
    const r = await rpc('importCsv', arg);
    if (r.error) throw new Error(`${errorText(r.error)}${r.failedRows ? ` (data rows ${r.failedRows.join(' to ')})` : ''}. ${r.partial ? `${r.rows} earlier row(s) stayed` : 'Nothing was saved'}`);
    call.done(tr(`${r.rows} linhas importadas em ${a.schema}.${table}`, `${r.rows} rows imported into ${a.schema}.${table}`));
    refresh(c, a.schema, [table]);
    return `${r.rows} row(s) imported${left.length ? `; columns left out: ${left.join(', ')}` : ''}${r.note ? `. ${r.note}` : ''}`;
  },

  copy_tables: async (a, call) => {
    const { src, dst, arg } = await both(a, call);
    writable(dst);
    const copy = { ...arg, tables: a.tables, mode: a.mode ?? 'create' };
    const plan = await rpc('copyTables', { ...copy, dryRun: true });
    const bad = plan.find((r) => r.result.error);
    if (bad) throw new Error(copied(bad));
    await call.confirm(
      tr(`Copiar ${a.tables.length === 1 ? a.tables[0] : `${a.tables.length} tabelas`}?`, `Copy ${a.tables.length === 1 ? a.tables[0] : `${a.tables.length} tables`}?`),
      [tr(`De ${label(src)}, ${a.source_schema}`, `From ${label(src)}, ${a.source_schema}`), tr(`Para ${label(dst)}, ${a.target_schema}`, `To ${label(dst)}, ${a.target_schema}`), a.tables.join(', '), ...(a.mode === 'replace' ? [tr('As linhas que já estão no destino são apagadas antes.', 'The rows already at the target are deleted first.')] : []), sqlItem(plan.flatMap((r) => r.result.statements).map((s) => sqlItem(s, 800)).join(';\n\n'))],
      tr('Copiar', 'Copy'),
    );
    const r = await rpc('copyTables', copy);
    call.done(tr(`Tabelas copiadas para ${dst.name}, ${a.target_schema}: ${a.tables.join(', ')}`, `Tables copied to ${dst.name}, ${a.target_schema}: ${a.tables.join(', ')}`));
    refresh(dst, a.target_schema, a.tables);
    return r.map(copied).join('\n');
  },

  compare_schemas: async (a, call) => {
    const d = await rpc('compareSchemas', (await both(a, call)).arg);
    const words = { onlySource: 'only at the source', onlyTarget: 'only at the target', changed: 'different', same: 'equal' };
    const different = d.tables.filter((t) => t.status !== 'same');
    return [
      ...different.map((t) => `${t.name}: ${words[t.status]}${t.changes.length ? `\n  ${t.changes.join('\n  ')}` : ''}${a.with_sql && t.statements.length ? `\n${t.statements.map((s) => `${s};`).join('\n')}` : ''}`),
      `${d.tables.length - different.length} table(s) equal`,
      ...(d.sameDialect ? [] : ['different kinds of database: there is no SQL']),
      ...d.notes,
    ].join('\n');
  },

  compare_data: async (a, call) => {
    const { arg } = await both(a, call);
    const d = await rpc('compareData', { ...arg, table: a.table, filter: a.where ?? null });
    return hideText(
      [
        `source ${d.sourceRows} row(s), target ${d.targetRows} row(s); key ${d.key.join(', ')}`,
        `only at the source ${d.onlySource}, only at the target ${d.onlyTarget}, changed ${d.changed}, equal ${d.same}`,
        ...(d.skippedColumns.length ? [`columns not compared: ${d.skippedColumns.join(', ')}`] : []),
        ...d.samples.slice(0, 30).map((s) => `${s.status} ${s.key.join(', ')}${s.columns.length ? `: ${s.columns.map((k) => `${k} ${rowsText([k], [[s.source?.[d.columns.indexOf(k)] ?? null]]).split('\n')[1]} → ${rowsText([k], [[s.target?.[d.columns.indexOf(k)] ?? null]]).split('\n')[1]}`).join('; ')}` : ''}`),
        ...(a.with_sql && d.script ? ['', d.script, ...(d.scriptTruncated ? ['… the SQL was cut'] : [])] : []),
      ].join('\n'),
    );
  },

  backup_schema: async (a, call) => {
    const c = await open(a.connection, call);
    const path = absolute(a.path);
    const req = { id: c.id, schema: a.schema, tables: a.tables ?? [], structure: a.structure ?? true, data: a.data ?? true, drop: !!a.drop_first, code: a.code ?? true };
    if (!req.structure && !req.data) throw new Error('choose "structure", "data" or both');
    for (const t of req.tables) await object(c, a.schema, t);
    await target(path, call);
    const s = await invoke<DumpSummary>('dump_file', { req, path });
    call.done(tr(`Backup de ${a.schema} em ${path}`, `Backup of ${a.schema} in ${path}`));
    return [`saved to ${path}: ${s.tables} table(s), ${s.rows} row(s), ${s.other} other object(s)`, ...s.notes].join('\n');
  },

  tested_backup: async (a, call) => {
    const c = await open(a.connection, call);
    const tools = safeBackups.tools();
    const plan = await rpc('safePlan', { id: c.id, tools });
    if (!plan.supported) throw new Error('only direct connections to PostgreSQL, MySQL and SQLite; use backup_schema');
    call.onCancel(() => safeBackups.cancel(c.id));
    const trouble = (t: { title: string; advice: string; raw: string } | null | undefined) => (t ? `${t.title} ${t.advice}\n${t.raw}` : 'failed');
    const need = (key: string) => {
      if (!a[key]) throw new Error(`"${key}" is required to ${a.action}`);
      return String(a[key]);
    };
    switch (a.action) {
      case 'list':
        return plan.backups.map((b) => `${new Date(b.at).toISOString()} ${b.path}: ${b.database}, ${b.bytes} bytes, ${b.test ? (b.test.ok ? 'tested' : `test failed: ${b.test.problem?.title ?? ''}`) : 'not tested'}`).join('\n') || 'no backups of this connection';
      case 'check': {
        const r = await rpc('safeCheck', { id: c.id, path: absolute(need('path')), tools });
        return JSON.stringify({ ...r, backup: undefined }, null, 1);
      }
      case 'restore': {
        const path = absolute(need('path'));
        const check = await rpc('safeCheck', { id: c.id, path, tools });
        const stop = check.findings.find((f) => f.kind === 'blocks');
        if (stop) throw new Error(`${stop.title} ${stop.advice}`);
        const into = a.new_database ?? check.suggested;
        await call.confirm(tr(`Restaurar em ${into}?`, `Restore to ${into}?`), [label(c), path, ...check.findings.map((f) => `${f.title} ${f.advice}`), tr('O banco atual não é tocado.', 'The current database is not touched.')], tr('Restaurar', 'Restore'));
        const p = await safeBackups.restore(c.id, path, into, check.withoutOwners, check.missingExtensions);
        if (p.state !== 'done' || !p.restored) throw new Error(p.state === 'cancelled' ? 'canceled' : trouble(p.problem));
        call.done(tr(`Backup ${path} restaurado em ${into}`, `Backup ${path} restored to ${into}`));
        return `restored to ${into}: ${p.restored.tables} tables, ${p.restored.rows} rows${p.problem ? `, but different from the original: ${p.problem.raw}` : p.restored.compared ? ', the same as when the backup was made' : ''}`;
      }
      case 'connect': {
        const made = await safeBackups.connect(c.id, need('new_database'));
        call.done(tr(`Conexão "${made.name}" criada`, `Connection "${made.name}" created`));
        return `connection "${made.name}" created`;
      }
      case 'replace_current': {
        writable(c);
        const made = need('new_database');
        const current = c.database || 'postgres';
        await call.ask(tr(`Trocar ${current} por ${made}?`, `Replace ${current} with ${made}?`), [label(c), tr('O atual fica guardado com outro nome. Quem estiver conectado cai.', 'The current one is kept with another name. Whoever is connected is disconnected.')], tr('Trocar', 'Replace'), [{ key: 'name', label: tr(`Digite ${current} para confirmar`, `Type ${current} to confirm`), match: current }]);
        const old = await safeBackups.swap(c.id, made);
        call.done(tr(`${current} trocado por ${made}`, `${current} replaced with ${made}`));
        return `done; the old database is now ${old}`;
      }
      default: {
        const path = a.path ? absolute(a.path) : `${plan.folder}/${fileName(c.name, traits(c.driver).schemaIsDatabase ? (a.database ?? plan.databases[0] ?? '') : '', stamp())}.${plan.extension}`;
        const test = a.test ?? !plan.cannotTest;
        if (test && plan.cannotTest) throw new Error(`${plan.cannotTest} Use "test": false`);
        // The test creates and drops a database on that server.
        if (test && c.environment === 'production' && !traits(c.driver).file) await call.confirm(tr(`Testar o backup em ${c.name}?`, `Test the backup on ${c.name}?`), [label(c), tr('Cria um banco temporário na produção, restaura nele e apaga.', 'Creates a temporary database in production, restores into it and drops it.')], tr('Fazer e testar', 'Back up and test'));
        const p = await safeBackups.backup(c.id, path, a.database ?? (traits(c.driver).schemaIsDatabase ? plan.databases[0] : null), test);
        if (p.state !== 'done' || !p.backup) throw new Error(p.state === 'cancelled' ? 'canceled' : trouble(p.problem));
        call.done(tr(`Backup de "${c.name}" em ${path}`, `Backup of "${c.name}" in ${path}`));
        const t = p.backup.test;
        const rows = Object.values(p.backup.rows);
        return `saved to ${path}: ${p.backup.bytes} bytes, ${rows.length} tables, ${rows.reduce((x: number, n) => x + (n ?? 0), 0)} rows; ${t ? (t.ok ? 'tested: it can be restored' : `THE TEST FAILED: ${trouble(t.problem)}`) : 'not tested'}${p.backup.notes.length ? `\n${p.backup.notes.join('\n')}` : ''}`;
      }
    }
  },

  native_backup: async (a, call) => {
    const c = await open(a.connection, call);
    const tools = prefs.settings.toolsFolder || null;
    const found = await rpc('nativeTools', { id: c.id, folder: tools });
    if (!found.program) throw new Error('only direct connections to PostgreSQL and MySQL have programs for this; use backup_schema');
    if (!found.dump) throw new Error(`${found.program} is not in this computer; install the client programs of the database, or set tools_folder with edit_settings`);
    const path = absolute(a.path);
    const wait = async (kind: 'backup' | 'restore', jobId: string) => {
      call.onCancel(() => void rpc('nativeCancel', { jobId }).catch(() => {}));
      const p = await nativeBackups.follow({ jobId, connId: c.id, kind, path });
      if (p.state !== 'done') throw new Error(p.state === 'cancelled' ? 'canceled' : `${reason(p.log)}\n\n${p.log.slice(-15).join('\n')}`);
      return p;
    };
    if (a.action === 'restore') {
      writable(c);
      await call.confirm(tr(`Carregar o backup em ${c.name}?`, `Load the backup into ${c.name}?`), [label(c), path, ...(a.drop_first ? [tr('O que existir com os mesmos nomes é apagado antes.', 'Whatever exists with the same names is dropped first.')] : []), tr('Um backup pode rodar qualquer comando no banco.', 'A backup can run any command in the database.')], tr('Carregar', 'Load'));
      const { jobId } = await rpc('nativeRestore', { id: c.id, path, database: a.schemas?.[0] ?? null, clean: !!a.drop_first, noOwner: !!a.no_owner, oneTransaction: a.all_or_nothing ?? true, jobs: a.jobs ?? 1, tools });
      await wait('restore', jobId);
      call.done(tr(`Backup ${path} carregado em "${c.name}"`, `Backup ${path} loaded into "${c.name}"`));
      return 'loaded';
    }
    if (await invoke<boolean>('path_exists', { path })) throw new Error(`${path} already exists; choose another name`);
    const { jobId } = await rpc('nativeBackup', { id: c.id, path, format: a.format ?? (traits(c.driver).ownDump ?? 'custom'), content: a.content ?? 'all', schemas: a.schemas ?? [], tables: a.tables ?? [], clean: !!a.drop_first, noOwner: !!a.no_owner, jobs: a.jobs ?? 1, tools });
    const p = await wait('backup', jobId);
    call.done(tr(`Backup de "${c.name}" em ${path}`, `Backup of "${c.name}" in ${path}`));
    return `saved to ${path}: ${p.bytes} bytes in ${Math.round(p.elapsedMs / 1000)} s`;
  },

  run_sql_file: async (a, call) => {
    const c = await open(a.connection, call);
    writable(c);
    const canUndo = traits(c.driver).undoesScripts;
    const tx = a.all_or_nothing ?? (canUndo && !a.skip_errors);
    if (tx && !canUndo) throw new Error('all_or_nothing only works in PostgreSQL and SQLite');
    if (tx && a.skip_errors) throw new Error('use "all_or_nothing" or "skip_errors", not both');
    const text = await invoke<string>('read_text_file', { path: absolute(a.file) });
    const list = await rpc('split', { sql: text, dialect: c.driver });
    if (!list.length) throw new Error('the file has no statements');
    const drops = list.filter((s) => /^\s*(?:--[^\n]*\n\s*)*DROP\s/i.test(s.text)).length;
    await call.confirm(
      tr(`Rodar o arquivo ${a.file}?`, `Run the file ${a.file}?`),
      [
        `${label(c)}${a.schema ? `, ${a.schema}` : ''}`,
        tr(`${list.length} comandos, ${drops} deles apagam objetos.`, `${list.length} statements, ${drops} of them drop objects.`),
        tx ? tr('Se algum falhar, tudo é desfeito.', 'If one fails, everything is undone.') : a.skip_errors ? tr('Comandos com erro são pulados.', 'Statements with errors are skipped.') : tr('Para no primeiro erro; o que já rodou fica.', 'Stops at the first error; what already ran stays.'),
        sqlItem(text, 3000),
      ],
      tr('Rodar', 'Run'),
    );
    const session = 'terminal:file';
    const failed: string[] = [];
    let ran = 0;
    let stopped = false;
    call.onCancel(() => void rpc('cancel', { id: c.id, session }).catch(() => {}));
    try {
      for (let i = 0; i < list.length && !stopped; i += CHUNK) {
        if (call.cancelled()) stopped = true;
        else {
          const part = list.slice(i, i + CHUNK);
          const r = await rpc('query', { id: c.id, session, sql: text.slice(part[0].start, part[part.length - 1].end), mode: 'all', limit: 1, continueOnError: !!a.skip_errors, manualCommit: tx, schema: a.schema ?? null });
          r.results.forEach((rs, j) => {
            if (rs.error) failed.push(`statement ${i + j + 1}: ${errorText(rs.error)}\n  ${rs.statement.slice(0, 200)}`);
            else ran++;
          });
          if (failed.length && !a.skip_errors) stopped = true;
        }
      }
      if (tx) await rpc('endTransaction', { id: c.id, session, commit: !stopped });
    } catch (e) {
      if (tx) await rpc('endTransaction', { id: c.id, session, commit: false }).catch(() => {});
      throw new Error(`${message(e)}. ${tx ? 'Everything was undone' : `${ran} statement(s) ran`}`);
    } finally {
      void rpc('closeSession', { id: c.id, session }).catch(() => {});
      void catalog.loadSchemas(c.id);
    }
    if (stopped) throw new Error(`${failed.join('\n') || 'canceled'}\n${tx ? 'Everything was undone' : `${ran} statement(s) ran and stayed`}`);
    call.done(tr(`Arquivo ${a.file} rodado em "${c.name}"`, `File ${a.file} run in "${c.name}"`));
    return [`${ran} statement(s) ran`, ...(failed.length ? [`${failed.length} failed:`, ...failed.slice(0, 50)] : [])].join('\n');
  },
};
