import { invoke } from '@tauri-apps/api/core';
import { rpc } from '../api';
import { apply, extract, type Extracted } from '../lib/extraction/extract';
import { signature } from '../lib/extraction/source';
import { cleanName } from '../lib/extraction/spec';
import { crossSql } from '../lib/sql/cross';
import { tr } from '../lib/i18n';
import { assistant } from '../state/assistant.svelte';
import { OpenFile, sheets } from '../state/sheets.svelte';
import { workspace } from '../state/workspace.svelte';
import { countMatches, crossing, guessKeys } from '../features/sheets/crossing';
import { absolute, hideText, type Handler } from './bridge';
import { connection, object, open, refresh, readOne, resultText, rowsText } from './common';

async function needClaude() {
  if (!assistant.status) await assistant.loadStatus();
  if (!sheets.active) throw new Error('files only become tables this way while Claude Code is installed and signed in on this computer; view_assistant says what is missing');
}

export const sheetTools: Record<string, Handler> = {
  load_file: async (a, call) => {
    await needClaude();
    const path = absolute(a.file);
    const name = path.split(/[\\/]/).pop()!;
    const size = await invoke<number>('file_size', { path });
    const file = await OpenFile.open({ name, size, part: (from, to) => invoke<ArrayBuffer>('read_file_part', { path, from, to }) }, a.sheet ?? null);
    let e: Extracted | null = null;
    try {
      let first: string[][] = [];
      for await (const b of file.blocks()) {
        first = b.rows;
        break;
      }
      const mark = signature(file.kind, first);
      const known = a.instructions ? null : sheets.known(mark);
      let stop = false;
      call.onCancel(() => (stop = true));
      const tools = { sink: await sheets.stages(), stopped: () => stop };
      if (known) e = await apply(file, known.spec, known.code, tools).then((x) => x.result, () => null);
      if (!e?.count || e.problems.count) {
        await e?.sink.drop();
        e = null;
        const hide = a.hide_personal ?? true;
        await call.confirm(
          tr('Preparar este arquivo com o Claude?', 'Prepare this file with Claude?'),
          [path, hide ? tr('Até 34 linhas de exemplo vão ao Claude, com nomes e documentos trocados por outros de mentira.', 'Up to 34 sample lines go to Claude, with names and documents swapped for made up ones.') : tr('Até 34 linhas de exemplo vão ao Claude como estão no arquivo.', 'Up to 34 sample lines go to Claude as they are in the file.'), tr('Ele escreve um programa, que roda isolado neste computador.', 'It writes a program, which runs isolated on this computer.')],
          tr('Preparar', 'Prepare'),
        );
        e = await extract({ file: name, source: file, wish: a.instructions ?? '', hide }, { ...tools, ask: (p) => assistant.writeProgram(p, (s) => call.onCancel(() => ((stop = true), s()))) });
      }
      const taken = await sheets.tables();
      let table = cleanName(a.table ?? known?.table ?? e.spec.table) || 'data';
      if (!a.table && !known) for (let i = 2, base = table; taken.includes(table); i++) table = `${base}_${i}`;
      if (taken.includes(table)) await call.confirm(tr(`Trocar as linhas de ${table}?`, `Replace the rows of ${table}?`), [path, tr(`${e.count} linhas entram no lugar das que estão lá.`, `${e.count} rows take the place of the ones there.`)], tr('Trocar', 'Replace'));
      const t = await sheets.keep(e, e.spec.fields, table, { file: name, signature: mark });
      const { count, spec, shown, skipped, odd, problems, blanks } = e;
      e = null;
      refresh(connection(t.connId), t.schema, [t.table]);
      call.done(tr(`${count} linhas de ${name} em ${table}`, `${count} rows of ${name} in ${table}`));
      return hideText(
        [
          `${count} row(s) in the table ${t.table} of the connection ${t.connId} (schema ${t.schema}); each value was checked against the file`,
          file.info.sheets.length > 1 ? `sheets: ${file.info.sheets.join(', ')} (read: ${file.info.sheet})` : '',
          ...spec.fields.map((x) => `  ${x.name}: ${x.type}${blanks[x.key] ? ` (empty in ${blanks[x.key]} line(s), and the check can't tell if the text had it)` : ''}`),
          rowsText(spec.fields.map((x) => x.name), shown.slice(0, 5).map((x) => x.row)),
          skipped.count ? `${skipped.count} line(s) that are not data were skipped:` : '',
          ...skipped.reasons.slice(0, 10).map((x) => `  ${x.count}: ${x.reason}`),
          odd.count ? `${odd.count} line(s) were left out but LOOK LIKE DATA; tell the user:` : '',
          ...odd.list.slice(0, 10).map((x) => `  line ${x.line}: ${x.reason}`),
          problems.count ? `${problems.count} line(s) had a problem and were LEFT OUT; tell the user:` : '',
          ...problems.list.slice(0, 10).map((x) => `  line ${x.line}: ${x.problem}`),
          'Use cross_file to look for its rows in another database.',
        ]
          .filter(Boolean)
          .join('\n'),
      );
    } finally {
      file.close();
      await e?.sink.drop().catch(() => {});
    }
  },

  cross_file: async (a, call) => {
    await needClaude();
    const sheet = sheets.get(a.table);
    if (!sheet) throw new Error(`there is no file loaded as "${a.table}". There is: ${sheets.list.map((s) => s.table).join(', ') || 'none, use load_file'}`);
    const c = await open(a.connection, call);
    const other = (await object(c, a.schema, a.other_table)).name;
    const columns = (await rpc('table', { id: c.id, schema: a.schema, name: other })).columns.map((x) => x.name);
    const mine = sheet.spec.fields.map((x) => x.name);
    const guess = guessKeys(sheet.table, mine, other, columns);
    const [key, otherKey] = [a.key ?? guess?.[0], a.other_key ?? guess?.[1]];
    if (!mine.includes(key) || !columns.includes(otherKey)) throw new Error(`say which columns match in "key" and "other_key". ${sheet.table}: ${mine.join(', ')}. ${other}: ${columns.join(', ')}`);
    const made = await crossing({ table: sheet.table, key, connId: c.id, schema: a.schema, other, columns, otherKey, show: a.show ?? 'all', loose: false });
    if (!made) throw new Error("the joined connection couldn't be opened; the Sonda window says why");
    const n = await countMatches(made.joined, made.cross);
    const loose = a.ignore_format ?? n.loose > n.exact;
    const sql = crossSql({ ...made.cross, loose });
    workspace.newSqlTab(made.joined.id, sql);
    const rs = await readOne(made.joined, sql, call, { limit: a.limit ?? 50 });
    return [
      `${key} = ${otherKey}: ${loose ? n.loose : n.exact} of ${n.total} line(s) have a match${n.loose > n.exact ? ` (${n.exact} comparing the keys exactly, ${n.loose} ignoring punctuation, spaces and zeros at the left)` : ''}`,
      `The query is open in an editor of the connection ${made.joined.name} (${made.joined.id}):`,
      sql,
      resultText(rs),
    ].join('\n');
  },
};
