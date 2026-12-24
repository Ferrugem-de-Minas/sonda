<script lang="ts">
  /** Creates an account, changes its password or gives it a permission or a role. */
  import { tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { grantScopes, privilegesOf } from '../../lib/sql/accounts';
  import { traits } from '../../lib/traits';
  import type { DbUser } from '../../api/generated/DbUser';
  import Icon from '../../components/Icon.svelte';
  import { keyOf, READ, WRITE, type AccountForm } from './accountSteps';

  let { form = $bindable(), connId, schema, current, roles, error, onSubmit }: { form: AccountForm | null; connId: string; schema: string | null; current: DbUser | null; roles: string[]; error: string | null; onSubmit: (e: SubmitEvent) => void } = $props();

  const conn = $derived(connections.get(connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const hasHost = $derived(traits(dialect).accountHost);
  const close = () => (form = null);

  const SCOPES = $derived(grantScopes(dialect, conn?.jdbc?.driver));

  const schemaNames = $derived((catalog.schemas[connId] ?? []).map((s) => s.name));
  const tableNames = $derived.by(() => {
    const out: string[] = [];
    for (const [k, v] of Object.entries(catalog.objects)) {
      if (!k.startsWith(connId + '|') || !Array.isArray(v)) continue;
      const at = k.slice(connId.length + 1);
      for (const o of v) if (['table', 'view', 'matview', 'partitioned', 'foreign'].includes(o.kind)) out.push(`${at}.${o.name}`);
    }
    return out.slice(0, 500);
  });
  function defaultObject(scope: string) {
    if (scope === 'server') return '';
    if (scope === 'database' && !traits(dialect).schemaIsDatabase) return connections.servers[connId]?.database ?? '';
    if (scope === 'table') return '';
    return schema ?? schemaNames.find((s) => s === connections.servers[connId]?.database) ?? schemaNames[0] ?? '';
  }
</script>

{#if form}
  <div class="modal-backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && close()} onkeydown={(e) => e.key === 'Escape' && close()}>
    <form class="modal" style:--w="460px" onsubmit={onSubmit}>
      {#if form.kind === 'create'}
      {@const f = form}
        <h3>{tr('Nova conta ou papel', 'New account or role')}</h3>
        <div class="seg" role="radiogroup" aria-label={tr('Tipo', 'Type')}>
          <button type="button" role="radio" aria-checked={f.login} class:on={f.login} onclick={() => (f.login = true)}><Icon name="user" size={14} />{tr('Conta que entra', 'Account that logs in')}</button>
          <button type="button" role="radio" aria-checked={!f.login} class:on={!f.login} onclick={() => (f.login = false)}><Icon name="users" size={14} />{tr('Papel', 'Role')}</button>
        </div>
        <div class="row2">
          <label class="f">{tr('Nome', 'Name')}<input class="input" bind:value={f.name} required autocomplete="off" spellcheck="false" /></label>
          {#if hasHost}<label class="f host">{tr('De onde entra', 'Where it logs in from')}<input class="input mono" bind:value={f.host} placeholder="%" spellcheck="false" /></label>{/if}
        </div>
        {#if hasHost}<p class="hint">{tr('% aceita de qualquer lugar; localhost só da própria máquina do servidor.', '% accepts any place; localhost only the server machine itself.')}</p>{/if}
        {#if f.login}
          <label class="f">{tr('Senha', 'Password')}<input class="input" type="password" bind:value={f.password} autocomplete="new-password" /></label>
        {/if}
        {#if traits(dialect).accountOptions}
          <div class="opts">
            {#each [['CREATEDB', tr('Pode criar bancos', 'Can create databases')], ['CREATEROLE', tr('Pode criar contas', 'Can create accounts')], ['REPLICATION', tr('Replicação', 'Replication')], ['BYPASSRLS', tr('Ignora segurança por linha', 'Bypasses row-level security')]] as [k, l] (k)}
              <label class="ck"><input type="checkbox" checked={f.options.includes(k)} onchange={(e) => (f.options = e.currentTarget.checked ? [...f.options, k] : f.options.filter((x) => x !== k))} />{l}</label>
            {/each}
          </div>
        {/if}
      {:else if form.kind === 'password'}
        <h3>{tr('Trocar a senha de', 'Change the password of')} {current ? keyOf(current) : ''}</h3>
        <label class="f">{tr('Senha nova', 'New password')}<input class="input" type="password" bind:value={form.password} required autocomplete="new-password" /></label>
        <label class="f">{tr('De novo', 'Again')}<input class="input" type="password" bind:value={form.again} required autocomplete="new-password" /></label>
      {:else if form.kind === 'grant'}
        {@const f = form}
        <h3>{tr('Dar permissão a', 'Grant permission to')} {current ? keyOf(current) : ''}</h3>
        <label class="f">
          {tr('Onde vale', 'Where it applies')}
          <select class="input" bind:value={f.scope} onchange={() => { f.object = defaultObject(f.scope); f.privileges = f.privileges.filter((x) => privilegesOf(dialect, f.scope).includes(x)); if (!f.privileges.length) f.privileges = [privilegesOf(dialect, f.scope)[0]]; }}>
            {#each SCOPES as [k, l] (k)}<option value={k}>{l}</option>{/each}
          </select>
        </label>
        {#if f.scope !== 'server'}
          <label class="f">
            {f.scope === 'table' ? tr('Tabela (esquema.tabela)', 'Table (schema.table)') : f.scope === 'database' ? tr('Banco', 'Database') : tr('Esquema', 'Schema')}
            <input class="input mono" bind:value={f.object} list="admin-objects" spellcheck="false" autocomplete="off" placeholder={f.scope === 'table' ? 'loja.pedidos' : ''} />
            <datalist id="admin-objects">
              {#each f.scope === 'table' ? tableNames : schemaNames as o (o)}<option value={o}></option>{/each}
            </datalist>
          </label>
        {/if}
        <div class="f">
          <span class="lab">
            {tr('O que pode fazer', 'What it can do')}
            <span class="quick">
              <button type="button" class="link" onclick={() => (f.privileges = privilegesOf(dialect, f.scope).filter((x) => READ.includes(x)))}>{tr('só ler', 'read only')}</button>
              <button type="button" class="link" onclick={() => (f.privileges = privilegesOf(dialect, f.scope).filter((x) => WRITE.includes(x) || READ.includes(x)))}>{tr('ler e escrever', 'read and write')}</button>
              <button type="button" class="link" onclick={() => (f.privileges = [...privilegesOf(dialect, f.scope)])}>{tr('tudo', 'everything')}</button>
            </span>
          </span>
          <div class="privs">
            {#each privilegesOf(dialect, f.scope) as x (x)}
              <label class="pk" class:on={f.privileges.includes(x)}>
                <input type="checkbox" checked={f.privileges.includes(x)} onchange={(e) => (f.privileges = e.currentTarget.checked ? [...f.privileges, x] : f.privileges.filter((y) => y !== x))} />{x}
              </label>
            {/each}
          </div>
        </div>
        <label class="ck"><input type="checkbox" bind:checked={f.grantable} />{tr('Também pode repassar a outras contas', 'Can also pass it on to other accounts')}</label>
      {:else if form.kind === 'role'}
        {@const f = form}
        <h3>{tr('Colocar', 'Add')} {current ? keyOf(current) : ''} {tr('em um papel', 'to a role')}</h3>
        <label class="f">
          {tr('Papel', 'Role')}
          <select class="input" bind:value={f.role}>
            <option value="" disabled>{tr('Escolha…', 'Choose…')}</option>
            {#each roles.filter((r) => current && r !== keyOf(current) && !current.memberOf.includes(r)) as r (r)}<option value={r}>{r}</option>{/each}
          </select>
        </label>
      {/if}
      {#if error}<p class="ferr"><Icon name="warn" size={14} />{error}</p>{/if}
      <div class="mact">
        <button type="button" class="btn ghost" onclick={close}>{tr('Cancelar', 'Cancel')}</button>
        <button type="submit" class="btn primary">{tr('Ver o SQL', 'See the SQL')}</button>
      </div>
    </form>
  </div>
{/if}

<style>
  .host {
    color: var(--muted);
    font-weight: 400;
    font-size: 0.92em;
  }
  .ferr {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--red);
    font-size: 12.5px;
  }
  /* The form */
  .modal h3 {
    margin: 0 0 14px;
    font: 600 15px var(--display);
  }
  .f {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12.5px;
    color: var(--muted);
    margin-bottom: 12px;
    flex: 1;
  }
  .f .input {
    color: var(--ink);
  }
  .row2 {
    display: flex;
    gap: 10px;
  }
  .f.host {
    flex: 0 0 140px;
  }
  .hint {
    margin: -6px 0 12px;
    font-size: 11.5px;
    color: var(--faint);
  }
  .seg {
    display: flex;
    gap: 4px;
    padding: 3px;
    background: var(--panel-2);
    border-radius: 8px;
    margin-bottom: 14px;
  }
  .seg button {
    flex: 1;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 7px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--panel);
    color: var(--ink);
    box-shadow: var(--shadow);
  }
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .opts {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px 12px;
    margin-bottom: 8px;
  }
  .ck {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 13px;
    cursor: pointer;
  }
  .lab {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
  }
  .quick {
    display: flex;
    gap: 10px;
  }
  .link {
    border: 0;
    background: none;
    padding: 0;
    color: var(--accent);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .link:hover {
    text-decoration: underline;
  }
  .privs {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
  }
  .pk {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 4px 9px 4px 7px;
    border-radius: 6px;
    border: 1px solid var(--line);
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--ink-2);
    cursor: pointer;
    transition:
      background 0.12s,
      border-color 0.12s;
  }
  .pk:hover {
    border-color: var(--accent);
  }
  .pk.on {
    background: var(--accent-soft);
    border-color: color-mix(in srgb, var(--accent) 50%, var(--line));
    color: var(--ink);
  }
  .pk:has(input:focus-visible) {
    outline: 2px solid var(--accent);
  }
  .mact {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
