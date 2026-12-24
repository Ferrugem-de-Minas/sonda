import { rpc } from '../api';
import type { ResultSet } from '../api/types';
import type { ChartSpec } from '../features/sql/chartData';
import { tr } from '../lib/i18n';

export interface Widget {
  id: string;
  title: string;
  connId: string;
  schema: string | null;
  sql: string;
  view: 'chart' | 'number' | 'table';
  chart: ChartSpec | null;
  /** Takes the whole width. */
  wide: boolean;
}
export interface Dashboard {
  id: string;
  name: string;
  /** Seconds between readings; 0 reads only when asked. */
  every: number;
  widgets: Widget[];
}

const KEY = 'sonda.dashboards';
const id = () => crypto.randomUUID().slice(0, 8);

function read(): Dashboard[] {
  try {
    return JSON.parse(localStorage.getItem(KEY) ?? '[]') as Dashboard[];
  } catch {
    return [];
  }
}

/** Panels with the result of saved queries, kept on this computer. */
class Dashboards {
  list = $state<Dashboard[]>(read());

  save() {
    try {
      localStorage.setItem(KEY, JSON.stringify(this.list));
    } catch {
      /* storage may be unavailable */
    }
  }
  get(which: string) {
    return this.list.find((d) => d.id === which);
  }
  create(name: string): Dashboard {
    this.list.push({ id: id(), name: name.trim() || tr('Painel', 'Dashboard'), every: 60, widgets: [] });
    this.save();
    return this.list[this.list.length - 1];
  }
  remove(which: string) {
    this.list = this.list.filter((d) => d.id !== which);
    this.save();
  }
  add(d: Dashboard, w: Omit<Widget, 'id'>) {
    d.widgets.push({ ...w, id: id() });
    this.save();
  }
}
export const dashboards = new Dashboards();

/** Reads a widget; one that could change data doesn't run by itself. */
export const readWidget = (w: Widget, dialect: string) => readSaved(`widget-${w.id}`, w, dialect, 2000);

/** Runs a query kept in a dashboard or a report. */
export async function readSaved(session: string, w: { connId: string; schema: string | null; sql: string }, dialect: string, limit: number): Promise<ResultSet> {
  if (!(await rpc('onlyReads', { sql: w.sql, dialect: dialect as never }))) throw new Error(tr('Só entram consultas que leem.', 'Only queries that read are allowed.'));
  const { results } = await rpc('query', { id: w.connId, session, schema: w.schema, sql: w.sql, mode: 'exact', limit });
  if (results[0]?.error) throw new Error(results[0].error.message);
  return results[0];
}
export const closeWidget = (w: Widget) => rpc('closeSession', { id: w.connId, session: `widget-${w.id}` }).catch(() => {});
