<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { connections } from '../../state/connections.svelte';
  import type { SessionsTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { rpc } from '../../api';
  import { traits } from '../../lib/traits';
  import type { UserList } from '../../api/generated/UserList';
  import type { DbUser } from '../../api/generated/DbUser';
  import type { Privilege } from '../../api/generated/Privilege';
  import Icon from '../../components/Icon.svelte';
  import AccountDetail from './AccountDetail.svelte';
  import AccountForm from './AccountForm.svelte';
  import { drop, keyOf, stepOf, type AccountForm as Form, type AccountStep } from './accountSteps';
  import Avatar from './Avatar.svelte';

  let { tab }: { tab: SessionsTab } = $props();

  const conn = $derived(connections.get(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const readOnly = $derived(!!conn?.readOnly);

  let list = $state<UserList | null>(null);
  let error = $state<string | null>(null);
  let filter = $state('');
  let selected = $state<string | null>(null);
  let privs = $state<Privilege[] | null>(null);
  let privError = $state<string | null>(null);
  let privLoading = $state(false);

  const current = $derived(list?.users.find((u) => keyOf(u) === selected) ?? null);

  // Opened from an account in the tree.
  $effect(() => {
    const p = tab.pick;
    if (!p || !list) return;
    if (list.users.some((u) => keyOf(u) === p)) {
      selected = p;
      filter = '';
    }
    tab.pick = null;
  });

  async function load() {
    error = null;
    try {
      await connections.ensureConnected(tab.connId);
      list = await rpc('users', { id: tab.connId });
      if (!list.users.some((u) => keyOf(u) === selected)) {
        const first = list.users.find((u) => u.current) ?? list.users[0];
        selected = first ? keyOf(first) : null;
      }
    } catch (e) {
      error = String((e as Error).message ?? e);
    }
  }
  async function loadPrivs(u: DbUser | null) {
    privs = null;
    privError = null;
    if (!u) return;
    privLoading = true;
    try {
      const r = await rpc('userPrivileges', { id: tab.connId, name: u.name, host: u.host });
      if (current && keyOf(current) === keyOf(u)) privs = r;
    } catch (e) {
      privError = String((e as Error).message ?? e);
    } finally {
      privLoading = false;
    }
  }
  $effect(() => {
    if (!list && !error) void load();
  });
  $effect(() => {
    void loadPrivs(current);
  });

  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return (list?.users ?? []).filter((u) => !q || keyOf(u).toLowerCase().includes(q) || u.memberOf.some((m) => m.toLowerCase().includes(q)));
  });
  const accounts = $derived(shown.filter((u) => u.canLogin));
  const roles = $derived(shown.filter((u) => !u.canLogin));
  const roleNames = $derived((list?.users ?? []).filter((u) => !u.canLogin).map(keyOf));

  // ------------------------------------------------------------ changes

  /** Shows the statements first, then runs them on "Executar". */
  async function apply({ change, title, body, done }: AccountStep, after?: () => void) {
    try {
      const plan = await rpc('changeUser', { id: tab.connId, change, dryRun: true });
      ui.confirm({
        title,
        body,
        sql: plan.statements.join(';\n') + ';',
        buttons: [
          {
            label: readOnly ? tr('Conexão somente leitura', 'Read-only connection') : tr('Executar', 'Run'),
            tone: change.action === 'drop' || (change.action === 'grant' && change.revoke) ? 'danger' : 'primary',
            action: async () => {
              if (readOnly) return;
              try {
                await rpc('changeUser', { id: tab.connId, change, dryRun: false });
                ui.notify(done, 'ok');
                form = null;
                after?.();
                await load();
                await loadPrivs(current);
              } catch (e) {
                ui.notify(String((e as Error).message ?? e), 'error');
              }
            },
          },
        ],
      });
    } catch (e) {
      formError = String((e as Error).message ?? e);
    }
  }

  let form = $state<Form | null>(null);
  let formError = $state<string | null>(null);

  function open(f: Form) {
    formError = null;
    form = f;
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    formError = null;
    if (!form) return;
    try {
      const step = stepOf(form, current, dialect);
      const made = step?.change.action === 'create' ? keyOf(step.change) : null;
      if (step) void apply(step, () => made && (selected = made));
    } catch (x) {
      formError = (x as Error).message;
    }
  }
</script>

<div class="users">
  {#if traits(dialect).file}
    <div class="empty"><p>{tr('O SQLite não tem usuários: quem pode abrir o arquivo pode tudo.', 'SQLite has no users: whoever can open the file can do everything.')}</p></div>
  {:else if error}
    <div class="empty err"><Icon name="warn" size={16} /><p>{error}</p></div>
  {:else if !list}
    <div class="empty"><span class="spin"></span></div>
  {:else}
    <aside>
      <div class="tools">
        <input class="input" placeholder={tr('Procurar conta ou papel…', 'Search account or role…')} bind:value={filter} aria-label={tr('Procurar contas', 'Search accounts')} />
        {#if !readOnly}
          <button class="btn primary icon" title={tr('Nova conta ou papel', 'New account or role')} aria-label={tr('Nova conta ou papel', 'New account or role')} onclick={() => open({ kind: 'create', name: '', host: '%', password: '', login: true, options: [] })}><Icon name="plus" size={15} /></button>
        {/if}
      </div>
      {#if list.note}<p class="note"><Icon name="info" size={13} />{list.note}</p>{/if}
      <div class="list scroll-thin">
        {#each [[tr('Contas', 'Accounts'), accounts], [tr('Papéis', 'Roles'), roles]] as [label, items] (label)}
          {#if (items as DbUser[]).length}
            <h4>{label} <span>{(items as DbUser[]).length}</span></h4>
            {#each items as DbUser[] as u (keyOf(u))}
              <button class="u" class:on={keyOf(u) === selected} onclick={() => (selected = keyOf(u))}>
                <Avatar {u} />
                <span class="nm">
                  <b>{u.name}</b>{#if u.host}<span class="host">@{u.host}</span>{/if}
                  <small>
                    {#if u.current}<em>{tr('você', 'you')}</em>{/if}
                    {#if u.superuser}{tr('superusuário', 'superuser')}{:else if u.memberOf.length}{tr('em', 'in')} {u.memberOf.join(', ')}{:else if !u.canLogin}{tr('papel', 'role')}{:else}{tr('conta', 'account')}{/if}
                  </small>
                </span>
              </button>
            {/each}
          {/if}
        {/each}
        {#if shown.length === 0}<p class="none">{tr('Ninguém com esse nome.', 'Nobody with that name.')}</p>{/if}
      </div>
    </aside>

    <section class="detail scroll-thin">
      {#if current}
        <AccountDetail u={current} {dialect} {privs} error={privError} loading={privLoading} canChange={!readOnly && !list.limited} canJoin={roleNames.some((r) => r !== selected && !current.memberOf.includes(r))} onOpen={open} onStep={apply} onDrop={() => apply(drop(current, dialect), () => (selected = null))} />
      {:else}
        <div class="empty"><p>{tr('Escolha uma conta à esquerda.', 'Choose an account on the left.')}</p></div>
      {/if}
    </section>
  {/if}
</div>

{#if form}
  <AccountForm bind:form connId={tab.connId} schema={tab.schema} {current} roles={roleNames} error={formError} onSubmit={submit} />
{/if}

<style>
  .users {
    display: grid;
    grid-template-columns: 290px 1fr;
    min-height: 0;
    height: 100%;
  }
  aside {
    border-right: 1px solid var(--line);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .tools {
    display: flex;
    gap: 6px;
    padding: 12px 12px 8px;
  }
  .tools .input {
    flex: 1;
    min-width: 0;
  }
  .note {
    display: flex;
    gap: 6px;
    margin: 0 12px 8px;
    padding: 8px 10px;
    border-radius: 7px;
    background: color-mix(in srgb, var(--yellow) 10%, transparent);
    color: var(--ink-2);
    font-size: 12px;
    line-height: 1.4;
  }
  .note :global(svg) {
    flex: none;
    margin-top: 2px;
    color: var(--yellow);
  }
  .list {
    flex: 1;
    overflow: auto;
    padding: 0 6px 12px;
  }
  h4 {
    margin: 12px 8px 6px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--muted);
    font-weight: 600;
  }
  h4 span {
    font-weight: 400;
    margin-left: 4px;
  }
  .u {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px 8px;
    border: 0;
    border-radius: 7px;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .u:hover {
    background: var(--row-hover);
  }
  .u:active {
    background: var(--panel-3);
  }
  .u.on {
    background: var(--accent-soft);
  }
  .u:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .nm {
    display: flex;
    flex-direction: column;
    min-width: 0;
    font-size: 13px;
  }
  .nm b {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .host {
    color: var(--muted);
    font-weight: 400;
    font-size: 0.92em;
  }
  .nm small {
    color: var(--muted);
    font-size: 11.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .nm em {
    font-style: normal;
    color: var(--accent);
    margin-right: 5px;
  }
  .none {
    color: var(--muted);
    font-size: 12.5px;
  }
  .none {
    padding: 10px;
  }
  .detail {
    overflow: auto;
    padding: 20px 24px;
    min-width: 0;
  }
  .err {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--red);
    font-size: 12.5px;
  }
  .empty {
    grid-column: 1 / -1;
    display: grid;
    place-items: center;
    color: var(--muted);
    min-height: 240px;
  }
  .detail .empty {
    grid-column: auto;
  }
  .empty.err {
    display: flex;
    gap: 8px;
    justify-content: center;
    align-items: center;
    color: var(--red);
  }
</style>
