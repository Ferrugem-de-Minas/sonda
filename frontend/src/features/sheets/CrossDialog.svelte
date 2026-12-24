<script lang="ts">
  /** Looks for the lines of a spreadsheet in a table of any other database. */
  import { locale, tr } from '../../lib/i18n';
  import { databaseLabel, isJoined } from '../../lib/dialects.svelte';
  import { crossSql, type Show } from '../../lib/sql/cross';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { projects } from '../../state/projects.svelte';
  import { runner } from '../../state/runner.svelte';
  import { sheets } from '../../state/sheets.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import Icon from '../../components/Icon.svelte';
  import { countMatches, crossing, guessKeys, type Counts } from './crossing';

  let { table }: { table: string } = $props();
  // svelte-ignore state_referenced_locally
  const sheet = sheets.get(table);
  const mine = sheet?.spec.fields ?? [];
  const others = $derived(projects.mine.filter((c) => !isJoined(c) && c.id !== sheets.connId));

  let connId = $state('');
  let schema = $state('');
  let other = $state('');
  let key = $state(mine[0]?.name ?? '');
  let otherKey = $state('');
  let columns = $state<string[]>([]);
  let show = $state<Show>('all');
  let loose = $state(false);
  let busy = $state(false);
  let error = $state<string | null>(null);
  /** How many lines are found, comparing as it is and only by what matters. */
  let counts = $state<Counts | null>(null);

  const schemas = $derived((catalog.schemas[connId] ?? []).filter((s) => !s.system));
  const loaded = $derived(catalog.objects[`${connId}|${schema}`]);
  const listed = $derived(Array.isArray(loaded) ? loaded : []);
  const tables = $derived(listed.filter((o) => ['table', 'view', 'matview', 'partitioned', 'foreign'].includes(o.kind)));

  const fail = (e: unknown) => (error = String((e as Error).message ?? e));
  async function pickConnection(id: string) {
    connId = id;
    schema = other = otherKey = '';
    columns = [];
    counts = error = null;
    if (!id) return;
    busy = true;
    try {
      if (!(await connections.ensureConnected(id))) return void (connections.connectErrors[id] && fail(new Error(connections.connectErrors[id])));
      if (!catalog.schemas[id]) await catalog.loadSchemas(id);
      await pickSchema(catalog.currentSchema(id) ?? schemas[0]?.name ?? '');
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  async function pickSchema(s: string) {
    schema = s;
    other = otherKey = '';
    columns = [];
    counts = null;
    if (s) await catalog.loadObjects(connId, s).catch(fail);
  }
  async function pickTable(name: string) {
    other = name;
    otherKey = '';
    columns = [];
    counts = error = null;
    if (!tables.some((t) => t.name === name)) return;
    try {
      const d = await catalog.tableDetails(connId, schema, name);
      columns = d.columns.map((c) => c.name);
      const guess = guessKeys(table, mine.map((f) => f.name), name, columns);
      if (guess) [key, otherKey] = guess;
    } catch (e) {
      fail(e);
    }
  }
  const ready = $derived(!busy && columns.length > 0 && !!key && !!otherKey);

  const build = () => crossing({ table, key, connId, schema, other, columns, otherKey, show, loose });
  async function count() {
    busy = true;
    error = null;
    try {
      const b = await build();
      if (!b) return;
      counts = await countMatches(b.joined, b.cross);
      loose = counts.loose > counts.exact;
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  async function go() {
    busy = true;
    error = null;
    try {
      const b = await build();
      if (!b) return;
      workspace.newSqlTab(b.joined.id, crossSql(b.cross));
      ui.dialog = null;
      const t = workspace.activeTab;
      if (t?.kind === 'sql') void runner.run(t, 'all', 0);
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }
  const n = (x: number) => x.toLocaleString(locale);
  const SHOWS: { id: Show; label: string }[] = [
    { id: 'all', label: tr('Todas, dizendo quais achou', 'All, saying which were found') },
    { id: 'found', label: tr('Só as que achou', 'Only the found ones') },
    { id: 'missing', label: tr('Só as que não achou', 'Only the missing ones') },
  ];
  const close = () => !busy && (ui.dialog = null);
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && close()} />
<div class="modal-backdrop" role="presentation" onclick={close}></div>
<div class="modal" role="dialog" aria-modal="true" aria-labelledby="crtitle" style:--w="640px">
  <form onsubmit={(e) => (e.preventDefault(), void go())}>
    <h2 id="crtitle">{tr('Cruzar com um banco', 'Cross with a database')}</h2>
    <p class="say">{tr(`Procura cada linha de ${table} numa tabela de outro banco, que só é lido.`, `Looks for each line of ${table} in a table of another database, which is only read.`)}</p>
    <label class="fld"><span>{tr('Banco', 'Database')}</span>
      <select class="input" value={connId} disabled={busy} onchange={(e) => pickConnection(e.currentTarget.value)}>
        <option value="">{others.length ? tr('Escolha a conexão', 'Choose the connection') : tr('Nenhuma outra conexão neste projeto', 'No other connection in this project')}</option>
        {#each others as c (c.id)}<option value={c.id}>{c.name} · {databaseLabel(c)}</option>{/each}
      </select>
    </label>
    {#if schemas.length}
      <div class="two">
        <label class="fld"><span>{tr('Esquema', 'Schema')}</span><select class="input" value={schema} disabled={busy} onchange={(e) => pickSchema(e.currentTarget.value)}>{#each schemas as s (s.name)}<option value={s.name}>{s.name}</option>{/each}</select></label>
        <label class="fld"><span>{tr('Tabela', 'Table')}</span><input class="input mono" list="crtables" value={other} disabled={busy} oninput={(e) => pickTable(e.currentTarget.value)} spellcheck="false" autocomplete="off" /><datalist id="crtables">{#each tables as t (t.name)}<option value={t.name}></option>{/each}</datalist></label>
      </div>
    {/if}
    {#if columns.length}
      <div class="two keys">
        <label class="fld"><span>{tr(`Coluna de ${table}`, `Column of ${table}`)}</span><select class="input mono" bind:value={key} onchange={() => (counts = null)}>{#each mine as f (f.key)}<option value={f.name}>{f.name}</option>{/each}</select></label>
        <label class="fld"><span>{tr(`é igual a, em ${other}`, `equals, in ${other}`)}</span><select class="input mono" bind:value={otherKey} onchange={() => (counts = null)}><option value="">{tr('Escolha', 'Choose')}</option>{#each columns as c (c)}<option value={c}>{c}</option>{/each}</select></label>
      </div>
      <label class="ck"><input type="checkbox" bind:checked={loose} /><span>{tr('Ignorar pontos, traços, espaços e zeros à esquerda', 'Ignore dots, dashes, spaces and zeros at the left')}</span></label>
      <div class="count">
        <button type="button" class="btn sm" disabled={!ready} onclick={count}><Icon name="check" size={13} />{tr('Conferir as chaves', 'Check the keys')}</button>
        {#if counts}
          <span role="status"><b>{n(loose ? counts.loose : counts.exact)}</b> {tr(`de ${n(counts.total)} linhas têm par`, `of ${n(counts.total)} lines have a match`)}{#if counts.loose > counts.exact}<small>{tr(`Comparando sem ignorar nada seriam ${n(counts.exact)}: as chaves estão escritas de jeitos diferentes.`, `Without ignoring anything it would be ${n(counts.exact)}: the keys are written in different ways.`)}</small>{/if}</span>
        {/if}
      </div>
      <div class="shows" role="radiogroup" aria-label={tr('O que mostrar', 'What to show')}>
        {#each SHOWS as s (s.id)}<label class="ck"><input type="radio" name="crshow" value={s.id} bind:group={show} /><span>{s.label}</span></label>{/each}
      </div>
    {/if}
    {#if error}<p class="err" role="alert"><Icon name="warn" size={14} />{error}</p>{/if}
    <div class="actions">
      <button type="button" class="btn ghost" disabled={busy} onclick={close}>{tr('Agora não', 'Not now')}</button>
      <button type="submit" class="btn primary" disabled={!ready}>{#if busy}<span class="spin sm"></span>{:else}<Icon name="link" size={13} />{/if}{tr('Cruzar', 'Cross')}</button>
    </div>
  </form>
</div>

<style>
  form { display: flex; flex-direction: column; gap: 12px; }
  .say { margin: -4px 0 0; color: var(--muted); font-size: 13px; }
  .fld { display: flex; flex-direction: column; gap: 5px; color: var(--muted); font-size: 12.5px; min-width: 0; }
  .fld .input { width: 100%; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 12px; }
  .ck { display: flex; align-items: center; gap: 8px; font-size: 13px; }
  .count { display: flex; align-items: flex-start; gap: 12px; font-size: 13px; }
  .count span { padding-top: 4px; }
  small { display: block; color: var(--muted); font-size: 12px; }
  .shows { display: flex; flex-wrap: wrap; gap: 8px 18px; padding-top: 10px; border-top: 1px solid var(--line); }
  .err { display: flex; gap: 8px; margin: 0; color: var(--red); font-size: 13px; overflow-wrap: anywhere; }
  .err :global(svg) { flex: none; margin-top: 2px; }
  .actions { margin-top: 0; }
</style>
