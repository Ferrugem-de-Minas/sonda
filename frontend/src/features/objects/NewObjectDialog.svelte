<script lang="ts">
  import { untrack } from 'svelte';
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import Icon from '../../components/Icon.svelte';
  import { blank, build, placeOf, recipes, script, visible, type Field, type Values } from '../../lib/sql/newObject';
  import { optionsOf, runAll } from './create';

  let { connId, schema, kind = null, values = {}, done }: { connId: string; schema: string; kind?: string | null; values?: Values; done?: () => void } = $props();

  const conn = $derived(connections.get(connId));
  const at = $derived(conn ? placeOf(conn, schema) : null);
  const list = $derived(at ? recipes(at) : []);
  let picked = $state(untrack(() => kind));
  const recipe = $derived(list.find((r) => r.kind === picked) ?? list[0] ?? null);
  let v = $state<Values>({});
  let options = $state<Record<string, string[]>>({});
  let error = $state<string | null>(null);
  let running = $state(false);
  let touched = $state(false);

  // Another kind keeps what fits both, such as the name and the table.
  $effect(() => {
    const r = recipe;
    if (!r) return;
    untrack(() => {
      const next = { ...blank(r), ...values };
      for (const k of ['name', 'table', 'comment']) if (v[k] && k in next) next[k] = v[k];
      v = next;
      error = null;
      for (const f of r.fields) if (f.from && conn && !options[f.from]) void optionsOf(conn, schema, f.from).then((o) => (options[f.from!] = o));
    });
  });

  const written = $derived.by(() => {
    if (!recipe || !at) return { sql: [] as string[], missing: null as string | null };
    try {
      return { sql: build(recipe, v, at), missing: null };
    } catch (e) {
      return { sql: [], missing: String((e as Error).message ?? e) };
    }
  });

  const opts = (f: Field) => f.options ?? (f.from ? (options[f.from] ?? []) : []);
  function mark(f: Field, o: string, on: boolean) {
    const now = (v[f.key] as string[]) ?? [];
    v[f.key] = on ? [...now, o] : now.filter((x) => x !== o);
  }

  async function run() {
    touched = true;
    if (!conn || !recipe || !written.sql.length || running) return;
    running = true;
    error = null;
    try {
      await connections.ensureConnected(connId);
      await runAll(conn, written.sql);
      ui.notify(tr(`${String(v.name).trim()} foi criado.`, `${String(v.name).trim()} was created.`), 'ok');
      ui.dialog = null;
      if (recipe.kind === 'schema') await catalog.loadSchemas(connId);
      else await catalog.loadObjects(connId, schema, true);
      done?.();
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      running = false;
    }
  }
  function toEditor() {
    if (!conn || !written.sql.length) return void (touched = true);
    ui.dialog = null;
    workspace.newSqlTab(connId, script(written.sql, conn.driver), schema);
  }

  /** Tab writes two spaces in the code; Escape gives the key back to the window. */
  function keys(e: KeyboardEvent & { currentTarget: HTMLTextAreaElement }, key: string) {
    if (e.key !== 'Tab' || e.shiftKey) return;
    e.preventDefault();
    const el = e.currentTarget;
    const i = el.selectionStart;
    v[key] = el.value.slice(0, i) + '  ' + el.value.slice(el.selectionEnd);
    requestAnimationFrame(() => el.setSelectionRange(i + 2, i + 2));
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape' && !running) ui.dialog = null; if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) void run(); }} />
<div class="modal-backdrop" role="presentation"></div>
<div class="modal" role="dialog" aria-modal="true" aria-labelledby="notitle" style:--w="860px">
  <h2 id="notitle">{tr('Criar', 'Create')} <small>{conn?.name}{schema ? ` · ${schema}` : ''}</small></h2>
  <div class="cols">
    <div class="kinds scroll-thin" role="radiogroup" aria-label={tr('O que criar', 'What to create')}>
      {#each list as r (r.kind)}
        <button role="radio" aria-checked={recipe?.kind === r.kind} class:on={recipe?.kind === r.kind} disabled={running} onclick={() => (picked = r.kind)}><Icon name={r.icon} size={15} />{r.label}</button>
      {/each}
    </div>
    {#if recipe}
      <form class="fields scroll-thin" onsubmit={(e) => { e.preventDefault(); void run(); }}>
        <p class="what">{recipe.what}</p>
        {#each recipe.fields.filter((f) => visible(f, v)) as f (recipe.kind + f.key)}
          {#if f.type === 'check'}
            <label class="ck"><input type="checkbox" checked={!!v[f.key]} onchange={(e) => (v[f.key] = e.currentTarget.checked)} />{f.label}</label>
          {:else if f.type === 'many'}
            <fieldset class="f">
              <legend>{f.label}</legend>
              <div class="many">
                {#each opts(f) as o (o)}<label class="pk" class:on={(v[f.key] as string[])?.includes(o)}><input type="checkbox" checked={(v[f.key] as string[])?.includes(o)} onchange={(e) => mark(f, o, e.currentTarget.checked)} />{o}</label>{/each}
              </div>
              {#if f.hint}<small>{f.hint}</small>{/if}
            </fieldset>
          {:else}
            <label class="f" class:tall={f.type === 'code'}>
              <span>{f.label}</span>
              {#if f.type === 'code'}
                <textarea class="input mono" rows={f.key === 'labels' ? 4 : 9} spellcheck="false" value={String(v[f.key] ?? '')} oninput={(e) => (v[f.key] = e.currentTarget.value)} onkeydown={(e) => keys(e, f.key)}></textarea>
              {:else if f.type === 'select'}
                <select class="input" value={String(v[f.key] ?? '')} onchange={(e) => (v[f.key] = e.currentTarget.value)}>{#each opts(f) as o (o)}<option value={o}>{o}</option>{/each}</select>
              {:else}
                <input class="input mono" value={String(v[f.key] ?? '')} oninput={(e) => (v[f.key] = e.currentTarget.value)} list={f.type === 'choice' ? `opts-${f.key}` : undefined} placeholder={f.hint ?? ''} title={f.hint ?? ''} spellcheck="false" autocomplete="off" />
                {#if f.type === 'choice'}<datalist id="opts-{f.key}">{#each opts(f) as o (o)}<option value={o}></option>{/each}</datalist>{/if}
              {/if}
            </label>
          {/if}
        {/each}
        <button type="submit" hidden aria-hidden="true" tabindex="-1"></button>
      </form>
    {/if}
  </div>
  <pre class="sql scroll-thin">{conn && written.sql.length ? script(written.sql, conn.driver).trimEnd() : `-- ${written.missing ?? ''}`}</pre>
  {#if error || (touched && written.missing)}<p class="err" role="alert"><Icon name="warn" size={14} />{error ?? written.missing}</p>{/if}
  <div class="actions">
    <button class="btn ghost" onclick={toEditor} disabled={running}><Icon name="sql" size={14} />{tr('Abrir no editor', 'Open in the editor')}</button>
    <span class="grow"></span>
    <button class="btn ghost" onclick={() => (ui.dialog = null)} disabled={running}>{tr('Cancelar', 'Cancel')}</button>
    <button class="btn primary" onclick={run} disabled={running || conn?.readOnly} title={conn?.readOnly ? tr('A conexão é somente leitura.', 'The connection is read-only.') : 'Ctrl Enter'}>{#if running}<span class="spin"></span>{/if}{tr('Criar', 'Create')}</button>
  </div>
</div>

<style>
  h2 {
    margin: 0 0 14px;
    font: 600 18px var(--display);
  }
  h2 small {
    margin-left: 6px;
    color: var(--muted);
    font: 400 13px var(--font);
  }
  .cols {
    display: grid;
    grid-template-columns: 178px 1fr;
    gap: 18px;
    height: min(430px, 52vh);
  }
  .kinds {
    display: flex;
    flex-direction: column;
    gap: 2px;
    overflow: auto;
    padding-right: 4px;
  }
  .kinds button {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 8px 10px;
    border: 0;
    border-radius: 7px;
    background: none;
    color: var(--ink-2);
    font: inherit;
    font-size: 13px;
    text-align: left;
    cursor: pointer;
  }
  .kinds button:hover {
    background: var(--row-hover);
  }
  .kinds button.on {
    background: var(--accent-soft);
    color: var(--ink);
  }
  .kinds button.on :global(svg) {
    color: var(--accent);
  }
  .kinds button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .fields {
    display: grid;
    grid-template-columns: 1fr 1fr;
    align-content: start;
    gap: 12px 14px;
    overflow: auto;
    padding: 0 6px 4px 2px;
  }
  .what,
  .tall,
  .ck,
  fieldset {
    grid-column: 1 / -1;
  }
  .what {
    margin: 0;
    color: var(--muted);
    font-size: 13px;
  }
  .f {
    display: flex;
    flex-direction: column;
    gap: 5px;
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
    color: var(--ink-2);
    font-size: 12.5px;
  }
  .f small {
    color: var(--muted);
  }
  legend {
    padding: 0 0 5px;
  }
  textarea {
    resize: vertical;
    font-size: 12.5px;
    line-height: 1.5;
  }
  .ck {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 13px;
    color: var(--ink-2);
  }
  .many {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .pk {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 4px 9px;
    border: 1px solid var(--line);
    border-radius: 7px;
    cursor: pointer;
    font: 12px var(--mono);
  }
  .pk.on {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--ink);
  }
  .sql {
    max-height: 130px;
    overflow: auto;
    margin: 14px 0 0;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--bg);
    color: var(--ink-2);
    font: 12px/1.55 var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .err {
    display: flex;
    gap: 7px;
    margin: 10px 0 0;
    color: var(--red);
    font-size: 13px;
    white-space: pre-wrap;
  }
  .err :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .actions {
    display: flex;
    gap: 8px;
    margin-top: 14px;
  }
  .grow {
    flex: 1;
  }
</style>
