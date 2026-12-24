/** What the databases have: schemas, objects and columns, and how the tree shows them. */
import { rpc } from '../api';
import type { ObjectInfo, ResultSet, SchemaInfo, TableDetails } from '../api/types';
import type { ComputedColumn } from '../lib/formula';
import { connections } from './connections.svelte';
import { runner } from './runner.svelte';
import { persist, store } from './storage';
import type { DraggedTable, VirtualKey } from './types';
import { workspace } from './workspace.svelte';

class Catalog {
  schemas = $state<Record<string, SchemaInfo[]>>({});
  objects = $state<Record<string, ObjectInfo[] | 'loading' | { error: string }>>({});
  tableCache = $state<Record<string, TableDetails>>({});
  completion = $state<Record<string, Record<string, string[]>>>({});

  /** The table being dragged from the tree. */
  draggedTable: DraggedTable | null = null;
  expanded = $state<Record<string, boolean>>({});
  showSystem = $state(false);
  filter = $state('');

  /** Calculated columns of each table, by `connection|schema.table`. */
  computed = $state<Record<string, ComputedColumn[]>>(store('sonda.computed', {}));
  computedKey = (t: { connId: string; schema: string; name: string }) => `${t.connId}|${t.schema}.${t.name}`;

  setComputed(key: string, list: ComputedColumn[]) {
    if (list.length) this.computed[key] = list;
    else delete this.computed[key];
    persist('sonda.computed', $state.snapshot(this.computed));
  }

  async loadSchemas(id: string) {
    const list = await rpc('schemas', { id });
    this.schemas[id] = list;
    // Open the most useful schema straight away.
    const info = connections.servers[id];
    const preferred =
      list.find((s) => s.name === info?.database && !s.system) ??
      list.find((s) => !s.system && s.name !== 'public' && list.filter((x) => !x.system).length <= 3) ??
      list.find((s) => s.name === 'public') ??
      list.find((s) => !s.system);
    if (preferred && list.filter((s) => !s.system).length <= 4) {
      this.expanded[`s:${id}|${preferred.name}`] = true;
      void this.loadObjects(id, preferred.name);
    }
  }

  async loadObjects(id: string, schema: string, force = false) {
    const key = `${id}|${schema}`;
    if (!force && Array.isArray(this.objects[key])) return;
    this.objects[key] = 'loading';
    try {
      this.objects[key] = await rpc('objects', { id, schema });
    } catch (e) {
      this.objects[key] = { error: String((e as Error).message ?? e) };
    }
    void this.loadCompletion(id, schema);
  }

  async loadCompletion(id: string, schema: string) {
    try {
      this.completion[`${id}|${schema}`] = await rpc('completion', { id, schema });
    } catch {
      /* autocomplete is optional */
    }
  }

  async tableDetails(id: string, schema: string, name: string, force = false) {
    const key = `${id}|${schema}|${name}`;
    if (!force && this.tableCache[key]) return this.tableCache[key];
    const d = await rpc('table', { id, schema, name });
    this.tableCache[key] = d;
    return d;
  }

  virtualKeys = $state<VirtualKey[]>(store('sonda.virtualKeys', []));

  addVirtualKey(k: VirtualKey) {
    this.virtualKeys.push(k);
    persist('sonda.virtualKeys', this.virtualKeys);
  }

  removeVirtualKey(k: VirtualKey) {
    const text = JSON.stringify(k);
    this.virtualKeys = this.virtualKeys.filter((x) => JSON.stringify(x) !== text);
    persist('sonda.virtualKeys', this.virtualKeys);
  }

  refreshTreeAfterChange(connId: string, results: ResultSet[]) {
    const ddl = results.some((r) => /^\s*(create|drop|alter)\b/i.test(r.statement));
    if (!ddl) return;
    for (const k of Object.keys(this.objects)) if (k.startsWith(connId + '|')) void this.loadObjects(connId, k.slice(connId.length + 1), true);
  }

  /** The schema the person is looking at for this connection. */
  currentSchema(connId: string): string | null {
    const t = workspace.activeTab;
    if (t && t.connId === connId) {
      if (t.kind === 'sql') return runner.sqlSchema(t) ?? null;
      if ('schema' in t && typeof t.schema === 'string') return t.schema;
    }
    const list = this.schemas[connId] ?? [];
    return list.find((s) => !s.system)?.name ?? null;
  }
}

export const catalog = new Catalog();
