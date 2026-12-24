<script lang="ts">
  import { focus } from '../../lib/focus';
  import { tr } from '../../lib/i18n';
  import { onDestroy } from 'svelte';
  import { connections } from '../../state/connections.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import type { DebugTab } from '../../state/types';
  import { workspace } from '../../state/workspace.svelte';
  import { rpc } from '../../api';
  import type { DebugSupport } from '../../api/generated/DebugSupport';
  import type { DebugTarget } from '../../api/generated/DebugTarget';
  import type { DebugState } from '../../api/generated/DebugState';
  import type { DebugStep } from '../../api/generated/DebugStep';
  import { match, pressed } from '../../lib/shortcuts';
  import Icon from '../../components/Icon.svelte';

  let { tab }: { tab: DebugTab } = $props();

  let support = $state<DebugSupport | null>(null);
  let targets = $state<DebugTarget[]>([]);
  let pick = $state(0);
  let values = $state<string[]>([]);
  let keep = $state(false);
  let ranKeep = $state(false);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let st = $state<DebugState | null>(null);
  let editing = $state<string | null>(null);
  let editValue = $state('');

  const target = $derived(targets[pick] ?? null);
  const inputs = $derived((target?.args ?? []).filter((a) => a.mode !== 'out' && a.mode !== 'table'));
  const running = $derived(!!st && !st.finished);
  const readOnly = $derived(!!connections.get(tab.connId)?.readOnly);
  const lines = $derived((st?.source ?? '').split('\n'));

  $effect(() => {
    void (async () => {
      try {
        if (!(await connections.ensureConnected(tab.connId))) return;
        support = await rpc('debugSupport', { id: tab.connId });
        targets = await rpc('debugTargets', { id: tab.connId, schema: tab.schema, name: tab.name });
        if (!targets.length) error = tr(`${tab.name} não é uma função em PL/pgSQL: o depurador só entra nessas.`, `${tab.name} is not a PL/pgSQL function: the debugger can only step into those.`);
      } catch (e) {
        error = String((e as Error).message ?? e);
      }
    })();
  });
  $effect(() => {
    values = inputs.map(() => '');
  });

  function remember(s: DebugState) {
    st = s;
    if (s.finished) delete workspace.debugRuns[tab.id];
    else workspace.debugRuns[tab.id] = s.debugId;
  }

  async function start() {
    if (!target) return;
    busy = true;
    error = null;
    ranKeep = keep;
    try {
      remember(await rpc('debugStart', { id: tab.connId, schema: tab.schema, name: tab.name, oid: target.oid, values: $state.snapshot(values), keep }));
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      busy = false;
    }
  }

  async function step(how: DebugStep) {
    if (!st || st.finished || busy) return;
    busy = true;
    error = null;
    try {
      remember(await rpc('debugStep', { debugId: st.debugId, step: how }));
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      busy = false;
    }
  }

  async function stop() {
    if (!st || st.finished) return;
    const id = st.debugId;
    try {
      await rpc('debugStop', { debugId: id });
    } catch {
      /* already gone */
    }
    delete workspace.debugRuns[tab.id];
    st = { ...st, finished: true, error: tr('Parada. O que a função tinha feito foi desfeito.', 'Stopped. What the function had done was undone.') };
  }

  async function toggle(line: number) {
    if (!running || !st) return;
    try {
      st.breakpoints = await rpc('debugBreakpoint', { debugId: st.debugId, line, on: !st.breakpoints.includes(line) });
    } catch (e) {
      error = String((e as Error).message ?? e);
    }
  }

  async function setValue(name: string) {
    if (!st) return;
    const value = editValue;
    editing = null;
    try {
      remember(await rpc('debugSetValue', { debugId: st.debugId, name, value }));
    } catch (e) {
      error = String((e as Error).message ?? e);
    }
  }

  function key(e: KeyboardEvent) {
    if (workspace.activeTabId !== tab.id || !running) return;
    const id = match('debug', pressed(e), prefs.settings.shortcuts);
    if (!id) return;
    if (id === 'stop') stop();
    else step(id === 'step_over' ? 'over' : id === 'step_into' ? 'into' : 'continue');
    e.preventDefault();
  }

  // Keep the current line in view.
  let codeEl = $state<HTMLElement>();
  $effect(() => {
    const l = st?.line;
    if (!l || !codeEl) return;
    queueMicrotask(() => codeEl?.querySelector(`[data-line="${l}"]`)?.scrollIntoView({ block: 'nearest' }));
  });

  onDestroy(() => {
    if (st && !st.finished) void rpc('debugStop', { debugId: st.debugId }).catch(() => {});
  });

  function cell(v: unknown) {
    return v === null || v === undefined ? 'NULL' : typeof v === 'object' ? JSON.stringify(v) : String(v);
  }
  const CLASS: Record<string, string> = { A: tr('argumento', 'argument'), L: 'local', P: tr('parâmetro', 'parameter') };
</script>

<svelte:window onkeydown={key} />

<div class="dbg">
  <header class="head">
    <div class="title">
      <span class="ic"><Icon name="bug" size={18} /></span>
      <div>
        <h2>{tr('Depurar', 'Debug')} <span class="mono">{tab.schema}.{tab.name}</span></h2>
        <p>{connections.get(tab.connId)?.name ?? ''} {tr('· PL/pgSQL, pela extensão pldebugger', '· PL/pgSQL, through the pldebugger extension')}</p>
      </div>
    </div>
    {#if running}
      <div class="ctl" role="toolbar" aria-label={tr('Passos', 'Steps')}>
        <button class="btn sm" onclick={() => step('over')} disabled={busy} title={tr('Passar por cima', 'Step over') + prefs.hint('step_over')}><Icon name="stepover" size={14} />{tr('Passar', 'Step over')}</button>
        <button class="btn sm" onclick={() => step('into')} disabled={busy} title={tr('Entrar na chamada', 'Step into the call') + prefs.hint('step_into')}><Icon name="stepinto" size={14} />{tr('Entrar', 'Step into')}</button>
        <button class="btn sm primary" onclick={() => step('continue')} disabled={busy} title={tr('Continuar até a próxima parada', 'Continue to the next breakpoint') + prefs.hint('continue')}><Icon name="play" size={13} />{tr('Continuar', 'Continue')}</button>
        <button class="btn sm danger" onclick={stop} title={tr('Parar e desfazer', 'Stop and undo') + prefs.hint('stop')}><Icon name="stop" size={13} />{tr('Parar', 'Stop')}</button>
      </div>
    {/if}
  </header>

  {#if error}<p class="err"><Icon name="warn" size={14} />{error}</p>{/if}

  {#if support && !support.ok}
    <section class="setup">
      <h3>{tr('Este servidor ainda não deixa depurar', "This server doesn't allow debugging yet")}</h3>
      <ul>{#each support.missing as m (m)}<li>{m}</li>{/each}</ul>
      <p class="muted">{tr('Quem administra o servidor faz isso uma vez. Depois, abra esta aba de novo.', 'Whoever administers the server does this once. Then open this tab again.')}</p>
      <pre class="snip">{tr(`# postgresql.conf (depois, reiniciar o PostgreSQL)
shared_preload_libraries = 'plugin_debugger'

-- no banco, como superusuário
CREATE EXTENSION IF NOT EXISTS pldbgapi;`, "# postgresql.conf (then restart PostgreSQL)\nshared_preload_libraries = 'plugin_debugger'\n\n-- in the database, as superuser\nCREATE EXTENSION IF NOT EXISTS pldbgapi;")}</pre>
    </section>
  {:else if !st}
    {#if target}
      <section class="setup">
        {#if targets.length > 1}
          <label class="f">{tr('Versão', 'Version')}
            <select class="input" bind:value={pick}>{#each targets as t, i (t.oid)}<option value={i}>{t.name}({t.signature})</option>{/each}</select>
          </label>
        {/if}
        <h3>{target.procedure ? tr('Procedimento', 'Procedure') : tr('Função', 'Function')} {target.name}({target.signature}){#if target.returns}<span class="ret"> → {target.returns}</span>{/if}</h3>
        {#if inputs.length}
          <p class="muted">{tr('Valores dos argumentos, como expressões SQL:', 'Argument values, as SQL expressions:')} <code>42</code>, <code>{tr("'texto'", "'text'")}</code>, <code>NULL</code>, <code>now()</code>.</p>
          <div class="args">
            {#each inputs as a, i (a.name + i)}
              <label><span class="mono">{a.name || `arg${i + 1}`}</span><small>{a.dataType}</small>
                <input class="input mono" bind:value={values[i]} placeholder="NULL" spellcheck="false" onkeydown={(e) => e.key === 'Enter' && start()} />
              </label>
            {/each}
          </div>
        {:else}
          <p class="muted">{tr('Sem argumentos.', 'No arguments.')}</p>
        {/if}
        {#if readOnly}<p class="err inline"><Icon name="lock" size={14} />{tr('Esta conexão é somente leitura, e o depurador roda a função de verdade. Use uma conexão com escrita.', 'This connection is read-only, and the debugger really runs the function. Use a connection that can write.')}</p>{/if}
        <label class="keep"><input type="checkbox" bind:checked={keep} />{tr('Manter o que a função gravar (COMMIT no fim)', 'Keep what the function writes (COMMIT at the end)')}</label>
        <p class="muted small">{keep ? tr('As mudanças feitas pela função ficam no banco.', 'The changes made by the function stay in the database.') : tr('A função roda numa transação desfeita no fim: nada do que ela gravar fica.', 'The function runs in a transaction that is undone at the end: nothing it writes stays.')}</p>
        <button class="btn primary" onclick={start} disabled={busy || readOnly || (support !== null && !support.ok)}>
          {#if busy}<span class="spin"></span>{tr('Esperando a primeira linha…', 'Waiting for the first line…')}{:else}<Icon name="bug" size={14} />{tr('Começar a depurar', 'Start debugging')}{/if}
        </button>
      </section>
    {:else if !error}
      <p class="muted pad"><span class="spin"></span>{tr('Lendo a função…', 'Reading the function…')}</p>
    {/if}
  {:else}
    <div class="run">
      <div class="code scroll-thin" bind:this={codeEl} role="list" aria-label={tr('Código da função', 'Function code')}>
        {#each lines as l, i (i)}
          {@const n = i + 1}
          <div class="ln" class:cur={!st.finished && st.line === n} class:bp={st.breakpoints.includes(n)} data-line={n} role="listitem">
            <button class="gut" onclick={() => toggle(n)} disabled={!running} aria-label={tr(`${st.breakpoints.includes(n) ? 'Tirar' : 'Pôr'} parada na linha ${n}`, `${st.breakpoints.includes(n) ? 'Remove' : 'Set'} breakpoint on line ${n}`)} title={tr('Parada nesta linha', 'Breakpoint on this line')}>
              <span class="dot"></span>{n}
            </button>
            <span class="src">{l || ' '}</span>
          </div>
        {/each}
      </div>
      <aside class="panel scroll-thin">
        {#if st.finished}
          <section>
            <h4>{st.error ? tr('Terminou com erro', 'Ended with an error') : tr('Terminou', 'Ended')}</h4>
            {#if st.error}<p class="errtext">{st.error}</p>{/if}
            {#if !st.error}<p class="muted small">{ranKeep ? tr('O que a função gravou ficou no banco.', 'What the function wrote stayed in the database.') : tr('O que a função gravou foi desfeito.', 'What the function wrote was undone.')}</p>{/if}
            {#if st.columns.length}
              <div class="res scroll-thin">
                <table>
                  <thead><tr>{#each st.columns as c (c)}<th>{c}</th>{/each}</tr></thead>
                  <tbody>{#each st.rows as r, i (i)}<tr>{#each r as v, j (j)}<td class:null={v === null}>{cell(v)}</td>{/each}</tr>{/each}</tbody>
                </table>
              </div>
            {/if}
            <button class="btn sm" onclick={() => (st = null)}><Icon name="refresh" size={13} />{tr('Depurar de novo', 'Debug again')}</button>
          </section>
        {:else}
          <section>
            <h4>{tr('Variáveis', 'Variables')} <small>{tr('clique duas vezes no valor para trocar', 'double-click a value to change it')}</small></h4>
            <table class="vars">
              <tbody>
                {#each st.variables as v (v.name)}
                  <tr>
                    <td class="vn" title={CLASS[v.class] ?? v.class}><span class="vc vc-{v.class}">{v.class}</span>{v.name}</td>
                    <td class="vt">{v.dataType}</td>
                    <td class="vv" class:null={v.value === null} ondblclick={() => { editing = v.name; editValue = v.value ?? ''; }}>
                      {#if editing === v.name}
                        <input class="input sm mono" bind:value={editValue} use:focus onkeydown={(e) => { if (e.key === 'Enter') setValue(v.name); else if (e.key === 'Escape') editing = null; }} onblur={() => (editing = null)} />
                      {:else}{v.value ?? 'NULL'}{/if}
                    </td>
                  </tr>
                {:else}
                  <tr><td class="muted">{tr('Nenhuma variável nesta linha.', 'No variables on this line.')}</td></tr>
                {/each}
              </tbody>
            </table>
          </section>
          <section>
            <h4>{tr('Pilha', 'Stack')}</h4>
            <ol class="stack">
              {#each st.stack as f (f.level)}
                <li class:top={f.level === 0}><span class="mono">{f.name}</span><small>{tr('linha', 'line')} {f.line}{f.args ? ` · ${f.args}` : ''}</small></li>
              {/each}
            </ol>
          </section>
        {/if}
      </aside>
    </div>
  {/if}
</div>

<style>
  .dbg {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    padding: 16px 22px 12px;
    border-bottom: 1px solid var(--line);
  }
  .title {
    display: flex;
    gap: 12px;
    align-items: center;
    min-width: 0;
  }
  .ic {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 10px;
    background: color-mix(in srgb, var(--red) 14%, transparent);
    color: var(--red);
    flex: none;
  }
  h2 {
    margin: 0 0 2px;
    font: 600 17px var(--display, var(--font));
  }
  h2 .mono {
    font: 500 15px var(--mono);
  }
  .head p {
    margin: 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .ctl {
    display: flex;
    gap: 6px;
  }
  .err {
    display: flex;
    gap: 8px;
    align-items: center;
    margin: 12px 22px 0;
    padding: 9px 12px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--red) 12%, transparent);
    color: var(--red);
    font-size: 13px;
  }
  .err.inline {
    margin: 0 0 12px;
  }
  .setup {
    max-width: 640px;
    padding: 20px 22px;
  }
  h3 {
    margin: 0 0 10px;
    font: 600 14.5px var(--font);
  }
  .ret {
    color: var(--muted);
    font-weight: 400;
  }
  .setup ul {
    margin: 0 0 10px;
    padding-left: 18px;
    color: var(--ink-2);
    font-size: 13px;
    line-height: 1.6;
  }
  .snip {
    margin: 0;
    padding: 12px 14px;
    border-radius: 9px;
    background: var(--bg);
    border: 1px solid var(--line-soft);
    font: 12.5px/1.55 var(--mono);
    color: var(--ink-2);
  }
  .muted {
    color: var(--muted);
    font-size: 12.5px;
    margin: 0 0 10px;
  }
  .muted.small {
    font-size: 12px;
    color: var(--faint);
  }
  .pad {
    padding: 20px 22px;
    display: flex;
    gap: 8px;
    align-items: center;
  }
  code {
    font: 12px var(--mono);
    background: var(--panel-2);
    padding: 1px 5px;
    border-radius: 4px;
  }
  .f {
    display: grid;
    gap: 6px;
    margin-bottom: 14px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .args {
    display: grid;
    gap: 8px;
    margin-bottom: 14px;
  }
  .args label {
    display: grid;
    grid-template-columns: 140px 110px 1fr;
    gap: 10px;
    align-items: center;
    font-size: 13px;
  }
  .args small {
    color: var(--faint);
    font: 11.5px var(--mono);
  }
  .keep {
    display: flex;
    gap: 7px;
    align-items: center;
    font-size: 13px;
    color: var(--ink-2);
    margin-bottom: 4px;
  }
  .run {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: 1fr minmax(320px, 400px);
  }
  .code {
    overflow: auto;
    padding: 8px 0 24px;
    font: 13px/1.6 var(--mono);
    background: var(--bg);
  }
  .ln {
    display: flex;
    align-items: stretch;
    white-space: pre;
  }
  .ln.cur {
    background: color-mix(in srgb, var(--yellow) 16%, transparent);
    box-shadow: inset 3px 0 var(--yellow);
  }
  .gut {
    all: unset;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    width: 58px;
    padding-right: 12px;
    color: var(--faint);
    font-size: 11.5px;
    cursor: pointer;
    flex: none;
  }
  .gut:disabled {
    cursor: default;
  }
  .gut:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .gut .dot {
    width: 9px;
    height: 9px;
    border-radius: 50%;
    border: 1.5px solid transparent;
  }
  .ln:hover .gut:not(:disabled) .dot {
    border-color: color-mix(in srgb, var(--red) 60%, transparent);
  }
  .ln.bp .gut .dot {
    background: var(--red);
    border-color: var(--red);
  }
  .ln.cur .gut {
    color: var(--ink);
  }
  .src {
    color: var(--ink-2);
    padding-right: 16px;
  }
  .ln.cur .src {
    color: var(--ink);
  }
  .panel {
    border-left: 1px solid var(--line);
    background: var(--panel);
    overflow: auto;
    padding: 14px 16px 20px;
  }
  .panel section + section {
    margin-top: 18px;
  }
  h4 {
    margin: 0 0 8px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  h4 small {
    text-transform: none;
    letter-spacing: 0;
    font-weight: 400;
    color: var(--faint);
    margin-left: 6px;
  }
  table {
    border-collapse: collapse;
    width: 100%;
    font: 12px var(--mono);
  }
  .vars td {
    padding: 5px 6px;
    border-bottom: 1px solid var(--line-soft);
    vertical-align: top;
  }
  .vn {
    color: var(--ink);
    white-space: nowrap;
  }
  .vc {
    display: inline-grid;
    place-items: center;
    width: 15px;
    height: 15px;
    margin-right: 6px;
    border-radius: 4px;
    font: 600 9.5px var(--font);
    background: var(--panel-3);
    color: var(--muted);
  }
  .vc-A {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .vt {
    color: var(--faint);
    white-space: nowrap;
  }
  .vv {
    color: var(--teal);
    word-break: break-all;
    cursor: text;
  }
  .null {
    color: var(--faint);
    font-style: italic;
  }
  .stack {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    gap: 4px;
  }
  .stack li {
    display: grid;
    gap: 1px;
    padding: 6px 9px;
    border-radius: 7px;
    border: 1px solid var(--line-soft);
    font-size: 12.5px;
  }
  .stack li.top {
    border-color: color-mix(in srgb, var(--yellow) 50%, var(--line));
  }
  .stack small {
    color: var(--faint);
    font-size: 11.5px;
  }
  .errtext {
    color: var(--red);
    font-size: 12.5px;
    margin: 0 0 10px;
  }
  .res {
    max-height: 300px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 8px;
    margin-bottom: 12px;
  }
  .res th,
  .res td {
    padding: 5px 8px;
    border-bottom: 1px solid var(--line-soft);
    text-align: left;
    white-space: nowrap;
  }
  .res th {
    color: var(--muted);
    font-weight: 500;
    background: var(--panel-2);
  }
</style>
