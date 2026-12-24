/** The names an editor suggests, and the conditions of its JOINs. */
import { tr } from '../../lib/i18n';
import { catalog } from '../../state/catalog.svelte';
import { connections } from '../../state/connections.svelte';
import { runner } from '../../state/runner.svelte';
import type { SqlTab } from '../../state/types';
import { quoteIdent, isJoined } from '../../lib/dialects.svelte';
import { isDefaultSchema, nameIn } from '../connections/together';
import { linksOf } from '../table/relations';
import { comparedTables, joinHints, tablesOf, type JoinHint, type JoinKey, type TableRef } from '../../lib/sql/joins';

export class SqlNames {
  constructor(private readonly tab: () => SqlTab) {
    $effect(() => {
      const s = this.schema;
      if (s && connections.servers[this.connId] && !catalog.completion[`${this.connId}|${s}`]) void catalog.loadCompletion(this.connId, s);
    });
    const asked = new Set<string>();
    $effect(() => {
      if (!this.places || !connections.servers[this.connId]) return;
      for (const p of this.places) {
        const key = `${this.connId}|${p.name}`;
        if (catalog.completion[key] || asked.has(key)) continue;
        asked.add(key);
        void catalog.loadCompletion(this.connId, p.name);
      }
    });
  }

  private readonly connId = $derived.by(() => this.tab().connId);
  private readonly schema = $derived.by(() => runner.sqlSchema(this.tab()));
  private readonly conn = $derived(connections.get(this.connId));
  private readonly driver = $derived(this.conn?.driver ?? 'postgres');
  /** Tables and columns of the schema in use. */
  readonly tables = $derived(this.schema ? (catalog.completion[`${this.connId}|${this.schema}`] ?? {}) : {});

  /** Databases joined together: the names of all of them, the schemas with a short name first. */
  private readonly places = $derived.by(() => {
    if (!isJoined(this.conn)) return null;
    const list = (catalog.schemas[this.connId] ?? []).filter((s) => !s.system).map((s) => ({ name: s.name, short: isDefaultSchema(this.conn!, s.name) }));
    return list.sort((a, b) => Number(b.short) - Number(a.short)).slice(0, 20);
  });
  readonly joined = $derived(
    this.places?.flatMap((p) =>
      Object.entries(catalog.completion[`${this.connId}|${p.name}`] ?? {}).flatMap(([table, columns]) => {
        const row = { table, columns, where: p.name, schema: p.name };
        const full = nameIn(this.conn!, p.name, table);
        // `alias.schema.table` is offered too, for who writes it in full.
        return p.short ? [{ ...row, name: full, short: true }, { ...row, name: `${p.name}.${table}`, short: false }] : [{ ...row, name: full, short: true }];
      }),
    ) ?? null,
  );

  /** The conditions for the JOIN being written, with the keys that the database has. */
  readonly hints = (sql: string) => this.hintsFor(tablesOf(sql));
  private async hintsFor(refs: TableRef[]): Promise<JoinHint[]> {
    const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
    const schemas = new Set<string>();
    const find = (names: string[]) => {
      const table = names.at(-1)!;
      const at = names.slice(0, -1).join('.');
      if (this.joined) {
        const t = this.joined.find((x) => same(x.name.replace(/"/g, ''), names.join('.')));
        if (t) schemas.add(t.schema);
        return t ? { id: `${t.schema}|${t.table}`, name: t.table, columns: t.columns } : null;
      }
      const place = at || this.schema;
      const known = Object.entries(catalog.completion).find(([k]) => same(k, `${this.connId}|${place}`));
      const t = known && Object.entries(known[1]).find(([k]) => same(k, table));
      const schema = known?.[0].slice(this.connId.length + 1) ?? '';
      if (t) schemas.add(schema);
      return t ? { id: `${schema}|${t[0]}`, name: t[0], columns: t[1] } : null;
    };
    for (const r of refs) {
      const at = r.names.slice(0, -1).join('.');
      const s = at && !this.joined ? (catalog.schemas[this.connId] ?? []).find((x) => same(x.name, at)) : undefined;
      if (s && !catalog.completion[`${this.connId}|${s.name}`]) await catalog.loadCompletion(this.connId, s.name);
      find(r.names);
    }
    // The names already help while the keys are read.
    const keys: JoinKey[] = [];
    const read = Promise.all(
      [...schemas].map(async (s) => {
        for (const v of catalog.virtualKeys) if (v.connId === this.connId && v.schema === s) keys.push({ from: `${s}|${v.from}`, fromColumns: v.fromColumns, to: `${s}|${v.to}`, toColumns: v.toColumns });
        for (const l of await linksOf(this.connId, s).catch(() => [])) keys.push({ from: `${s}|${l.from}`, fromColumns: l.fromColumns, to: `${s}|${l.to}`, toColumns: l.toColumns });
      }),
    );
    await Promise.race([read, new Promise((r) => setTimeout(r, 700))]);
    return joinHints(refs, find, keys, (c) => quoteIdent(c, this.joined ? 'postgres' : this.driver));
  }

  /** What to do about an ON that compares tables, said in an example that runs. */
  async advice(sql: string): Promise<string> {
    const refs = comparedTables(sql);
    if (!refs) return '';
    const example = (await this.hintsFor(refs))[0]?.text;
    return tr('O ON compara colunas, não tabelas.', 'ON compares columns, not tables.') + (example ? tr(` Por exemplo: ON ${example}`, ` For example: ON ${example}`) : '');
  }
}
