<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { app, type SessionsTab } from '../../state/app.svelte';
  import { rpc } from '../../api';
  import { overJdbc } from '../../lib/dialects.svelte';
  import type { UserList } from '../../api/generated/UserList';
  import type { DbUser } from '../../api/generated/DbUser';
  import type { Privilege } from '../../api/generated/Privilege';
  import type { UserChange } from '../../api/generated/UserChange';
  import Icon from '../../components/Icon.svelte';

  let { tab }: { tab: SessionsTab } = $props();

  const conn = $derived(app.conn(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const readOnly = $derived(!!conn?.readOnly);
  const hasHost = $derived(dialect === 'mysql');

  let list = $state<UserList | null>(null);
  let error = $state<string | null>(null);
  let filter = $state('');
  let selected = $state<string | null>(null);
  let privs = $state<Privilege[] | null>(null);
  let privError = $state<string | null>(null);
  let privLoading = $state(false);

  const keyOf = (u: DbUser) => (u.host ? `${u.name}@${u.host}` : u.name);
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
      await app.ensureConnected(tab.connId);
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

  // ------------------------------------------------------------ changes

  /** Shows the statements first, then runs them on "Executar". */
  async function apply(change: UserChange, title: string, body: string, done: string, after?: () => void) {
    try {
      const plan = await rpc('changeUser', { id: tab.connId, change, dryRun: true });
      app.confirm({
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
                app.notify(done, 'ok');
                form = null;
                after?.();
                await load();
                await loadPrivs(current);
              } catch (e) {
                app.notify(String((e as Error).message ?? e), 'error');
              }
            },
          },
        ],
      });
    } catch (e) {
      formError = String((e as Error).message ?? e);
    }
  }

  type Form =
    | { kind: 'create'; name: string; host: string; password: string; login: boolean; options: string[] }
    | { kind: 'password'; password: string; again: string }
    | { kind: 'grant'; scope: string; object: string; privileges: string[]; grantable: boolean }
    | { kind: 'role'; role: string };
  let form = $state<Form | null>(null);
  let formError = $state<string | null>(null);

  function open(f: Form) {
    formError = null;
    form = f;
  }

  // Kept equal to `schema_grants` in application/accounts.rs.
  const NO_SCHEMA_GRANTS = ['oracle', 'hsqldb', 'firebird'];
  const SCOPES = $derived(
    dialect === 'postgres'
      ? [
          ['table', tr('Uma tabela ou view', 'A table or view')],
          ['schema_tables', tr('Todas as tabelas de um esquema', 'All tables in a schema')],
          ['schema_sequences', tr('Todas as sequências de um esquema', 'All sequences in a schema')],
          ['schema', tr('O esquema (entrar e criar nele)', 'The schema (enter it and create in it)')],
          ['database', tr('O banco (conectar, criar esquemas)', 'The database (connect, create schemas)')],
        ]
      : overJdbc(dialect)
        ? [
            ['table', tr('Uma tabela ou view', 'A table or view')],
            ...(NO_SCHEMA_GRANTS.includes(conn?.jdbc?.driver ?? '') ? [] : [['schema', tr('Um esquema', 'A schema')]]),
            ...(dialect === 'oracle' ? [['server', tr('O banco inteiro (criar tabelas, sessões…)', 'The entire database (create tables, sessions…)')]] : dialect === 'sqlserver' ? [['database', tr('O banco aberto', 'The open database')]] : []),
          ]
        : [
          ['table', tr('Uma tabela', 'A table')],
          ['database', tr('Um banco inteiro', 'An entire database')],
          ['server', tr('O servidor inteiro', 'The entire server')],
        ],
  );
  function choices(scope: string): string[] {
    if (dialect === 'postgres') {
      if (scope === 'database') return ['CONNECT', 'CREATE', 'TEMPORARY'];
      if (scope === 'schema') return ['USAGE', 'CREATE'];
      if (scope === 'schema_sequences') return ['USAGE', 'SELECT', 'UPDATE'];
      return ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'];
    }
    if (dialect === 'mysql') {
      const base = ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'CREATE', 'DROP', 'ALTER', 'INDEX', 'REFERENCES', 'TRIGGER', 'SHOW VIEW', 'CREATE VIEW'];
      return scope === 'table' ? base : [...base, 'EXECUTE', 'CREATE ROUTINE', 'ALTER ROUTINE', 'LOCK TABLES', 'CREATE TEMPORARY TABLES', 'EVENT'];
    }
    if (scope === 'server' && dialect === 'oracle') return ['CREATE SESSION', 'CREATE TABLE', 'CREATE VIEW', 'CREATE SEQUENCE', 'CREATE PROCEDURE', 'CREATE TRIGGER', 'CREATE SYNONYM', 'UNLIMITED TABLESPACE', 'SELECT ANY TABLE', 'SELECT ANY DICTIONARY'];
    if (dialect === 'sqlserver') return scope === 'database' ? ['CONNECT', 'SELECT', 'INSERT', 'UPDATE', 'DELETE', 'EXECUTE', 'CREATE TABLE', 'CREATE VIEW', 'CREATE PROCEDURE', 'VIEW DEFINITION', 'SHOWPLAN'] : ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'EXECUTE', 'ALTER', 'CONTROL', 'VIEW DEFINITION'];
    if (dialect === 'oracle') return ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'ALTER', 'INDEX', 'REFERENCES', 'EXECUTE'];
    if (overJdbc(dialect)) return ['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
    return ['SELECT', 'INSERT', 'ALTER', 'CREATE', 'DROP', 'TRUNCATE', 'OPTIMIZE', 'SHOW'];
  }
  const READ = ['SELECT', 'USAGE', 'CONNECT', 'SHOW VIEW', 'SHOW'];
  const WRITE = ['SELECT', 'INSERT', 'UPDATE', 'DELETE'];

  const schemaNames = $derived((app.schemas[tab.connId] ?? []).map((s) => s.name));
  const tableNames = $derived.by(() => {
    const out: string[] = [];
    for (const [k, v] of Object.entries(app.objects)) {
      if (!k.startsWith(tab.connId + '|') || !Array.isArray(v)) continue;
      const schema = k.slice(tab.connId.length + 1);
      for (const o of v) if (['table', 'view', 'matview', 'partitioned', 'foreign'].includes(o.kind)) out.push(`${schema}.${o.name}`);
    }
    return out.slice(0, 500);
  });
  function defaultObject(scope: string) {
    if (scope === 'server') return '';
    if (scope === 'database' && (dialect === 'postgres' || dialect === 'sqlserver')) return app.servers[tab.connId]?.database ?? '';
    if (scope === 'table') return '';
    return tab.schema ?? schemaNames.find((s) => s === app.servers[tab.connId]?.database) ?? schemaNames[0] ?? '';
  }

  function submit(e: SubmitEvent) {
    e.preventDefault();
    formError = null;
    const f = form;
    if (!f) return;
    const u = current;
    if (f.kind === 'create') {
      const host = hasHost ? f.host.trim() || '%' : null;
      const who = hasHost ? `${f.name}@${host}` : f.name;
      void apply(
        { action: 'create', name: f.name.trim(), host, password: f.password || null, login: f.login, options: f.options },
        f.login ? tr(`Criar a conta ${who}?`, `Create the account ${who}?`) : tr(`Criar o papel ${who}?`, `Create the role ${who}?`),
        f.login
          ? tr(`${f.password ? 'A senha vai no comando, mas aparece escondida aqui e no histórico.' : 'Sem senha: confira se o servidor aceita entrar assim.'} Depois dê as permissões que ela precisa.`, `${f.password ? 'The password goes in the command, but it is hidden here and in the history.' : 'No password: check that the server accepts logging in this way.'} Then grant the permissions it needs.`)
          : tr('Um papel junta permissões. Dê permissões a ele e depois coloque as contas nele.', 'A role bundles permissions. Grant permissions to it and then add the accounts to it.'),
        f.login ? tr(`Conta ${who} criada.`, `Account ${who} created.`) : tr(`Papel ${who} criado.`, `Role ${who} created.`),
        () => (selected = hasHost ? `${f.name.trim()}@${host}` : f.name.trim()),
      );
    } else if (f.kind === 'password' && u) {
      if (f.password !== f.again) {
        formError = tr('As duas senhas não batem.', "The two passwords don't match.");
        return;
      }
      void apply(
        { action: 'password', name: u.name, host: u.host, password: f.password },
        tr(`Trocar a senha de ${keyOf(u)}?`, `Change the password of ${keyOf(u)}?`),
        tr('Quem usa esta conta vai precisar da senha nova na próxima vez que entrar. Quem já está conectado continua.', 'Whoever uses this account will need the new password the next time they log in. Anyone already connected stays connected.'),
        tr(`Senha de ${keyOf(u)} trocada.`, `Password of ${keyOf(u)} changed.`),
      );
    } else if (f.kind === 'grant' && u) {
      if (f.scope !== 'server' && !f.object.trim()) {
        formError = f.scope === 'table' ? tr('Escolha a tabela, como esquema.tabela.', 'Choose the table, as schema.table.') : tr('Escolha onde vale a permissão.', 'Choose where the permission applies.');
        return;
      }
      void apply(
        { action: 'grant', name: u.name, host: u.host, privileges: f.privileges, scope: f.scope, object: f.object.trim(), grantable: f.grantable, revoke: false },
        tr(`Dar permissão a ${keyOf(u)}?`, `Grant permission to ${keyOf(u)}?`),
        `${f.privileges.join(', ')} em ${f.scope === 'server' ? tr('todo o servidor', 'the entire server') : f.object}.${f.grantable ? tr(' Ela também vai poder repassar essas permissões.', ' It will also be able to pass these permissions on.') : ''}`,
        tr(`Permissão dada a ${keyOf(u)}.`, `Permission granted to ${keyOf(u)}.`),
      );
    } else if (f.kind === 'role' && u) {
      if (!f.role) {
        formError = tr('Escolha o papel.', 'Choose the role.');
        return;
      }
      void apply(
        { action: 'role', name: u.name, host: u.host, role: f.role, revoke: false },
        tr(`Colocar ${keyOf(u)} no papel ${f.role}?`, `Add ${keyOf(u)} to the role ${f.role}?`),
        dialect === 'mysql'
          ? tr('No MySQL o papel só vale depois de ativado (SET ROLE ou papel padrão da conta).', "In MySQL the role only applies once it is activated (SET ROLE or the account's default role).")
          : tr('A conta passa a ter tudo o que o papel pode.', 'The account gets everything the role can do.'),
        tr(`${keyOf(u)} agora está em ${f.role}.`, `${keyOf(u)} is now in ${f.role}.`),
      );
    }
  }

  function revoke(p: Privilege) {
    const u = current;
    if (!u) return;
    const scope = p.scope === 'schema' && ['mysql', 'clickhouse'].includes(dialect) ? 'database' : p.scope;
    void apply(
      { action: 'grant', name: u.name, host: u.host, privileges: p.privileges, scope, object: p.object, grantable: false, revoke: true },
      tr(`Tirar estas permissões de ${keyOf(u)}?`, `Remove these permissions from ${keyOf(u)}?`),
      tr(`${p.privileges.join(', ')} em ${p.object || 'todo o servidor'}. O que já está rodando com elas termina normalmente.`, `${p.privileges.join(', ')} on ${p.object || 'the entire server'}. Whatever is already running with them finishes normally.`),
      tr('Permissões tiradas.', 'Permissions removed.'),
    );
  }
  function leaveRole(role: string) {
    const u = current;
    if (!u) return;
    void apply(
      { action: 'role', name: u.name, host: u.host, role, revoke: true },
      tr(`Tirar ${keyOf(u)} do papel ${role}?`, `Remove ${keyOf(u)} from the role ${role}?`),
      tr('A conta perde o que vinha do papel.', 'The account loses what came from the role.'),
      tr(`${keyOf(u)} saiu de ${role}.`, `${keyOf(u)} left ${role}.`),
    );
  }
  function drop() {
    const u = current;
    if (!u) return;
    void apply(
      { action: 'drop', name: u.name, host: u.host, role: !u.canLogin },
      tr(`Apagar ${u.canLogin ? 'a conta' : 'o papel'} ${keyOf(u)}?`, `Delete ${u.canLogin ? 'the account' : 'the role'} ${keyOf(u)}?`),
      u.current
        ? tr('É a conta que esta conexão usa. Depois de apagada, você não consegue mais entrar com ela.', 'This is the account this connection uses. Once it is deleted, you can no longer log in with it.')
        : dialect === 'postgres'
          ? tr('O PostgreSQL recusa se ela for dona de objetos ou tiver permissões em outros bancos. Nesse caso, passe os objetos para outra conta antes.', 'PostgreSQL refuses if it owns objects or has permissions in other databases. In that case, transfer the objects to another account first.')
          : tr('Quem estiver conectado com ela continua até sair, mas não entra de novo.', "Anyone connected with it stays until they leave, but can't log in again."),
      tr(`${keyOf(u)} apagada.`, `${keyOf(u)} deleted.`),
      () => (selected = null),
    );
  }
  function initials(n: string) {
    return n.replace(/[^\p{L}\p{N}]+/gu, ' ').trim().split(' ').slice(0, 2).map((w) => w[0]?.toUpperCase() ?? '').join('') || '?';
  }
</script>

<div class="users">
  {#if dialect === 'sqlite'}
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
                <span class="av" class:role={!u.canLogin} class:su={u.superuser}>{initials(u.name)}</span>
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
        {@const u = current}
        <header>
          <span class="av big" class:role={!u.canLogin} class:su={u.superuser}>{initials(u.name)}</span>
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
          {#if !readOnly && !list.limited}
            <div class="hacts">
              {#if u.canLogin}<button class="btn" onclick={() => open({ kind: 'password', password: '', again: '' })}><Icon name="key" size={14} />{tr('Trocar senha', 'Change password')}</button>{/if}
              <button class="btn" onclick={() => open({ kind: 'grant', scope: 'table', object: '', privileges: ['SELECT'], grantable: false })}><Icon name="plus" size={14} />{tr('Dar permissão', 'Grant permission')}</button>
              <button class="btn icon ghost danger" title={tr('Apagar', 'Delete')} aria-label={tr(`Apagar ${keyOf(u)}`, `Delete ${keyOf(u)}`)} onclick={drop}><Icon name="trash" size={15} /></button>
            </div>
          {/if}
        </header>

        <div class="block">
          <h5>{tr('Papéis', 'Roles')}</h5>
          <div class="chips">
            {#each u.memberOf as r (r)}
              <span class="chip role">
                {r}
                {#if !readOnly && !list.limited}<button class="x" aria-label={tr(`Tirar do papel ${r}`, `Remove from the role ${r}`)} title={tr('Tirar do papel', 'Remove from the role')} onclick={() => leaveRole(r)}><Icon name="close" size={11} /></button>{/if}
              </span>
            {:else}
              <span class="muted">{tr('Não está em nenhum papel.', 'Not in any role.')}</span>
            {/each}
            {#if !readOnly && !list.limited && roleNames.some((r) => r !== keyOf(u) && !u.memberOf.includes(r))}
              <button class="btn sm ghost" onclick={() => open({ kind: 'role', role: '' })}><Icon name="plus" size={12} />{tr('Colocar em papel', 'Add to role')}</button>
            {/if}
          </div>
        </div>

        <div class="block">
          <h5>{tr('Permissões', 'Permissions')} {#if privLoading}<span class="spin sm"></span>{/if}</h5>
          {#if privError}
            <p class="err"><Icon name="warn" size={14} />{privError}</p>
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
                      {#if !readOnly && !list.limited && !(p.privileges.length === 1 && p.privileges[0] === 'USAGE' && dialect === 'mysql')}
                        <button class="btn icon ghost sm danger" title={tr('Tirar', 'Remove')} aria-label={tr(`Tirar permissões em ${p.object || 'tudo'}`, `Remove permissions on ${p.object || 'everything'}`)} onclick={() => revoke(p)}><Icon name="close" size={13} /></button>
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
      {:else}
        <div class="empty"><p>{tr('Escolha uma conta à esquerda.', 'Choose an account on the left.')}</p></div>
      {/if}
    </section>
  {/if}
</div>

{#if form}
  <div class="modal-backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && (form = null)} onkeydown={(e) => e.key === 'Escape' && (form = null)}>
    <form class="modal" style:--w="460px" onsubmit={submit}>
      {#if form.kind === 'create'}
        <h3>{tr('Nova conta ou papel', 'New account or role')}</h3>
        <div class="seg" role="radiogroup" aria-label={tr('Tipo', 'Type')}>
          <button type="button" role="radio" aria-checked={form.login} class:on={form.login} onclick={() => form?.kind === 'create' && (form.login = true)}><Icon name="user" size={14} />{tr('Conta que entra', 'Account that logs in')}</button>
          <button type="button" role="radio" aria-checked={!form.login} class:on={!form.login} onclick={() => form?.kind === 'create' && (form.login = false)}><Icon name="users" size={14} />{tr('Papel', 'Role')}</button>
        </div>
        <div class="row2">
          <label class="f">{tr('Nome', 'Name')}<input class="input" bind:value={form.name} required autocomplete="off" spellcheck="false" /></label>
          {#if hasHost}<label class="f host">{tr('De onde entra', 'Where it logs in from')}<input class="input mono" bind:value={form.host} placeholder="%" spellcheck="false" /></label>{/if}
        </div>
        {#if hasHost}<p class="hint">{tr('% aceita de qualquer lugar; localhost só da própria máquina do servidor.', '% accepts any place; localhost only the server machine itself.')}</p>{/if}
        {#if form.login}
          <label class="f">{tr('Senha', 'Password')}<input class="input" type="password" bind:value={form.password} autocomplete="new-password" /></label>
        {/if}
        {#if dialect === 'postgres'}
          <div class="opts">
            {#each [['CREATEDB', tr('Pode criar bancos', 'Can create databases')], ['CREATEROLE', tr('Pode criar contas', 'Can create accounts')], ['REPLICATION', tr('Replicação', 'Replication')], ['BYPASSRLS', tr('Ignora segurança por linha', 'Bypasses row-level security')]] as [k, l] (k)}
              <label class="ck"><input type="checkbox" checked={form.options.includes(k)} onchange={(e) => form?.kind === 'create' && (form.options = e.currentTarget.checked ? [...form.options, k] : form.options.filter((x) => x !== k))} />{l}</label>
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
          <select class="input" bind:value={f.scope} onchange={() => { f.object = defaultObject(f.scope); f.privileges = f.privileges.filter((x) => choices(f.scope).includes(x)); if (!f.privileges.length) f.privileges = [choices(f.scope)[0]]; }}>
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
              <button type="button" class="link" onclick={() => (f.privileges = choices(f.scope).filter((x) => READ.includes(x)))}>{tr('só ler', 'read only')}</button>
              <button type="button" class="link" onclick={() => (f.privileges = choices(f.scope).filter((x) => WRITE.includes(x) || READ.includes(x)))}>{tr('ler e escrever', 'read and write')}</button>
              <button type="button" class="link" onclick={() => (f.privileges = [...choices(f.scope)])}>{tr('tudo', 'everything')}</button>
            </span>
          </span>
          <div class="privs">
            {#each choices(f.scope) as x (x)}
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
            {#each roleNames.filter((r) => current && r !== keyOf(current) && !current.memberOf.includes(r)) as r (r)}<option value={r}>{r}</option>{/each}
          </select>
        </label>
      {/if}
      {#if formError}<p class="ferr"><Icon name="warn" size={14} />{formError}</p>{/if}
      <div class="mact">
        <button type="button" class="btn ghost" onclick={() => (form = null)}>{tr('Cancelar', 'Cancel')}</button>
        <button type="submit" class="btn primary">{tr('Ver o SQL', 'See the SQL')}</button>
      </div>
    </form>
  </div>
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
  .av {
    flex: none;
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--teal) 22%, var(--panel-2));
    color: var(--ink);
    font-size: 11.5px;
    font-weight: 600;
  }
  .av.role {
    border-radius: 8px;
    background: color-mix(in srgb, var(--accent) 22%, var(--panel-2));
  }
  .av.su {
    box-shadow: 0 0 0 2px var(--yellow);
  }
  .av.big {
    width: 46px;
    height: 46px;
    font-size: 16px;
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
  .none,
  .muted {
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
  .err,
  .ferr {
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
  .btn.danger:hover:not(:disabled) {
    color: var(--red);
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
