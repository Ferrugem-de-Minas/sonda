import { rpc } from '../api';
import { compose, MAX_ROWS, problems, rowsOf, type ReportData } from '../features/reports/page';
import { tr } from '../lib/i18n';
import { app } from './app.svelte';
import { readSaved } from './dashboards.svelte';

export interface ReportQuery {
  /** How the page calls its rows: `sonda.data.<name>`. */
  name: string;
  connId: string;
  schema: string | null;
  sql: string;
}
export interface Report {
  id: string;
  name: string;
  html: string;
  queries: ReportQuery[];
}
/** What a report has on screen. The rows are never written to the disk by the app. */
export interface Live {
  data: ReportData | null;
  /** The page and queries it was made from. */
  of: string;
  /** The document in the frame. */
  page: string;
  loading: boolean;
  error: string | null;
  /** Queries with more rows than fit. */
  cut: string[];
  /** What the page said of itself; null while it hasn't. */
  said: { ok: boolean; text: string } | null;
}

const KEY = 'sonda.reports';
const NAME = /^[A-Za-z_][A-Za-z0-9_]*$/;

function read(): Report[] {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? '[]') as Report[];
  } catch {
    return [];
  }
}

/** Pages written by Claude, with the numbers of saved queries. Kept on this computer. */
export const sourceOf = (r: Report) => JSON.stringify([r.name, r.html, r.queries]);

class Reports {
  list = $state<Report[]>(read());
  live = $state<Record<string, Live>>({});
  private turns: Record<string, number> = {};
  private going: Record<string, { of: string; done: Promise<Live | null> }> = {};

  get(id: string) {
    return this.list.find((r) => r.id === id);
  }
  /** Fails when there is no room: a report must not vanish in silence. */
  private keep(list: Report[]) {
    try {
      localStorage.setItem(KEY, JSON.stringify(list));
    } catch {
      throw new Error(tr('Não há espaço para guardar mais relatórios. Exclua algum e tente de novo.', "There is no room for more reports. Delete one and try again."));
    }
    this.list = list;
  }
  replace(list: Report[]) {
    this.keep(list);
  }
  put(r: Report) {
    const bad = r.queries.find((q) => !NAME.test(q.name))?.name;
    if (bad !== undefined) throw new Error(`"${bad}" can't name a query: use letters, digits and _`);
    if (new Set(r.queries.map((q) => q.name)).size < r.queries.length) throw new Error('two queries have the same name');
    const wrong = problems(r.html);
    if (wrong.length) throw new Error(wrong.join('; '));
    this.keep(this.get(r.id) ? this.list.map((x) => (x.id === r.id ? r : x)) : [...this.list, r]);
  }
  rename(id: string, name: string) {
    const r = this.get(id);
    if (r && name.trim()) this.keep(this.list.map((x) => (x.id === id ? { ...x, name: name.trim() } : x)));
  }
  remove(id: string) {
    this.keep(this.list.filter((r) => r.id !== id));
    delete this.live[id];
  }

  /** Runs the queries again and puts the new numbers in the page. If one fails, the page stays as it was. */
  async refresh(id: string): Promise<Live | null> {
    const r = this.get(id);
    if (!r) return null;
    // The screen and the terminal may ask for the same thing together.
    const of = sourceOf(r);
    if (this.going[id]?.of === of) return this.going[id].done;
    const mine = { of, done: this.read(r, of) };
    this.going[id] = mine;
    return mine.done.finally(() => {
      if (this.going[id] === mine) delete this.going[id];
    });
  }
  private async read(r: Report, of: string): Promise<Live> {
    const id = r.id;
    const turn = (this.turns[id] = (this.turns[id] ?? 0) + 1);
    this.live[id] ??= { data: null, of, page: '', loading: false, error: null, cut: [], said: null };
    const live = this.live[id];
    live.of = of;
    live.loading = true;
    live.error = null;
    try {
      const next: ReportData = { data: {}, columns: {}, updatedAt: '' };
      const cut: string[] = [];
      for (const q of r.queries) {
        const c = app.conn(q.connId);
        if (!c) throw new Error(tr(`A conexão da consulta "${q.name}" foi excluída.`, `The connection of the query "${q.name}" was deleted.`));
        if (!(await app.ensureConnected(c.id))) throw new Error(tr(`Não deu para conectar em ${c.name}.`, `Couldn't connect to ${c.name}.`));
        const session = `report-${id}`;
        const rs = await readSaved(session, q, c.driver, MAX_ROWS)
          .catch((e) => {
            throw new Error(`${q.name}: ${(e as Error).message ?? e}`);
          })
          .finally(() => void rpc('closeSession', { id: c.id, session }).catch(() => {}));
        next.data[q.name] = rowsOf(rs);
        next.columns[q.name] = rs.columns.map((x) => x.name);
        if (rs.truncated) cut.push(q.name);
      }
      if (turn !== this.turns[id]) return live;
      next.updatedAt = new Date().toISOString();
      live.data = next;
      live.cut = cut;
      live.said = null;
      live.page = compose(r.html, r.name, next);
    } catch (e) {
      if (turn === this.turns[id]) live.error = String((e as Error).message ?? e);
    } finally {
      if (turn === this.turns[id]) live.loading = false;
    }
    return live;
  }
}
export const reports = new Reports();
