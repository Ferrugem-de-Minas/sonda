/** Pages with the numbers of saved queries, to present or to send as a file. */
import { invoke } from '@tauri-apps/api/core';
import { rpc } from '../api';
import { compose, contents, personal } from '../lib/reportPage';
import { tr } from '../lib/i18n';
import { connections } from '../state/connections.svelte';
import { workspace } from '../state/workspace.svelte';
import { reports, type Live, type Report, type ReportQuery } from '../state/reports.svelte';
import { absolute, find, hideText, restore, show, type Call, type Handler } from './bridge';
import { connection, noHidden, open, plain, target } from './common';

const named = (wanted: string) => find(reports.list, wanted, (r) => [r.id, r.name], 'report');
const undo = (before: Report[]) => restore(async () => plain(reports.list), plain(reports.list), async () => reports.replace(before));

/** Reads the numbers again; a connection may ask for its password in the window. */
async function fill(r: Report, call: Call): Promise<Live> {
  for (const id of new Set(r.queries.map((q) => q.connId))) {
    if (!connections.get(id)) throw new Error('a connection of this report was deleted; pass its queries again');
    await open(id, call);
  }
  const live = await reports.refresh(r.id);
  if (!live) throw new Error('the report was deleted');
  return live;
}
/** What came from the databases and what the page said, so that a broken page is fixed right away. */
async function told(live: Live): Promise<string> {
  if (live.error) return `the queries failed, so the page was not updated: ${hideText(live.error)}`;
  for (let i = 0; i < 25 && !live.said; i++) await new Promise((ok) => setTimeout(ok, 100));
  return [
    ...(live.data ? contents(live.data) : []),
    ...(live.cut.length ? [`cut at the limit of rows: ${live.cut.join(', ')}; bring totals instead`] : []),
    !live.said ? 'the page is not on screen, so its script was not checked' : live.said.ok ? 'the page ran without errors' : `the page has an error: ${hideText(live.said.text)}`,
  ].join('\n');
}

export const reportTools: Record<string, Handler> = {
  list_reports: async (a) => {
    if (!a.report) return reports.list.map((r) => show({ id: r.id, name: r.name, queries: r.queries.map((q) => q.name).join(', ') })).join('\n') || 'There are no reports.';
    const r = named(a.report);
    return hideText([`${r.id} ${r.name}`, ...r.queries.map((q) => `query ${q.name} in ${connections.get(q.connId)?.name ?? 'deleted connection'}${q.schema ? `, schema ${q.schema}` : ''}:\n${q.sql}`), 'page:', r.html].join('\n\n'));
  },

  save_report: async (a, call) => {
    const old = a.report ? named(a.report) : null;
    const name: string = (a.name ?? old?.name ?? '').trim();
    if (!name) throw new Error('missing "name"');
    if (!old && (!a.html || !a.queries?.length)) throw new Error('missing "html" or "queries"');
    noHidden([a.html, a.queries]);
    const queries: ReportQuery[] = [];
    for (const q of a.queries ?? []) {
      const c = connection(q.connection);
      if (!(await rpc('onlyReads', { sql: q.sql, dialect: c.driver }))) throw new Error(`"${q.name}": only queries that read can be in a report`);
      queries.push({ name: q.name, ...(q.title && { title: q.title }), connId: c.id, schema: q.schema ?? null, sql: q.sql });
    }
    const before = plain(reports.list);
    const r: Report = { id: old?.id ?? crypto.randomUUID().slice(0, 8), name, html: a.html ?? old!.html, queries: a.queries ? queries : plain(old!.queries), ...(old?.locked && { locked: true }) };
    reports.put(r);
    call.done(tr(`Relatório "${name}" salvo`, `Report "${name}" saved`), undo(before));
    const live = await fill(r, call);
    workspace.openReport(r.id);
    return `saved ${r.id} and opened in the window\n${await told(live)}`;
  },

  refresh_report: async (a, call) => {
    const r = named(a.report);
    return told(await fill(r, call));
  },

  export_report: async (a, call) => {
    const r = named(a.report);
    const path = absolute(a.path);
    if (!/\.html$/i.test(path)) throw new Error('the path must end in .html');
    const live = await fill(r, call);
    if (live.error || !live.data) throw new Error(hideText(live.error ?? 'there are no numbers'));
    const data = plain(live.data);
    const who = personal(data);
    await call.confirm(tr(`Salvar o relatório "${r.name}" num arquivo?`, `Save the report "${r.name}" to a file?`), [
      path,
      tr('Quem receber o arquivo consegue ler todos estes dados:', 'Whoever gets the file can read all of this data:'),
      ...contents(data),
      ...(who.length ? [tr(`Atenção, pode haver dado pessoal ou segredo em: ${who.join(', ')}`, `Careful, there may be personal data or secrets in: ${who.join(', ')}`)] : []),
    ], tr('Salvar', 'Save'));
    await target(path, call);
    await invoke('write_text_file', { path, text: compose(r.html, r.name, data, true) });
    call.done(tr(`Relatório salvo em ${path}`, `Report saved to ${path}`));
    return `saved to ${path}; opened in a browser, its button "${tr('Salvar em PDF', 'Save as PDF')}" makes a PDF`;
  },

  delete_report: async (a, call) => {
    const r = named(a.report);
    const before = plain(reports.list);
    reports.remove(r.id);
    for (const t of [...workspace.tabs]) if (t.kind === 'report' && t.report === r.id) workspace.closeTab(t.id);
    call.done(tr(`Relatório "${r.name}" excluído`, `Report "${r.name}" deleted`), undo(before));
    return 'deleted';
  },
};
