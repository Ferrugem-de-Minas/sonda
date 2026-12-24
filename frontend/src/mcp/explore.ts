import { rpc } from '../api';
import { tr } from '../lib/i18n';
import { quoteIdent } from '../lib/dialects.svelte';
import { catalog } from '../state/catalog.svelte';
import type { TableDetails } from '../api/types';
import { hideText, type Handler } from './bridge';
import { fullName, message, object, open, readOne, resultText } from './common';

function detailsText(d: TableDetails): string {
  const out = [`${d.kind} ${d.schema}.${d.name}${d.comment ? ` — ${d.comment}` : ''}`];
  const facts = [d.engine && `engine ${d.engine}`, d.rowEstimate !== null && `about ${d.rowEstimate} rows`, d.sizeBytes !== null && `${d.sizeBytes} bytes`].filter(Boolean);
  if (facts.length) out.push(facts.join(', '));
  if (d.columns.length) out.push('columns:', ...d.columns.map((c) => `  ${c.name} ${c.dataType}${c.primaryKey ? ' primary key' : ''}${c.nullable ? '' : ' not null'}${c.default ? ` default ${c.default}` : ''}${c.extra ? ` ${c.extra}` : ''}${c.comment ? ` — ${c.comment}` : ''}`));
  if (d.indexes.length) out.push('indexes:', ...d.indexes.map((i) => `  ${i.name} (${i.columns.join(', ')})${i.unique ? ' unique' : ''}${i.method ? ` ${i.method}` : ''}`));
  if (d.constraints.length) out.push('constraints:', ...d.constraints.map((k) => `  ${k.name} ${k.kind} (${k.columns.join(', ')})${k.refTable ? ` → ${k.refSchema}.${k.refTable} (${k.refColumns.join(', ')})` : ''}${k.onDelete ? ` on delete ${k.onDelete}` : ''}${k.kind === 'check' && k.definition ? ` ${k.definition}` : ''}`));
  if (d.ddl) out.push('definition:', d.ddl);
  return hideText(out.join('\n'));
}

const TABLES = ['table', 'partitioned', 'matview'];

export const explore: Record<string, Handler> = {
  list_schemas: async (a, call) => {
    const c = await open(a.connection, call);
    const list = (await rpc('schemas', { id: c.id })).filter((s) => a.system || !s.system);
    return list.map((s) => `${s.name}${s.system ? ' (system)' : ''}${s.comment ? ` — ${s.comment}` : ''}`).join('\n') || 'There are no schemas.';
  },

  list_objects: async (a, call) => {
    const c = await open(a.connection, call);
    const list = (await rpc('objects', { id: c.id, schema: a.schema })).filter((o) => (!a.kind || o.kind === a.kind) && (!a.search || o.name.toLowerCase().includes(a.search.toLowerCase())));
    return list.map((o) => `${o.kind} ${o.name}${o.detail ? ` ${o.detail}` : ''}${o.rowEstimate === null ? '' : ` ~${o.rowEstimate} rows`}${o.comment ? ` — ${o.comment}` : ''}`).join('\n') || `No objects found in "${a.schema}".`;
  },

  describe_object: async (a, call) => {
    const c = await open(a.connection, call);
    return detailsText(await rpc('table', { id: c.id, schema: a.schema, name: (await object(c, a.schema, a.name)).name }));
  },

  view_rows: async (a, call) => {
    const c = await open(a.connection, call);
    const { name } = await object(c, a.schema, a.table);
    let order = a.order_by as string | undefined;
    if (!order) {
      const d = await catalog.tableDetails(c.id, a.schema, name).catch(() => null);
      order = d?.columns.filter((x) => x.primaryKey).map((x) => quoteIdent(x.name, c.driver)).join(', ');
    }
    const sql = `SELECT * FROM ${fullName(c, a.schema, name)}${a.where?.trim() ? `\nWHERE ${a.where}\n` : ''}${order ? `\nORDER BY ${order}` : ''}`;
    if (!(await rpc('onlyReads', { sql, dialect: c.driver })) || (await rpc('split', { sql, dialect: c.driver })).length !== 1) throw new Error('the filter and the order must only read');
    return resultText(await readOne(c, sql, call, { limit: a.limit ?? 50, offset: a.offset ?? 0 }));
  },

  search_names: async (a, call) => {
    const c = await open(a.connection, call);
    const r = await rpc('searchNames', { id: c.id, text: a.text, system: !!a.system });
    const lines = r.hits.map((h) => `${h.kind} ${h.schema}.${h.name}${h.column ? ` column ${h.column}` : ''}${h.detail ? ` ${h.detail}` : ''}`);
    return [...lines, ...(r.truncated ? ['… there are more; be more specific'] : []), ...r.errors.map((e) => `error: ${e}`)].join('\n') || 'Nothing found.';
  },

  search_data: async (a, call) => {
    const c = await open(a.connection, call);
    const kinds = a.views ? [...TABLES, 'view', 'foreign'] : TABLES;
    const all = (await rpc('objects', { id: c.id, schema: a.schema })).filter((o) => kinds.includes(o.kind)).map((o) => o.name);
    const missing = (a.tables as string[] | undefined)?.find((t) => !all.includes(t));
    if (missing) throw new Error(`table not found in "${a.schema}": "${missing}"`);
    const names: string[] = a.tables ?? all;
    const out: string[] = [];
    let next = 0;
    let nothing = 0;
    const worker = async () => {
      while (next < names.length && !call.cancelled()) {
        const table = names[next++];
        try {
          const h = await rpc('searchTable', { id: c.id, schema: a.schema, table, text: a.text, limit: 1000 });
          if (h.error) out.push(`${table}: error, ${h.error}`);
          else if (h.count) out.push(`${table}: ${h.count}${h.capped ? ' or more' : ''} row(s), where ${h.filter}`);
          else nothing++;
        } catch (e) {
          out.push(`${table}: error, ${message(e)}`);
        }
      }
    };
    await Promise.all([worker(), worker(), worker()]);
    if (call.cancelled()) throw new Error('canceled');
    return [...out.sort(), `${nothing} of ${names.length} table(s) don't have it`].join('\n');
  },

  note_relation: async (a, call) => {
    const c = await open(a.connection, call);
    const from = await object(c, a.schema, a.table);
    const to = await object(c, a.schema, a.ref_table);
    for (const [t, col] of [[from, a.column], [to, a.ref_column]] as const) {
      const d = await rpc('table', { id: c.id, schema: a.schema, name: t.name });
      if (!d.columns.some((x) => x.name === col)) throw new Error(`"${t.name}" has no column "${col}"`);
    }
    const k = { connId: c.id, schema: a.schema as string, from: from.name, fromColumns: [a.column as string], to: to.name, toColumns: [a.ref_column as string] };
    const there = catalog.virtualKeys.some((x) => JSON.stringify(x) === JSON.stringify(k));
    if (a.remove) {
      if (!there) throw new Error('that relation was not noted');
      catalog.removeVirtualKey(k);
    } else if (!there) catalog.addVirtualKey(k);
    call.done(tr(`Relação ${k.from} → ${k.to}`, `Relation ${k.from} → ${k.to}`), async () => (a.remove ? catalog.addVirtualKey(k) : catalog.removeVirtualKey(k), true));
    return a.remove ? 'removed' : 'noted; the database was not changed';
  },

  view_diagram: async (a, call) => {
    const c = await open(a.connection, call);
    const m = await rpc('erModel', { id: c.id, schema: a.schema, views: !!a.views });
    return [
      ...m.tables.map((t) => `${t.name} (${t.columns.map((x) => `${x.name} ${x.dataType}${x.primaryKey ? ' PK' : ''}${x.foreignKey ? ' FK' : ''}`).join(', ')})`),
      ...m.links.map((l) => `${l.from}.${l.fromColumns.join('+')} → ${l.to}.${l.toColumns.join('+')} (${l.oneToOne ? 'one to one' : 'many to one'}${l.optional ? ', optional' : ''})`),
      ...(m.outside ? [`${m.outside} foreign key(s) point to other schemas`] : []),
      ...(m.skipped ? [`${m.skipped} table(s) left out`] : []),
      ...m.failed.map(([t, e]) => `${t}: couldn't be read, ${e}`),
    ].join('\n') || 'There are no tables.';
  },
};
