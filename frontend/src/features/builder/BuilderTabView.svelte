<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { runner } from '../../state/runner.svelte';
  import type { BuilderTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import Icon from '../../components/Icon.svelte';
  import { foreignKeys } from '../table/relations';
  import { OPS, takesValue, toSql, type Aggregate, type BuilderField, type BuilderJoin, type BuilderTable } from '../../lib/sql/queryBuilder';

  let { tab }: { tab: BuilderTab } = $props();
  const conn = $derived(connections.get(tab.connId));
  const driver = $derived(conn?.driver ?? 'postgres');
  const q = $derived(tab.query);
  const sql = $derived(toSql(q, driver));
  let find = $state('');
  let schema = $state('');
  $effect(() => {
    schema ||= tab.schema;
  });
  const schemas = $derived((catalog.schemas[tab.connId] ?? []).filter((s) => !s.system || s.name === tab.schema));
  $effect(() => {
    if (schema) void catalog.loadObjects(tab.connId, schema);
  });
  const objects = $derived.by(() => {
    const list = catalog.objects[`${tab.connId}|${schema}`];
    return (Array.isArray(list) ? list : []).filter((o) => ['table', 'partitioned', 'view', 'matview', 'foreign', 'dictionary'].includes(o.kind) && o.name.toLowerCase().includes(find.toLowerCase()));
  });

  const AGGREGATES: [Aggregate, string][] = [
    ['', '—'],
    ['COUNT', tr('Contar', 'Count')],
    ['COUNT DISTINCT', tr('Contar distintos', 'Count distinct')],
    ['SUM', tr('Somar', 'Sum')],
    ['AVG', tr('Média', 'Average')],
    ['MIN', tr('Mínimo', 'Minimum')],
    ['MAX', tr('Máximo', 'Maximum')],
  ];
  const JOINS = [
    ['INNER', tr('só o que existe nos dois', 'only what is in both')],
    ['LEFT', tr('tudo da primeira', 'everything from the first')],
    ['RIGHT', tr('tudo da segunda', 'everything from the second')],
    ['FULL', tr('tudo dos dois', 'everything from both')],
  ] as const;

  async function add(name: string, place = schema) {
    try {
      const d = await catalog.tableDetails(tab.connId, place, name);
      let alias = name;
      for (let n = 2; q.tables.some((t) => t.alias === alias); n++) alias = `${name}_${n}`;
      const t: BuilderTable = { alias, schema: place, name, columns: d.columns.map((c) => ({ name: c.name, type: c.dataType, key: c.primaryKey })) };
      // The foreign keys say how it ties to what is already there.
      let join: BuilderJoin | null = null;
      for (const k of foreignKeys(tab.connId, place, name, d)) {
        const other = q.tables.find((x) => x.name === k.refTable && x.schema === (k.refSchema ?? place));
        if (other) join = { kind: 'INNER', left: other.alias, leftColumns: k.refColumns, right: alias, rightColumns: k.columns };
        if (join) break;
      }
      for (const other of join ? [] : q.tables) {
        const od = await catalog.tableDetails(tab.connId, other.schema, other.name);
        const k = foreignKeys(tab.connId, other.schema, other.name, od).find((f) => f.refTable === name && (f.refSchema ?? other.schema) === place);
        if (!k) continue;
        join = { kind: 'INNER', left: other.alias, leftColumns: k.columns, right: alias, rightColumns: k.refColumns };
        break;
      }
      q.tables.push(t);
      if (join) q.joins.push(join);
      else if (q.tables.length > 1) {
        const first = q.tables[0];
        q.joins.push({ kind: 'INNER', left: first.alias, leftColumns: [first.columns[0].name], right: alias, rightColumns: [t.columns[0].name] });
        ui.notify(tr(`Nenhuma chave liga ${name} às outras. Confira as colunas da junção.`, `No key ties ${name} to the others. Check the columns of the join.`), 'info');
      }
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }
  function drop(alias: string) {
    q.tables = q.tables.filter((t) => t.alias !== alias);
    q.joins = q.joins.filter((j) => j.left !== alias && j.right !== alias);
    q.fields = q.fields.filter((f) => f.table !== alias);
  }
  const has = (t: string, c: string) => q.fields.some((f) => f.table === t && f.column === c);
  function toggle(t: string, c: string) {
    if (has(t, c)) q.fields = q.fields.filter((f) => f.table !== t || f.column !== c);
    else q.fields.push({ table: t, column: c, show: true, aggregate: '', as: '', op: '', value: '', sort: '' } satisfies BuilderField);
  }
  function move(i: number, by: number) {
    const [f] = q.fields.splice(i, 1);
    q.fields.splice(i + by, 0, f);
  }
  const columns = (alias: string) => q.tables.find((t) => t.alias === alias)?.columns ?? [];

  function open(run: boolean) {
    const t = workspace.newSqlTab(tab.connId, sql + '\n', tab.schema);
    const live = t && workspace.tabs.find((x) => x.id === t.id);
    if (run && live?.kind === 'sql') void runner.run(live, 'all', 0);
  }
</script>

<div class="builder">
  <aside>
    {#if schemas.length > 1}<select class="input sm" bind:value={schema} aria-label={tr('Esquema', 'Schema')}>{#each schemas as s (s.name)}<option value={s.name}>{s.name}</option>{/each}</select>{/if}
    <input class="input sm" placeholder={tr('Achar tabela', 'Find a table')} aria-label={tr('Achar tabela', 'Find a table')} bind:value={find} />
    <div class="objs scroll-thin">
      {#each objects as o (o.kind + o.name)}<button onclick={() => add(o.name)} title={tr(`Colocar ${o.name} na consulta`, `Put ${o.name} in the query`)}><Icon name={o.kind} size={14} /><span>{o.name}</span><Icon name="plus" size={12} /></button>{:else}<p>{tr('Nenhuma tabela.', 'No tables.')}</p>{/each}
    </div>
  </aside>
  <div class="work scroll-thin">
    {#if !q.tables.length}
      <div class="start"><h2>{tr('Escolha a primeira tabela', 'Pick the first table')}</h2><p>{tr('As próximas entram já ligadas pelas chaves. Marque as colunas, filtre, e o SQL aparece embaixo.', 'The next ones come in already tied by their keys. Check the columns, filter, and the SQL shows below.')}</p></div>
    {:else}
      <div class="tables">
        {#each q.tables as t (t.alias)}
          <section>
            <header><Icon name="table" size={14} /><b>{t.alias}</b><button class="btn sm icon ghost" aria-label={tr(`Tirar ${t.alias}`, `Remove ${t.alias}`)} onclick={() => drop(t.alias)}><Icon name="close" size={12} /></button></header>
            <div class="cols scroll-thin">
              {#each t.columns as c (c.name)}<label><input type="checkbox" checked={has(t.alias, c.name)} onchange={() => toggle(t.alias, c.name)} /><span class:key={c.key}>{c.name}</span><small>{c.type}</small></label>{/each}
            </div>
          </section>
        {/each}
      </div>
      {#if q.joins.length}
        <h3>{tr('Como as tabelas se ligam', 'How the tables are tied')}</h3>
        {#each q.joins as j, i (i)}
          <div class="join">
            <span class="mono">{j.left}</span>
            <select class="input sm" bind:value={j.kind} aria-label={tr('Tipo de junção', 'Kind of join')}>{#each JOINS as [k, label] (k)}<option value={k}>{k} · {label}</option>{/each}</select>
            <span class="mono">{j.right}</span>
            {#each j.leftColumns as _, k (k)}
              <span class="on">
                <select class="input sm" bind:value={j.leftColumns[k]} aria-label={tr(`Coluna de ${j.left}`, `Column of ${j.left}`)}>{#each columns(j.left) as c (c.name)}<option>{c.name}</option>{/each}</select> =
                <select class="input sm" bind:value={j.rightColumns[k]} aria-label={tr(`Coluna de ${j.right}`, `Column of ${j.right}`)}>{#each columns(j.right) as c (c.name)}<option>{c.name}</option>{/each}</select>
              </span>
            {/each}
            <button class="btn sm icon ghost" aria-label={tr('Tirar a junção', 'Remove the join')} onclick={() => q.joins.splice(i, 1)}><Icon name="close" size={12} /></button>
          </div>
        {/each}
      {/if}
      <h3>{tr('Colunas da consulta', 'Columns of the query')}</h3>
      {#if !q.fields.length}<p class="none">{tr('Sem escolher, vêm todas. Marque nas tabelas as que interessam.', 'With none chosen, all of them come. Check the ones you want in the tables.')}</p>
      {:else}
        <table>
          <thead><tr><th></th><th>{tr('Coluna', 'Column')}</th><th>{tr('Mostrar', 'Show')}</th><th>{tr('Resumo', 'Summary')}</th><th>{tr('Nome', 'Name')}</th><th>{tr('Filtro', 'Filter')}</th><th>{tr('Ordem', 'Order')}</th><th></th></tr></thead>
          <tbody>
            {#each q.fields as f, i (f.table + '.' + f.column)}
              <tr>
                <td class="mv"><button aria-label={tr('Subir', 'Move up')} disabled={i === 0} onclick={() => move(i, -1)}>↑</button><button aria-label={tr('Descer', 'Move down')} disabled={i === q.fields.length - 1} onclick={() => move(i, 1)}>↓</button></td>
                <td class="mono">{f.table}.{f.column}</td>
                <td><input type="checkbox" bind:checked={f.show} aria-label={tr('Mostrar', 'Show')} /></td>
                <td><select class="input sm" bind:value={f.aggregate} aria-label={tr('Resumo', 'Summary')}>{#each AGGREGATES as [k, label] (k)}<option value={k}>{label}</option>{/each}</select></td>
                <td><input class="input sm" bind:value={f.as} aria-label={tr('Nome', 'Name')} placeholder={f.column} /></td>
                <td class="filter"><select class="input sm" bind:value={f.op} aria-label={tr('Filtro', 'Filter')}><option value="">—</option>{#each OPS as o (o)}<option>{o}</option>{/each}</select>{#if takesValue(f.op)}<input class="input sm" bind:value={f.value} aria-label={tr('Valor', 'Value')} placeholder={f.op === 'IN' ? 'a, b, c' : f.op === 'BETWEEN' ? '1, 10' : ''} />{/if}</td>
                <td><select class="input sm" bind:value={f.sort} aria-label={tr('Ordem', 'Order')}><option value="">—</option><option value="ASC">↑</option><option value="DESC">↓</option></select></td>
                <td><button class="btn sm icon ghost" aria-label={tr('Tirar', 'Remove')} onclick={() => q.fields.splice(i, 1)}><Icon name="close" size={12} /></button></td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    {/if}
  </div>
  <footer>
    <pre class="scroll-thin">{sql || 'SELECT …'}</pre>
    <div class="acts">
      <label><input type="checkbox" bind:checked={q.distinct} />{tr('Sem repetir linhas', 'No repeated rows')}</label>
      <label>{tr('Até', 'Up to')} <input class="input sm" type="number" min="1" value={q.limit ?? ''} onchange={(e) => (q.limit = Number(e.currentTarget.value) || null)} /> {tr('linhas', 'rows')}</label>
      <button class="btn" disabled={!sql} onclick={() => open(false)}><Icon name="sql" size={14} />{tr('Abrir no editor', 'Open in editor')}</button>
      <button class="btn primary" disabled={!sql} onclick={() => open(true)}><Icon name="play" size={14} />{tr('Executar', 'Run')}</button>
    </div>
  </footer>
</div>

<style>
  .builder {
    height: 100%;
    display: grid;
    grid-template: minmax(0, 1fr) auto / 220px minmax(0, 1fr);
  }
  aside {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 10px;
    border-right: 1px solid var(--line);
  }
  .objs {
    flex: 1;
    overflow: auto;
  }
  .objs button {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border-radius: 6px;
    font-size: 13px;
    cursor: pointer;
    color: var(--ink-2);
  }
  .objs button > :global(svg:last-child) {
    opacity: 0;
  }
  .objs button:hover,
  .objs button:focus-visible {
    background: var(--panel-3);
    color: var(--ink);
  }
  .objs button:hover > :global(svg:last-child) {
    opacity: 1;
  }
  .objs span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .work {
    overflow: auto;
    padding: 16px 18px;
  }
  .start {
    max-width: 44ch;
    margin: 12vh auto;
    text-align: center;
    color: var(--muted);
  }
  h2 {
    margin: 0;
    font: 600 19px var(--display);
    color: var(--ink);
  }
  h3 {
    margin: 20px 0 8px;
    font: 600 13px var(--font);
  }
  .tables {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 12px;
  }
  section {
    width: 230px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--panel);
    overflow: hidden;
  }
  section header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 6px 6px 11px;
    background: var(--panel-2);
    font-size: 13px;
  }
  section header b {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cols {
    max-height: 210px;
    overflow: auto;
    padding: 5px 0;
  }
  .cols label {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 11px;
    font: 12.5px var(--mono);
    cursor: pointer;
  }
  .cols label:hover {
    background: var(--panel-2);
  }
  .cols span {
    flex: none;
    max-width: 68%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .key {
    font-weight: 600;
  }
  small {
    margin-left: auto;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
  }
  .join {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 6px;
    font-size: 12.5px;
  }
  .on {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .none {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
  }
  table {
    border-collapse: collapse;
    font-size: 12.5px;
  }
  th {
    padding: 4px 8px;
    text-align: left;
    font-weight: 500;
    color: var(--muted);
  }
  td {
    padding: 3px 8px 3px;
    white-space: nowrap;
  }
  td .input {
    width: 118px;
  }
  .filter .input:first-child {
    width: 98px;
  }
  .mv button {
    all: unset;
    padding: 0 4px;
    color: var(--muted);
    cursor: pointer;
  }
  .mv button[disabled] {
    opacity: 0.25;
  }
  .mv button:focus-visible {
    outline: 2px solid var(--accent);
  }
  footer {
    grid-column: 1 / -1;
    display: flex;
    align-items: flex-end;
    gap: 16px;
    padding: 10px 14px;
    border-top: 1px solid var(--line);
    background: var(--panel-2);
  }
  footer pre {
    flex: 1;
    max-height: 190px;
    margin: 0;
    overflow: auto;
    font: 12.5px/1.55 var(--mono);
    color: var(--ink-2);
  }
  .acts {
    display: flex;
    align-items: center;
    gap: 12px;
    font-size: 12.5px;
  }
  .acts label {
    display: flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
  }
  .acts input[type='number'] {
    width: 72px;
  }
</style>
