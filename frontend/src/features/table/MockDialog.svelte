<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { rpc } from '../../api';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { loader } from '../../state/loader.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { qualified, quoteIdent, selectFirst } from '../../lib/dialects.svelte';
  import type { Cell, ColumnInfo, TableDetails } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import { chance, make, MAKERS, suggest, type Maker } from './mock';

  let { connId, schema, table }: { connId: string; schema: string; table: string } = $props();
  const conn = $derived(connections.get(connId));
  let details = $state<TableDetails | null>(null);
  let info = $state.raw<ColumnInfo[]>([]);
  let makers = $state<Record<string, Maker>>({});
  let refs = $state.raw<Record<string, Cell[]>>({});
  let count = $state(100);
  let seed = $state(Math.floor(Math.random() * 1e9));
  let done = $state(0);
  let running = $state(false);
  let stop = false;
  let error = $state<string | null>(null);
  const BATCH = 500;

  const query = async (sql: string) => {
    const [rs] = (await rpc('query', { id: connId, session: `mock-${table}`, sql, mode: 'exact', limit: 1000 })).results;
    if (rs.error) throw new Error(rs.error.message);
    return rs;
  };
  (async () => {
    const d = await catalog.tableDetails(connId, schema, table);
    const driver = conn?.driver;
    info = (await query(selectFirst('*', qualified(schema, table, driver), 1, driver))).columns;
    const found: Record<string, Cell[]> = {};
    for (const c of d.constraints) {
      if (c.kind !== 'foreign' || c.columns.length !== 1 || !c.refTable) continue;
      const q = quoteIdent(c.refColumns[0] ?? c.columns[0], driver);
      found[c.columns[0]] = (await query(selectFirst(q, qualified(c.refSchema ?? schema, c.refTable, driver), 1000, driver))).rows.map((r) => r[0]);
    }
    refs = found;
    makers = Object.fromEntries(d.columns.map((c) => [c.name, suggest(c, c.name in found)]));
    // Numbers of a key go on from the biggest one there.
    for (const c of d.columns) {
      if (makers[c.name].id !== 'sequence') continue;
      const top = (await query(`SELECT MAX(${quoteIdent(c.name, driver)}) FROM ${qualified(schema, table, driver)}`)).rows[0]?.[0];
      makers[c.name].min = Number(top ?? 0) + 1;
    }
    details = d;
  })().catch((e) => (error = String(e?.message ?? e)));

  const used = $derived((details?.columns ?? []).filter((c) => makers[c.name]?.id !== 'skip'));
  function* generate(n: number) {
    const rnd = chance(seed);
    for (let i = 0; i < n; i++) yield used.map((c) => make(makers[c.name], i, rnd, c.dataType, refs[c.name]));
  }
  const sample = $derived([...generate(4)]);
  const missing = $derived(used.filter((c) => makers[c.name].id === 'reference' && !refs[c.name]?.length && !c.nullable).map((c) => c.name));

  async function write() {
    if (!details || running) return;
    const total = Math.min(100_000, Math.max(1, Math.round(count)));
    if (!(await connections.mayChange(connId, `INSERT INTO ${qualified(schema, table, conn?.driver)} -- ${total}`))) return;
    running = true;
    stop = false;
    error = null;
    done = 0;
    try {
      const rows = generate(total);
      while (done < total && !stop) {
        const changes = [];
        for (let i = 0; i < BATCH && done + i < total; i++) {
          const values = rows.next().value as Cell[];
          changes.push({ kind: 'insert' as const, values: used.map((c, k) => ({ column: c.name, value: values[k] })) });
        }
        const r = await rpc('saveChanges', { id: connId, schema, table, columns: info, changes, dryRun: false });
        if (!r.saved) throw new Error(r.error?.message ?? 'not saved');
        done += changes.length;
      }
      ui.notify(tr(`${done.toLocaleString(locale)} linhas criadas em ${table}.`, `${done.toLocaleString(locale)} rows created in ${table}.`), 'ok');
      for (const t of workspace.tabs) if (t.kind === 'table' && t.connId === connId && t.schema === schema && t.name === table) void loader.refreshTable(t, true);
      if (!stop) ui.dialog = null;
    } catch (e) {
      error = String((e as Error).message ?? e);
      if (done) error += tr(` (${done} linhas já estavam salvas)`, ` (${done} rows were already saved)`);
    } finally {
      running = false;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !running && (ui.dialog = null)} />
<div class="modal-backdrop" role="presentation" onclick={() => !running && (ui.dialog = null)}></div>
<div class="modal" role="dialog" aria-modal="true" aria-labelledby="mocktitle" style:--w="820px">
  <h2 id="mocktitle">{tr(`Gerar dados de teste em ${table}`, `Generate test data in ${table}`)}</h2>
  {#if conn && connections.isProduction(conn.id)}<p class="bad"><Icon name="warn" size={14} />{tr('Esta conexão é de produção.', 'This is a production connection.')}</p>{/if}
  {#if details}
    <div class="cols scroll-thin">
      {#each details.columns as c (c.name)}
        {@const m = makers[c.name]}
        <div class="col">
          <span class="n"><b>{c.name}</b><small>{c.dataType}</small></span>
          <select class="input sm" bind:value={m.id} aria-label={tr(`Conteúdo de ${c.name}`, `Content of ${c.name}`)}>
            {#each MAKERS as [id, label] (id)}{#if (id !== 'reference' || c.name in refs) && (id !== 'null' || c.nullable)}<option value={id}>{label}</option>{/if}{/each}
          </select>
          <span class="opts">
            {#if m.id === 'int' || m.id === 'decimal'}
              <input class="input sm" type="number" bind:value={m.min} aria-label={tr('De', 'From')} /> {tr('a', 'to')} <input class="input sm" type="number" bind:value={m.max} aria-label={tr('Até', 'To')} />
            {:else if m.id === 'sequence'}{tr('a partir de', 'starting at')} <input class="input sm" type="number" bind:value={m.min} aria-label={tr('A partir de', 'Starting at')} />
            {:else if m.id === 'list'}<textarea class="input" rows="2" placeholder={tr('Um por linha', 'One per line')} bind:value={m.options} aria-label={tr('Valores', 'Values')}></textarea>{/if}
          </span>
          {#if c.nullable && m.id !== 'skip' && m.id !== 'null'}<label class="nulls"><input class="input sm" type="number" min="0" max="100" bind:value={m.nulls} />% NULL</label>{/if}
        </div>
      {/each}
    </div>
    <h3>{tr('Como vai ficar', 'What it will look like')} <button class="btn sm ghost" onclick={() => (seed = Math.floor(Math.random() * 1e9))}><Icon name="refresh" size={12} />{tr('Sortear de novo', 'Draw again')}</button></h3>
    <div class="sample scroll-thin"><table><thead><tr>{#each used as c (c.name)}<th>{c.name}</th>{/each}</tr></thead><tbody>{#each sample as r, i (i)}<tr>{#each r as v, k (k)}<td class:dim={v === null}>{v === null ? 'NULL' : String(v)}</td>{/each}</tr>{/each}</tbody></table></div>
  {:else if !error}<p><span class="spin"></span> {tr('Lendo a tabela…', 'Reading the table…')}</p>{/if}
  {#if missing.length}<p class="bad">{tr(`Crie antes linhas na tabela referenciada por ${missing.join(', ')}.`, `First create rows in the table referenced by ${missing.join(', ')}.`)}</p>{/if}
  {#if error}<p class="bad">{error}</p>{/if}
  <div class="actions">
    <label>{tr('Linhas', 'Rows')} <input class="input" type="number" min="1" max="100000" bind:value={count} disabled={running} /></label>
    {#if running}<progress value={done} max={count}></progress><span>{done.toLocaleString(locale)}</span>{/if}
    <span class="grow"></span>
    <button class="btn ghost" onclick={() => (running ? (stop = true) : (ui.dialog = null))}>{running ? tr('Parar', 'Stop') : tr('Fechar', 'Close')}</button>
    <button class="btn primary" disabled={!details || running || !used.length || missing.length > 0 || conn?.readOnly || !(count >= 1)} onclick={write}>{tr('Gerar linhas', 'Generate rows')}</button>
  </div>
</div>

<style>
  h2 {
    margin: 0 0 12px;
    font: 600 18px var(--display);
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 14px 0 6px;
    font: 600 13px var(--font);
  }
  .cols {
    max-height: 42vh;
    overflow: auto;
  }
  .col {
    display: grid;
    grid-template-columns: 180px 210px 1fr 112px;
    align-items: center;
    gap: 12px;
    padding: 5px 0;
    border-bottom: 1px solid var(--line-soft);
    font-size: 12.5px;
  }
  .n b,
  .n small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .n b {
    font: 600 12.5px var(--mono);
  }
  small {
    color: var(--muted);
  }
  .opts {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--muted);
  }
  .opts input {
    width: 86px;
  }
  .opts textarea {
    width: 100%;
  }
  .nulls {
    white-space: nowrap;
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--muted);
  }
  .nulls input {
    width: 50px;
  }
  .sample {
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  table {
    border-collapse: collapse;
    font: 12px var(--mono);
  }
  th,
  td {
    padding: 5px 10px;
    text-align: left;
    white-space: nowrap;
    max-width: 260px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  th {
    color: var(--muted);
    border-bottom: 1px solid var(--line);
  }
  .dim {
    color: var(--faint);
  }
  .bad {
    display: flex;
    gap: 7px;
    color: var(--red);
    font-size: 13px;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 16px;
    font-size: 13px;
  }
  .actions input {
    width: 100px;
  }
  .grow {
    flex: 1;
  }
</style>
