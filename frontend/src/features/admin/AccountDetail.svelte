<script lang="ts">
  /** An account: what it is, its roles and what it may do. */
  import { tr } from '../../lib/i18n';
  import { traits } from '../../lib/traits';
  import type { DbUser } from '../../api/generated/DbUser';
  import type { Privilege } from '../../api/generated/Privilege';
  import Icon from '../../components/Icon.svelte';
  import type { Dialect } from '../../api/types';
  import Avatar from './Avatar.svelte';
  import { keyOf, leave, READ, revoke, type AccountForm, type AccountStep } from './accountSteps';

  let { u, dialect, privs, error, loading, canChange, canJoin, onOpen, onStep, onDrop }: { u: DbUser; dialect: Dialect; privs: Privilege[] | null; error: string | null; loading: boolean; canChange: boolean; canJoin: boolean; onOpen: (form: AccountForm) => void; onStep: (step: AccountStep) => void; onDrop: () => void } = $props();

  const SCOPE: Record<string, string> = {
    server: tr('Servidor inteiro', 'Entire server'),
    database: tr('Banco', 'Database'),
    schema: tr('Esquema', 'Schema'),
    table: tr('Tabela', 'Table'),
    owner: tr('Dono de', 'Owner of'),
    role: tr('Papel', 'Role'),
  };
  const ORDER = ['server', 'database', 'schema', 'table'];
  const grouped = $derived.by(() => {
    const g: { scope: string; items: Privilege[] }[] = [];
    for (const s of ORDER) {
      const items = (privs ?? []).filter((p) => p.scope === s);
      if (items.length) g.push({ scope: s, items });
    }
    return g;
  });
  const owned = $derived((privs ?? []).filter((p) => p.scope === 'owner'));
</script>

<header>
  <Avatar {u} big />
  <div class="hd">
    <h3>{u.name}{#if u.host}<span class="host">@{u.host}</span>{/if}</h3>
    <div class="chips">
      <span class="chip">{u.canLogin ? tr('pode entrar', 'can log in') : tr('papel, não entra', "role, can't log in")}</span>
      {#if u.superuser}<span class="chip su">{tr('superusuário: pode tudo', 'superuser: can do everything')}</span>{/if}
      {#if u.current}<span class="chip me">{tr('conta desta conexão', "this connection's account")}</span>{/if}
      {#each u.flags as f (f)}<span class="chip">{f}</span>{/each}
    </div>
    {#if u.comment}<p class="comment">{u.comment}</p>{/if}
  </div>
  {#if canChange}
    <div class="hacts">
      {#if u.canLogin}<button class="btn" onclick={() => onOpen({ kind: 'password', password: '', again: '' })}><Icon name="key" size={14} />{tr('Trocar senha', 'Change password')}</button>{/if}
      <button class="btn" onclick={() => onOpen({ kind: 'grant', scope: 'table', object: '', privileges: ['SELECT'], grantable: false })}><Icon name="plus" size={14} />{tr('Dar permissão', 'Grant permission')}</button>
      <button class="btn icon ghost danger" title={tr('Apagar', 'Delete')} aria-label={tr(`Apagar ${keyOf(u)}`, `Delete ${keyOf(u)}`)} onclick={onDrop}><Icon name="trash" size={15} /></button>
    </div>
  {/if}
</header>

<div class="block">
  <h5>{tr('Papéis', 'Roles')}</h5>
  <div class="chips">
    {#each u.memberOf as r (r)}
      <span class="chip role">
        {r}
        {#if canChange}<button class="x" aria-label={tr(`Tirar do papel ${r}`, `Remove from the role ${r}`)} title={tr('Tirar do papel', 'Remove from the role')} onclick={() => onStep(leave(r, u))}><Icon name="close" size={11} /></button>{/if}
      </span>
    {:else}
      <span class="muted">{tr('Não está em nenhum papel.', 'Not in any role.')}</span>
    {/each}
    {#if canChange && canJoin}
      <button class="btn sm ghost" onclick={() => onOpen({ kind: 'role', role: '' })}><Icon name="plus" size={12} />{tr('Colocar em papel', 'Add to role')}</button>
    {/if}
  </div>
</div>

<div class="block">
  <h5>{tr('Permissões', 'Permissions')} {#if loading}<span class="spin sm"></span>{/if}</h5>
  {#if error}
    <p class="err"><Icon name="warn" size={14} />{error}</p>
  {:else if privs && grouped.length === 0}
    <p class="muted">{u.superuser ? tr('Como superusuário, não precisa de permissões: pode tudo.', 'As a superuser, it needs no permissions: it can do everything.') : tr('Nenhuma permissão dada diretamente a esta conta.', 'No permissions granted directly to this account.')}{#if u.memberOf.length} {tr('O que vem dos papéis aparece no papel.', 'What comes from roles appears on the role.')}{/if}</p>
  {:else}
    {#each grouped as g (g.scope)}
      <div class="scope">
        <span class="sl">{SCOPE[g.scope] ?? g.scope}</span>
        <ul>
          {#each g.items as p, i (p.object + i)}
            <li>
              <span class="obj mono">{p.object || tr('tudo', 'everything')}</span>
              <span class="pv">
                {#each p.privileges as x (x)}<span class="pchip" class:w={!READ.includes(x)}>{x}</span>{/each}
                {#if p.grantable}<span class="grant" title={tr('Pode repassar a outras contas', 'Can pass it on to other accounts')}>{tr('pode repassar', 'can pass it on')}</span>{/if}
              </span>
              {#if canChange && !(p.privileges.length === 1 && p.privileges[0] === 'USAGE' && traits(dialect).accountHost)}
                <button class="btn icon ghost sm danger" title={tr('Tirar', 'Remove')} aria-label={tr(`Tirar permissões em ${p.object || 'tudo'}`, `Remove permissions on ${p.object || 'everything'}`)} onclick={() => onStep(revoke(p, u, dialect))}><Icon name="close" size={13} /></button>
              {/if}
            </li>
          {/each}
        </ul>
      </div>
    {/each}
  {/if}
  {#if owned.length}
    <div class="scope">
      <span class="sl">{tr('Dono de', 'Owner of')}</span>
      <p class="owned mono">{owned.map((o) => o.object).join(', ')}</p>
    </div>
  {/if}
</div>

<style>
  .host {
    color: var(--muted);
    font-weight: 400;
    font-size: 0.92em;
  }
  .muted {
    color: var(--muted);
    font-size: 12.5px;
  }
  header {
    display: flex;
    gap: 14px;
    align-items: flex-start;
    padding-bottom: 16px;
    border-bottom: 1px solid var(--line);
  }
  .hd {
    flex: 1;
    min-width: 0;
  }
  header h3 {
    margin: 2px 0 8px;
    font: 600 18px var(--display);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    padding: 2px 9px;
    border-radius: 99px;
    background: var(--panel-2);
    border: 1px solid var(--line);
    color: var(--ink-2);
  }
  .chip.su {
    border-color: color-mix(in srgb, var(--yellow) 50%, var(--line));
    color: var(--yellow);
  }
  .chip.me {
    color: var(--accent);
    border-color: color-mix(in srgb, var(--accent) 40%, var(--line));
  }
  .chip.role {
    background: var(--accent-soft);
    border-color: transparent;
    color: var(--ink);
  }
  .x {
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    margin-right: -4px;
    border: 0;
    border-radius: 50%;
    background: none;
    color: var(--muted);
    cursor: pointer;
  }
  .x:hover {
    background: color-mix(in srgb, var(--red) 18%, transparent);
    color: var(--red);
  }
  .comment {
    margin: 8px 0 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .hacts {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    justify-content: flex-end;
  }
  .block {
    padding: 16px 0 4px;
  }
  h5 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0 0 10px;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  .scope {
    display: grid;
    grid-template-columns: 120px 1fr;
    gap: 12px;
    padding: 10px 0;
    border-top: 1px solid var(--line-soft);
  }
  .sl {
    font-size: 12.5px;
    color: var(--muted);
    padding-top: 4px;
  }
  .scope ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .scope li {
    display: grid;
    grid-template-columns: minmax(140px, 220px) 1fr auto;
    gap: 12px;
    align-items: start;
    padding: 3px 0;
  }
  .obj {
    font-size: 12.5px;
    padding-top: 3px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pv {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .pchip {
    font-size: 11.5px;
    font-family: var(--mono);
    padding: 2px 7px;
    border-radius: 5px;
    background: color-mix(in srgb, var(--teal) 14%, transparent);
    color: var(--ink);
  }
  .pchip.w {
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }
  .grant {
    font-size: 11.5px;
    color: var(--yellow);
    padding: 2px 4px;
  }
  .owned {
    margin: 3px 0 0;
    font-size: 12.5px;
    color: var(--ink-2);
    line-height: 1.6;
  }
  .err {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--red);
    font-size: 12.5px;
  }
  .btn.danger:hover:not(:disabled) {
    color: var(--red);
  }
</style>
