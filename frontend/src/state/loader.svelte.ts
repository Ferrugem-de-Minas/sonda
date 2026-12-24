/** What a table, design or diagram tab reads from the database. */
import { traits } from '../lib/traits';
import { rpc } from '../api';
import type { TableDesign } from '../api/generated/TableDesign';
import { CODE_KINDS, qualified, quoteIdent } from '../lib/dialects.svelte';
import { tr } from '../lib/i18n';
import { catalog } from './catalog.svelte';
import { connections } from './connections.svelte';
import { prefs } from './prefs.svelte';
import { noEdits, type DesignTab, type ErTab, type TableTab } from './types';
import { ui } from './ui.svelte';

class Loader {
  async loadDiagram(tab: ErTab) {
    tab.loading = true;
    tab.error = null;
    try {
      if (!(await connections.ensureConnected(tab.connId))) throw new Error(tr('Sem conexão', 'No connection'));
      const model = await rpc('erModel', { id: tab.connId, schema: tab.schema, views: tab.views });
      const there = new Set(model.tables.map((t) => t.name));
      for (const k of catalog.virtualKeys) {
        if (k.connId !== tab.connId || k.schema !== tab.schema || !there.has(k.from) || !there.has(k.to)) continue;
        model.links.push({ name: tr('relação sua', 'your relation'), from: k.from, fromColumns: k.fromColumns, to: k.to, toColumns: k.toColumns, optional: true, oneToOne: false });
      }
      tab.model = model;
    } catch (e) {
      tab.error = String((e as Error).message ?? e);
    } finally {
      tab.loading = false;
    }
  }

  async loadDesign(tab: DesignTab) {
    tab.loading = true;
    tab.error = null;
    try {
      if (!(await connections.ensureConnected(tab.connId))) throw new Error(tr('Sem conexão', 'No connection'));
      const design: TableDesign = tab.original
        ? await rpc('tableDesign', { id: tab.connId, schema: tab.schema, name: tab.original })
        : { schema: tab.schema, original: null, name: '', comment: null, columns: [], primaryKey: [], indexes: [], foreignKeys: [] };
      tab.design = design;
      tab.saved = JSON.stringify(design);
    } catch (e) {
      tab.error = String((e as Error).message ?? e);
    } finally {
      tab.loading = false;
    }
  }

  tableSql(tab: TableTab) {
    const driver = connections.get(tab.connId)?.driver;
    const q = qualified(tab.schema, tab.name, driver);
    let sql = `SELECT * FROM ${q}`;
    if (tab.where.trim()) sql += `\nWHERE ${tab.where.trim()}`;
    if (tab.sort.length) sql += `\nORDER BY ${tab.sort.map((s) => `${quoteIdent(s.col, driver)} ${s.dir === 1 ? 'ASC' : 'DESC'}`).join(', ')}`;
    else if (tab.orderBy.trim()) sql += `\nORDER BY ${tab.orderBy.trim()}`;
    else if (traits(driver).editsRows && tab.details?.columns.some((c) => c.primaryKey)) {
      // Keeps rows in place after an edit and makes "load more" page without repeats.
      sql += `\nORDER BY ${tab.details.columns.filter((c) => c.primaryKey).map((c) => quoteIdent(c.name, driver)).join(', ')}`;
    } else if (!traits(driver).editsRows) {
      // ClickHouse returns rows in no fixed order; page by the table's sort key
      // so "load more" neither repeats nor skips rows.
      const ix = tab.details?.indexes ?? [];
      const key = ix.find((i) => i.name === 'ORDER BY') ?? ix.find((i) => i.primary);
      if (key?.columns.length) sql += `\nORDER BY ${key.columns.join(', ')}`;
    }
    return sql;
  }

  async refreshTable(tab: TableTab, withData = true) {
    tab.loading = true;
    tab.error = null;
    try {
      if (!(await connections.ensureConnected(tab.connId))) return;
      tab.details = await catalog.tableDetails(tab.connId, tab.schema, tab.name, true);
      if (withData && !CODE_KINDS.includes(tab.objKind)) await this.loadTableData(tab);
    } catch (e) {
      tab.error = String((e as Error).message ?? e);
    } finally {
      tab.loading = false;
    }
  }

  /** Reloads the data tab after a filter or sort change. */
  async reloadTableData(tab: TableTab) {
    tab.loading = true;
    try {
      await this.loadTableData(tab);
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    } finally {
      tab.loading = false;
    }
  }

  async loadTableData(tab: TableTab, append = false) {
    if (!append) tab.edits = noEdits();
    const offset = append && tab.data ? tab.data.offset + tab.data.rows.length : 0;
    const r = await rpc('query', {
      id: tab.connId,
      session: `data-${tab.id}`,
      sql: this.tableSql(tab),
      mode: 'exact',
      limit: Math.min(prefs.rowLimit, 500),
      offset,
    });
    const rs = r.results[0];
    if (append && tab.data && rs && !rs.error) {
      tab.data.rows.push(...rs.rows);
      tab.data.truncated = rs.truncated;
    } else {
      tab.data = rs ?? null;
    }
  }
}

export const loader = new Loader();
