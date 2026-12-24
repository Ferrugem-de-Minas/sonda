<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { rpc } from '../../api';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';
  import { runAll } from './create';
  import { dropPolicySql, POLICIES_SQL, policiesOf, STATE_SQL, switchSql, type Policy, type Switch } from '../../lib/sql/rowSecurity';

  let { connId, schema, table }: { connId: string; schema: string; table: string } = $props();
  const conn = $derived(connections.get(connId));
  const session = `rls-${Date.now()}`;
  let on = $state(false);
  let forced = $state(false);
  let policies = $state<Policy[] | null>(null);
  let error = $state<string | null>(null);
  let running = $state(false);
  let pending = $state<{ sql: string; what: string } | null>(null);

  async function ask(sql: string) {
    const rs = (await rpc('query', { id: connId, session, sql, mode: 'exact', limit: 1000 })).results[0];
    if (rs?.error) throw new Error(rs.error.message);
    return rs?.rows ?? [];
  }
  async function load() {
    error = null;
    try {
      await connections.ensureConnected(connId);
      const [state] = await ask(STATE_SQL(schema, table));
      on = state?.[0] === true;
      forced = state?.[1] === true;
      policies = policiesOf(await ask(POLICIES_SQL(schema, table)));
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      void rpc('closeSession', { id: connId, session }).catch(() => {});
    }
  }
  $effect(() => void load());

  const WHAT: Record<Switch, string> = {
    enable: tr('A tabela passa a mostrar só o que as políticas permitem. Sem nenhuma política, só o dono vê as linhas.', 'The table starts showing only what the policies allow. With no policy at all, only the owner sees the rows.'),
    disable: tr('As políticas ficam guardadas, mas todos com permissão na tabela passam a ver todas as linhas.', 'The policies are kept, but everyone with permission on the table starts seeing every row.'),
    force: tr('As políticas passam a valer também para o dono da tabela.', "The policies start to apply to the table's owner too."),
    no_force: tr('O dono da tabela volta a ver e mudar todas as linhas.', "The table's owner sees and changes every row again."),
  };
  const turn = (w: Switch) => (pending = { sql: switchSql(schema, table, w), what: WHAT[w] });

  async function run() {
    if (!pending || !conn) return;
    running = true;
    error = null;
    try {
      await runAll(conn, [pending.sql]);
      pending = null;
      await load();
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      running = false;
    }
  }
  function add() {
    const back = () => (ui.dialog = { kind: 'rowSecurity', connId, schema, table });
    ui.dialog = { kind: 'newObject', connId, schema, what: 'policy', values: { table, enable: !on }, done: back };
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !running && (ui.dialog = null)} />
<div class="modal-backdrop" role="presentation" onclick={() => !running && (ui.dialog = null)}></div>
<div class="modal" role="dialog" aria-modal="true" aria-labelledby="rlstitle" style:--w="640px">
  <h2 id="rlstitle">{tr('Segurança por linha', 'Row security')} · {table}</h2>
  {#if policies}
    <div class="switches">
      <label><input type="checkbox" checked={on} disabled={conn?.readOnly || running} onclick={(e) => { e.preventDefault(); turn(on ? 'disable' : 'enable'); }} /><span><b>{tr('Ligada', 'On')}</b><small>{tr('Cada papel só vê as linhas que as políticas permitem.', 'Each role only sees the rows the policies allow.')}</small></span></label>
      <label class:off={!on}><input type="checkbox" checked={forced} disabled={conn?.readOnly || running || !on} onclick={(e) => { e.preventDefault(); turn(forced ? 'no_force' : 'force'); }} /><span><b>{tr('Vale para o dono', 'Applies to the owner')}</b><small>{tr('Sem isto, o dono da tabela vê tudo.', "Without this, the table's owner sees everything.")}</small></span></label>
    </div>
    <div class="top"><h3>{tr('Políticas', 'Policies')} <span>{policies.length}</span></h3>{#if !conn?.readOnly}<button class="btn sm" onclick={add}><Icon name="plus" size={13} />{tr('Política', 'Policy')}</button>{/if}</div>
    <ul class="scroll-thin">
      {#each policies as p (p.name)}
        <li>
          <div class="hd"><b class="mono">{p.name}</b><span class="chip">{p.command}</span>{#if !p.permissive}<span class="chip warn">{tr('restritiva', 'restrictive')}</span>{/if}<span class="who">{p.roles === 'public' ? tr('todos', 'everyone') : p.roles}</span>
            {#if !conn?.readOnly}<button class="btn icon ghost sm danger" title={tr('Excluir', 'Delete')} aria-label={tr(`Excluir ${p.name}`, `Delete ${p.name}`)} onclick={() => (pending = { sql: dropPolicySql(schema, table, p.name), what: p.permissive ? tr('Quem dependia desta política deixa de ver as linhas que ela liberava.', 'Whoever relied on this policy stops seeing the rows it allowed.') : tr('A restrição deixa de valer.', 'The restriction stops applying.') })}><Icon name="trash" size={13} /></button>{/if}
          </div>
          {#if p.using}<p><small>{tr('vê e muda', 'sees and changes')}</small><code>{p.using}</code></p>{/if}
          {#if p.check}<p><small>{tr('pode gravar', 'may write')}</small><code>{p.check}</code></p>{/if}
        </li>
      {:else}
        <li class="none">{on ? tr('Nenhuma política: só o dono vê as linhas.', 'No policies: only the owner sees the rows.') : tr('Nenhuma política nesta tabela.', 'No policies in this table.')}</li>
      {/each}
    </ul>
  {:else if !error}
    <div class="wait"><span class="spin"></span></div>
  {/if}
  {#if pending}
    <div class="pending">
      <p>{pending.what}</p>
      <pre>{pending.sql};</pre>
      <div class="actions"><button class="btn ghost sm" onclick={() => (pending = null)} disabled={running}>{tr('Voltar', 'Back')}</button><button class="btn primary sm" onclick={run} disabled={running}>{tr('Rodar', 'Run')}</button></div>
    </div>
  {/if}
  {#if error}<p class="err" role="alert">{error}</p>{/if}
  <div class="actions"><button class="btn" onclick={() => (ui.dialog = null)} disabled={running}>{tr('Fechar', 'Close')}</button></div>
</div>

<style>
  h2 {
    margin: 0 0 14px;
    font: 600 18px var(--display);
  }
  h3 {
    margin: 0;
    font: 600 13px var(--font);
  }
  h3 span,
  .who,
  small {
    color: var(--muted);
    font-weight: 400;
    font-size: 12px;
  }
  .switches {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .switches label {
    display: flex;
    gap: 9px;
    padding: 11px 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--panel-2);
    font-size: 13px;
    cursor: pointer;
  }
  .switches label.off {
    opacity: 0.55;
  }
  .switches small {
    display: block;
    margin-top: 2px;
  }
  .top {
    display: flex;
    justify-content: space-between;
    align-items: center;
    margin: 18px 0 8px;
  }
  ul {
    max-height: 260px;
    overflow: auto;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    padding: 9px 0;
    border-top: 1px solid var(--line);
    font-size: 13px;
  }
  li.none {
    color: var(--muted);
  }
  .hd {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .hd .who {
    flex: 1;
  }
  .chip {
    padding: 1px 6px;
    border-radius: 5px;
    background: var(--panel-3);
    font: 11px var(--mono);
  }
  .chip.warn {
    color: var(--yellow);
  }
  li p {
    display: flex;
    gap: 8px;
    margin: 5px 0 0;
  }
  li p small {
    flex: none;
    width: 92px;
  }
  code,
  pre {
    font: 12px/1.5 var(--mono);
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  .pending {
    margin-top: 12px;
    padding: 12px;
    border-radius: 9px;
    background: var(--bg);
    font-size: 13px;
  }
  .pending p,
  .pending pre {
    margin: 0 0 8px;
  }
  .wait {
    display: grid;
    place-items: center;
    height: 120px;
  }
  .err {
    color: var(--red);
    font-size: 13px;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 14px;
  }
  .pending .actions {
    margin-top: 0;
  }
</style>
