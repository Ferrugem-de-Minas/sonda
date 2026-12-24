/** Running SQL from an editor and what comes back. */
import { traits } from '../lib/traits';
import { exportResult as exportFile, exportTo, readSqlFile, rpc } from '../api';
import type { ExportFormat } from '../api/generated/ExportFormat';
import type { Dialect, ResultSet } from '../api/types';
import { explainSql } from '../lib/dialects.svelte';
import { tr } from '../lib/i18n';
import { commands, findVariables, plan, substituteVariables, type Step } from '../lib/script';
import { catalog } from './catalog.svelte';
import { connections } from './connections.svelte';
import { journal } from './journal.svelte';
import { library } from './library.svelte';
import { prefs } from './prefs.svelte';
import { persist, store } from './storage';
import type { ShownResult, SqlTab } from './types';
import { ui } from './ui.svelte';

class Runner {
  /** Last values typed for ${name} and :name variables. */
  variables = $state<Record<string, string>>(store('sonda.variables', {}));

  rememberVariables(v: Record<string, string>) {
    Object.assign(this.variables, v);
    persist('sonda.variables', $state.snapshot(this.variables));
  }

  /** The schema a SQL tab runs in: the one picked in its toolbar, else the connection's default. */
  sqlSchema(tab: { connId: string; schema?: string | null }): string | undefined {
    if (tab.schema) return tab.schema;
    const list = catalog.schemas[tab.connId];
    if (!list) return undefined;
    const info = connections.servers[tab.connId];
    return (list.find((s) => s.name === info?.database && !s.system) ?? list.find((s) => s.name === 'public') ?? list.find((s) => !s.system))?.name;
  }

  /** Asks for the values of ${name} and :name variables; null when cancelled. */
  askVariables(names: string[]): Promise<Record<string, string> | null> {
    return new Promise((resolve) => {
      const values: Record<string, string> = {};
      for (const n of names) values[n] = this.variables[n] ?? '';
      ui.dialog = { kind: 'variables', names, values, resolve };
    });
  }

  async run(tab: SqlTab, mode: 'current' | 'all' | 'selection', cursor: number, selection?: { from: number; to: number; text: string }) {
    if (tab.running) return;
    if (!(await connections.ensureConnected(tab.connId))) return;
    const dialect = connections.get(tab.connId)?.driver ?? 'postgres';
    let params: { sql: string; mode: string; base: number; cursor: number } =
      mode === 'selection' && selection
        ? { sql: selection.text, mode: 'all', base: selection.from, cursor: 0 }
        : { sql: tab.sql, mode, cursor, base: 0 };
    if (commands(tab.sql, dialect).length) return this.runScript(tab, mode, cursor, dialect, selection);
    // Variables: only the statement that runs is asked about.
    if (mode === 'current') {
      const stmts = await rpc('split', { sql: tab.sql, dialect });
      const cur = stmts.find((s) => cursor >= s.start && cursor <= s.end + 1) ?? [...stmts].reverse().find((s) => s.start <= cursor) ?? stmts[0];
      if (cur && findVariables(cur.text, dialect).length) params = { sql: cur.text, mode: 'all', base: cur.start, cursor: 0 };
    }
    const names = findVariables(params.sql, dialect);
    if (names.length) {
      const values = await this.askVariables(names);
      if (!values) return;
      this.rememberVariables(values);
      params = { ...params, sql: substituteVariables(params.sql, values, dialect) };
    }
    let runs = params.sql;
    if (params.mode === 'current' && connections.isProduction(tab.connId)) {
      const stmts = await rpc('split', { sql: runs, dialect });
      const at = params.cursor;
      runs = (stmts.find((s) => at >= s.start && at <= s.end + 1) ?? [...stmts].reverse().find((s) => s.start <= at) ?? stmts[0])?.text ?? runs;
    }
    if (!(await connections.mayChange(tab.connId, runs))) return;
    tab.running = true;
    tab.startedAt = performance.now();
    tab.lastMode = mode;
    try {
      const r = await rpc('query', {
        id: tab.connId,
        session: tab.id,
        schema: this.sqlSchema(tab),
        limit: prefs.rowLimit,
        manualCommit: tab.manualCommit,
        ...params,
      });
      this.showResults(tab, r.results, r.inTransaction);
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.running = false;
    }
  }

  private showResults(tab: SqlTab, results: ResultSet[], inTransaction: boolean) {
    tab.inTransaction = inTransaction;
    tab.plan = null;
    // The same query run again keeps the way it was shown.
    const before = new Map(tab.results.map((x) => [x.statement, x]));
    const pinned = tab.results.filter((x) => x.pinned);
    for (const x of pinned) x.start = -1;
    const fresh = results.map((x): ShownResult => ({ ...x, view: before.get(x.statement)?.view, chart: before.get(x.statement)?.chart, computed: before.get(x.statement)?.computed }));
    tab.results = [...pinned, ...fresh];
    const firstError = fresh.findIndex((x) => x.error);
    const rows = fresh.map((x) => x.isQuery).lastIndexOf(true);
    tab.activeResult = pinned.length + (firstError >= 0 ? firstError : rows >= 0 ? rows : Math.max(0, fresh.length - 1));
    for (const x of results) if (!/^@/.test(x.statement)) journal.remember({ sql: x.statement, connId: tab.connId, at: Date.now(), ms: x.durationMs, ok: !x.error, ...(x.error ? { error: x.error.message } : {}) });
    if (results.some((x) => !x.error && !x.isQuery)) catalog.refreshTreeAfterChange(tab.connId, results);
  }

  /** Text for `@include`: a saved script, or a file of this computer. */
  async includedScript(path: string, from: string | null): Promise<{ name: string; text: string }> {
    const folder = from?.replace(/[^/\\]*$/, '') ?? '';
    const wanted = /\.\w+$/.test(path) ? path : `${path}.sql`;
    const absolute = /^(\/|~|[A-Za-z]:[\\/])/.test(wanted);
    // `../x.sql` beside a saved script
    const clean = (p: string) => p.split('/').reduce<string[]>((l, x) => (x === '..' ? l.slice(0, -1) : x === '.' || !x ? l : [...l, x]), []).join('/');
    const known = (p: string) => library.scripts.find((s) => s.path === clean(p))?.path;
    const saved = absolute ? undefined : (known(folder + wanted) ?? known(wanted));
    if (saved) return { name: saved, text: await rpc('readScript', { path: saved }) };
    const file = absolute ? wanted : folder + wanted;
    if (!/^(\/|~|[A-Za-z]:[\\/])/.test(file)) throw new Error(tr(`Não achei o script ${path}. Use o nome de um script salvo ou o caminho completo de um arquivo.`, `Couldn't find the script ${path}. Use the name of a saved script or the full path of a file.`));
    return { name: file, text: await readSqlFile(file) };
  }

  /** A script with @set, @include, @export or @echo: one step at a time, in the same session. */
  private async runScript(tab: SqlTab, mode: 'current' | 'all' | 'selection', cursor: number, dialect: Dialect, selection?: { from: number; to: number; text: string }) {
    const split = (sql: string) => rpc('split', { sql, dialect });
    const before = tab.results;
    try {
      let steps = await plan(mode === 'selection' && selection ? selection.text : tab.sql, mode === 'selection' && selection ? selection.from : 0, {
        dialect,
        split,
        read: (path, from) => this.includedScript(path, from),
        ask: async (names) => {
          const values = await this.askVariables(names);
          if (values) this.rememberVariables(values);
          return values;
        },
      }, tab.scriptPath ?? tab.filePath, mode === 'current' ? cursor : undefined);
      if (!steps) return;
      if (!steps.length) return ui.notify(tr('Não há o que rodar aqui: @set vale para os comandos abaixo dele.', 'Nothing to run here: @set applies to the statements below it.'), 'info');
      const sql = steps.flatMap((s) => (s.kind === 'echo' ? [] : [s.sql.trim().replace(/;$/, '')])).join(';\n');
      if (sql && !(await connections.mayChange(tab.connId, sql))) return;
      tab.running = true;
      tab.startedAt = performance.now();
      tab.lastMode = mode;
      const results: ResultSet[] = [];
      let open = tab.inTransaction;
      for (const s of steps) {
        if (s.kind === 'sql') {
          const r = await rpc('query', { id: tab.connId, session: tab.id, schema: this.sqlSchema(tab), limit: prefs.rowLimit, manualCommit: tab.manualCommit, sql: s.sql, mode: 'all', base: s.at, cursor: 0 });
          open = r.inTransaction;
          // Inside another file, what can be marked in this one is its @include line.
          results.push(...(s.inside ? r.results.map((x) => ({ ...x, start: s.at, end: s.end, error: x.error && { ...x.error, position: null } })) : r.results));
          if (r.results.some((x) => x.error)) break;
        } else {
          const r = await this.commandResult(tab, s);
          results.push(r);
          if (r.error) break;
        }
        // Each step shows up as soon as it is ready.
        if (tab.results === before || steps.length > 1) tab.results = [...tab.results.filter((x) => x.pinned), ...results];
        tab.activeResult = tab.results.length - 1;
      }
      this.showResults(tab, results, open);
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.running = false;
    }
  }

  /** What `@echo` and `@export` leave in the output. */
  private async commandResult(tab: SqlTab, s: Exclude<Step, { kind: 'sql' }>): Promise<ResultSet> {
    const t = performance.now();
    const out: ResultSet = { statement: s.kind === 'echo' ? `@echo ${s.text}` : `@export ${s.path}`, start: s.at, end: s.end, columns: [], rows: [], rowsAffected: null, truncated: false, offset: 0, durationMs: 0, error: null, isQuery: false, messages: s.kind === 'echo' ? [s.text] : [] };
    if (s.kind === 'export')
      try {
        out.messages = [await exportTo({ id: tab.connId, sql: s.sql, schema: this.sqlSchema(tab) ?? null }, s.path)];
      } catch (e) {
        out.error = { message: String((e as Error).message ?? e), code: null, detail: null, hint: null, position: null };
      }
    out.durationMs = performance.now() - t;
    return out;
  }

  async loadMore(tab: SqlTab) {
    const rs = tab.results[tab.activeResult];
    if (!rs || !rs.truncated || tab.running) return;
    // Asking for the next rows runs the statement again.
    if (!(await rpc('onlyReads', { sql: rs.statement, dialect: connections.get(tab.connId)?.driver ?? 'postgres' }))) {
      ui.notify(tr('Este comando pode alterar dados, então não roda de novo sozinho. Aumente as linhas por consulta e rode outra vez.', "This command may change data, so it doesn't run again by itself. Raise the rows per query and run it once more."), 'info');
      return;
    }
    tab.running = true;
    try {
      const r = await rpc('query', {
        id: tab.connId,
        session: tab.id,
        schema: this.sqlSchema(tab),
        sql: rs.statement,
        mode: 'exact',
        limit: prefs.rowLimit,
        offset: rs.offset + rs.rows.length,
      });
      const more = r.results[0];
      if (more?.error) ui.notify(more.error.message, 'error');
      else if (more) {
        rs.rows.push(...more.rows);
        rs.truncated = more.truncated;
      }
    } finally {
      tab.running = false;
    }
  }

  /** Commits or rolls back the editor's open transaction. */
  async endTransaction(tab: SqlTab, commit: boolean) {
    try {
      await rpc('endTransaction', { id: tab.connId, session: tab.id, commit });
      tab.inTransaction = false;
      ui.notify(commit ? tr('Alterações confirmadas', 'Changes committed') : tr('Alterações desfeitas', 'Changes rolled back'), 'ok');
      return true;
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
      return false;
    }
  }

  /** Switches between auto and manual commit, settling an open transaction first. */
  setManualCommit(tab: SqlTab, on: boolean) {
    if (!on && tab.inTransaction) {
      ui.confirm({
        title: tr('Transação aberta', 'Open transaction'),
        body: tr('Para voltar ao modo automático, escolha o que fazer com as alterações em andamento.', 'To go back to automatic mode, choose what to do with the changes in progress.'),
        buttons: [
          { label: tr('Confirmar', 'Commit'), tone: 'primary', action: async () => { if (await this.endTransaction(tab, true)) tab.manualCommit = false; } },
          { label: tr('Desfazer', 'Roll back'), tone: 'danger', action: async () => { if (await this.endTransaction(tab, false)) tab.manualCommit = false; } },
        ],
      });
      return;
    }
    tab.manualCommit = on;
  }

  async explain(tab: SqlTab, statement: string, analyze: boolean) {
    const dialect = connections.get(tab.connId)?.driver ?? 'postgres';
    if (!(await connections.ensureConnected(tab.connId))) return;
    const body = statement.trim().replace(/;\s*$/, '');
    const several = traits(dialect).planInSteps;
    tab.running = true;
    tab.startedAt = performance.now();
    try {
      const r = await rpc('query', { id: tab.connId, session: tab.id, schema: this.sqlSchema(tab), sql: explainSql(dialect, body, analyze), mode: several ? 'all' : 'exact', limit: 5000 });
      const rs = r.results.find((x) => x.error) ?? r.results.find((x) => x.isQuery) ?? r.results[0];
      if (rs?.error) {
        tab.results = r.results;
        tab.activeResult = 0;
        tab.plan = null;
      } else if (rs) tab.plan = { statement: body, dialect, result: rs };
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.running = false;
    }
  }

  async cancel(tab: SqlTab) {
    try {
      await rpc('cancel', { id: tab.connId, session: tab.id });
      ui.notify(tr('Pedido de cancelamento enviado', 'Cancel request sent'));
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async exportResult(connId: string, rs: ResultSet, format: ExportFormat, name = tr('resultado', 'result'), schema?: string, table?: string) {
    try {
      const msg = await exportFile({ id: connId, sql: rs.statement, schema: schema ?? null, format, table: table ?? null }, name);
      if (msg) ui.notify(msg, 'ok');
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }
}

export const runner = new Runner();
