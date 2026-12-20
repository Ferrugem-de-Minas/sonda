<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { app } from '../../state/app.svelte';
  import { rpc, isTauri, isDemo } from '../../api';
  import type { ConnectionConfig, Dialect, SavedConnection, ServerInfo } from '../../api/types';
  import type { SshConfig } from '../../api/generated/SshConfig';
  import type { SecretStorage } from '../../api/generated/SecretStorage';
  import Icon from '../../components/Icon.svelte';

  // Where a remembered password goes: the system keychain or the file.
  let vault = $state<SecretStorage | null>(null);
  rpc('secretStorage', {}).then((v) => (vault = v), () => {});

  let { config }: { config: Partial<SavedConnection> | null } = $props();

  const COLORS = ['#6273f2', '#4fc1c6', '#f7e463', '#ef5a3c', '#5ccf8e', '#c084fc', '#f59e0b', null];
  const DEFAULT_PORT: Record<Dialect, number | null> = { postgres: 5432, mysql: 3306, sqlite: null, clickhouse: 8123 };
  const DRIVERS: { id: Dialect; label: string; hint: string }[] = [
    { id: 'postgres', label: 'PostgreSQL', hint: tr('Também Supabase, Neon, RDS', 'Also Supabase, Neon, RDS') },
    { id: 'mysql', label: 'MySQL', hint: tr('Também MariaDB, PlanetScale, Aurora', 'Also MariaDB, PlanetScale, Aurora') },
    { id: 'clickhouse', label: 'ClickHouse', hint: tr('Também ClickHouse Cloud', 'Also ClickHouse Cloud') },
    { id: 'sqlite', label: 'SQLite', hint: tr('Um arquivo .db no seu computador', 'A .db file on your computer') },
  ];
  const SSL = [
    ['prefer', tr('Preferir', 'Prefer')],
    ['disable', tr('Desligado', 'Off')],
    ['require', tr('Exigir', 'Require')],
    ['verify-full', tr('Exigir e verificar o certificado', 'Require and verify the certificate')],
  ];
  // ClickHouse talks HTTP; SSL means HTTPS (port 8443).
  const CH_SSL = [
    ['disable', tr('Desligado (HTTP)', 'Off (HTTP)')],
    ['verify-full', tr('HTTPS, verificando o certificado', 'HTTPS, verifying the certificate')],
    ['require', tr('HTTPS sem verificar o certificado', 'HTTPS without verifying the certificate')],
  ];
  const chHttps = (m: string | null | undefined) => m === 'require' || m === 'verify-full' || m === 'verify-ca';

  function setSsl(m: string) {
    if (form.driver === 'clickhouse' && chHttps(m) !== chHttps(form.sslMode)) {
      if (form.port === 8123 && chHttps(m)) form.port = 8443;
      else if (form.port === 8443 && !chHttps(m)) form.port = 8123;
    }
    form.sslMode = m;
  }

  // svelte-ignore state_referenced_locally
  const initial = config;
  let form = $state<ConnectionConfig>({
    id: initial?.id ?? '',
    name: initial?.name ?? '',
    driver: initial?.driver ?? 'postgres',
    host: initial?.host ?? 'localhost',
    port: initial?.port ?? DEFAULT_PORT[initial?.driver ?? 'postgres'],
    database: initial?.database ?? '',
    user: initial?.user ?? '',
    password: '',
    savePassword: initial?.savePassword ?? false,
    noPassword: initial?.noPassword ?? false,
    sslMode: initial?.sslMode ?? (initial?.driver === 'clickhouse' ? 'disable' : 'prefer'),
    file: initial?.file ?? '',
    color: initial?.color ?? COLORS[0],
    readOnly: initial?.readOnly ?? false,
    ssh: null,
  });

  // SSH tunnel: kept apart from the form so switching it off keeps what was typed.
  let sshOn = $state(!!initial?.ssh?.host);
  let ssh = $state<SshConfig>({
    host: initial?.ssh?.host ?? '',
    port: initial?.ssh?.port ?? 22,
    user: initial?.ssh?.user ?? '',
    password: '',
    keyFile: initial?.ssh?.keyFile ?? '',
    passphrase: '',
    hostKey: initial?.ssh?.hostKey ?? null,
  });
  let sshAuth = $state<'password' | 'key'>(initial?.ssh?.keyFile ? 'key' : 'password');
  const hadSshSecret = !!initial?.hasSshSecret;
  const editing = !!initial?.id;
  const hadPassword = !!initial?.hasPassword;
  const sslOptions = $derived(form.driver === 'clickhouse' ? CH_SSL : SSL);

  let url = $state('');
  let testing = $state(false);
  let saving = $state(false);
  let test = $state<{ ok: boolean; text: string } | null>(null);
  let firstInput: HTMLInputElement | undefined = $state();

  $effect(() => {
    firstInput?.focus();
  });

  function setDriver(d: Dialect) {
    if (form.port === DEFAULT_PORT[form.driver] || form.port == null) form.port = DEFAULT_PORT[d];
    if (d === 'clickhouse' && !CH_SSL.some(([v]) => v === form.sslMode)) form.sslMode = 'disable';
    if (d !== 'clickhouse' && form.driver === 'clickhouse' && form.sslMode === 'disable') form.sslMode = 'prefer';
    form.driver = d;
    test = null;
  }

  // postgres://user:pass@host:5432/db?sslmode=require
  function pasteUrl() {
    try {
      const u = new URL(url.trim());
      const scheme = u.protocol.replace(':', '');
      // ClickHouse: clickhouse://, or the HTTP address itself (http://host:8123).
      const chHttp = /^https?$/.test(scheme) && (form.driver === 'clickhouse' || /^(8123|8443)$/.test(u.port) || /clickhouse/i.test(u.hostname));
      const d: Dialect | null = /^postgres(ql)?$/.test(scheme)
        ? 'postgres'
        : /^(mysql|mariadb)$/.test(scheme)
          ? 'mysql'
          : scheme === 'sqlite'
            ? 'sqlite'
            : /^(clickhouse|ch)s?$/.test(scheme) || chHttp
              ? 'clickhouse'
              : null;
      if (!d) throw new Error();
      setDriver(d);
      if (d === 'clickhouse') {
        const https = scheme === 'https' || scheme === 'clickhouses' || scheme === 'chs' || u.searchParams.get('secure') === 'true' || u.port === '8443';
        form.sslMode = https ? 'verify-full' : 'disable';
      }
      if (d === 'sqlite') {
        form.file = decodeURIComponent(u.pathname);
      } else {
        form.host = u.hostname;
        form.port = u.port ? Number(u.port) : d === 'clickhouse' && chHttps(form.sslMode) ? 8443 : DEFAULT_PORT[d];
        form.user = decodeURIComponent(u.username);
        if (u.password) form.password = decodeURIComponent(u.password);
        form.database = decodeURIComponent(u.pathname.replace(/^\//, ''));
        const ssl = u.searchParams.get('sslmode');
        if (ssl && d !== 'clickhouse') form.sslMode = ssl;
        const db = u.searchParams.get('database');
        if (db) form.database = db;
      }
      if (!form.name) form.name = d === 'sqlite' ? (form.file?.split(/[\\/]/).pop() ?? '') : form.database || form.host;
      url = '';
      test = null;
    } catch {
      test = { ok: false, text: tr('Não reconheci esse endereço. Use algo como postgres://usuario@servidor:5432/banco', "Couldn't recognize this address. Use something like postgres://user@server:5432/database") };
    }
  }

  function payload(): ConnectionConfig {
    const p: ConnectionConfig = { ...form, password: (!form.noPassword && form.password) || null, ssh: null };
    if (sshOn && form.driver !== 'sqlite' && ssh.host.trim()) {
      const key = sshAuth === 'key';
      p.ssh = {
        host: ssh.host.trim(),
        port: ssh.port || 22,
        user: ssh.user.trim(),
        password: !key ? ssh.password || null : null,
        keyFile: key ? ssh.keyFile?.trim() || null : null,
        passphrase: key ? ssh.passphrase || null : null,
        hostKey: ssh.hostKey,
      };
    }
    if (!p.name.trim()) p.name = form.driver === 'sqlite' ? (form.file?.split(/[\\/]/).pop() ?? 'SQLite') : `${form.database || form.host}`;
    return p;
  }

  async function runTest() {
    testing = true;
    test = null;
    try {
      const info = await rpc('testConnection', payload());
      test = { ok: true, text: `Conectou. ${info.version}` };
    } catch (e) {
      test = { ok: false, text: String((e as Error).message ?? e) };
    } finally {
      testing = false;
    }
  }

  async function save(connect: boolean) {
    saving = true;
    try {
      const saved = await app.saveConnection(payload());
      app.dialog = null;
      if (connect) await app.connect(saved.id, (!form.noPassword && form.password) || undefined);
    } catch (e) {
      test = { ok: false, text: String((e as Error).message ?? e) };
    } finally {
      saving = false;
    }
  }

  async function browse() {
    if (!isTauri) return;
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ multiple: false, filters: [{ name: 'SQLite', extensions: ['db', 'sqlite', 'sqlite3', 'db3'] }, { name: tr('Todos', 'All'), extensions: ['*'] }] });
    if (typeof f === 'string') {
      form.file = f;
      if (!form.name) form.name = f.split(/[\\/]/).pop() ?? '';
    }
  }

  async function browseKey() {
    if (!isTauri) return;
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ multiple: false, title: tr('Chave privada SSH', 'SSH private key') });
    if (typeof f === 'string') ssh.keyFile = f;
  }

  function close() {
    app.dialog = null;
  }
  function onkey(e: KeyboardEvent) {
    if (e.key === 'Escape') close();
  }
</script>

<svelte:window onkeydown={onkey} />

<div class="backdrop" role="presentation" onclick={close}></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="cdtitle">
  <header>
    <h2 id="cdtitle">{editing ? tr('Editar conexão', 'Edit connection') : tr('Nova conexão', 'New connection')}</h2>
    <button class="btn icon ghost" aria-label={tr('Fechar', 'Close')} onclick={close}><Icon name="close" /></button>
  </header>

  <form
    onsubmit={(e) => {
      e.preventDefault();
      void save(true);
    }}
  >
    <div class="drivers" role="radiogroup" aria-label={tr('Banco de dados', 'Database')}>
      {#each DRIVERS as d (d.id)}
        <button type="button" role="radio" aria-checked={form.driver === d.id} class:on={form.driver === d.id} onclick={() => setDriver(d.id)}>
          <span class="dname">{d.label}</span>
          <span class="dhint">{d.hint}</span>
        </button>
      {/each}
    </div>

    {#if !editing}
      <div class="urlrow">
        <input class="input mono" placeholder={form.driver === 'mysql' ? 'mysql://'+tr('usuario@servidor:3306/banco', 'user@server:3306/database') : form.driver === 'sqlite' ? tr('sqlite:///caminho/arquivo.db', 'sqlite:///path/file.db') : form.driver === 'clickhouse' ? 'https://'+tr('usuario@servidor:8443/banco', 'user@server:8443/database') : 'postgres://'+tr('usuario@servidor:5432/banco', 'user@server:5432/database')} bind:value={url} onkeydown={(e) => e.key === 'Enter' && (e.preventDefault(), pasteUrl())} aria-label={tr('Endereço de conexão', 'Connection address')} />
        <button type="button" class="btn" disabled={!url.trim()} onclick={pasteUrl}>{tr('Preencher', 'Fill in')}</button>
      </div>
      <p class="or"><span>{tr('ou preencha os campos', 'or fill in the fields')}</span></p>
    {/if}

    <div class="grid">
      <label class="full">
        <span>{tr('Nome', 'Name')}</span>
        <input class="input" bind:this={firstInput} bind:value={form.name} placeholder={tr('Produção, Local, Relatórios…', 'Production, Local, Reports…')} />
      </label>

      {#if form.driver === 'sqlite'}
        <label class="full">
          <span>{tr('Arquivo', 'File')}</span>
          <div class="row">
            <input class="input mono" bind:value={form.file} placeholder={tr('/home/voce/dados/app.db', '/home/you/data/app.db')} required />
            {#if isTauri}<button type="button" class="btn" onclick={browse}>Escolher…</button>{/if}
          </div>
        </label>
      {:else}
        <label class="host">
          <span>{tr('Servidor', 'Server')}</span>
          <input class="input mono" bind:value={form.host} required />
        </label>
        <label class="port">
          <span>{tr('Porta', 'Port')}</span>
          <input class="input mono" type="number" bind:value={form.port} min="1" max="65535" />
        </label>
        <label>
          <span>{tr('Banco', 'Database')}</span>
          <input class="input mono" bind:value={form.database} placeholder={form.driver === 'postgres' ? 'postgres' : form.driver === 'clickhouse' ? 'default' : tr('opcional', 'optional')} />
        </label>
        <label>
          <span>{tr('Usuário', 'User')}</span>
          <input class="input mono" bind:value={form.user} autocomplete="off" />
        </label>
        <label class="full">
          <span>{tr('Senha', 'Password')}</span>
          <input class="input mono" type="password" bind:value={form.password} disabled={form.noPassword} autocomplete="new-password" placeholder={form.noPassword ? tr('Sem senha', 'No password') : hadPassword ? tr('Deixe em branco para manter a salva', 'Leave blank to keep the saved one') : ''} />
        </label>
        <label class="check full">
          <input type="checkbox" bind:checked={form.noPassword} />
          <span>{tr('Este usuário não tem senha', 'This user has no password')}<small>{tr('Entra com a senha vazia, sem perguntar.', 'Logs in with an empty password, without asking.')}</small></span>
        </label>
        {#if !form.noPassword}
        <label class="check full">
          <input type="checkbox" bind:checked={form.savePassword} />
          <span>{tr('Lembrar a senha neste computador', 'Remember the password on this computer')}<small>{form.savePassword ? (vault?.keychain ? tr('Fica no chaveiro do sistema, protegida pela sua sessão.', 'Stored in the system keychain, protected by your session.') : tr('Fica gravada no arquivo de conexões, visível só para o seu usuário.', 'Stored in the connections file, visible only to your user.') + (vault?.problem ? tr(' O chaveiro do sistema não respondeu.', " The system keychain didn't respond.") : '')) : tr('Você digita a senha a cada vez que abrir o programa.', 'You type the password each time you open the program.')}</small></span>
        </label>
        {/if}
        <label class="full">
          <span>SSL</span>
          <select class="input" value={form.sslMode} onchange={(e) => setSsl(e.currentTarget.value)}>
            {#each sslOptions as [v, l] (v)}<option value={v}>{l}</option>{/each}
          </select>
        </label>
      {/if}

      {#if form.driver !== 'sqlite'}
        <label class="check full">
          <input type="checkbox" bind:checked={sshOn} />
          <span>{tr('Conectar por um túnel SSH', 'Connect through an SSH tunnel')}<small>{tr('Para bancos que só aceitam conexões de dentro da rede, através de um servidor de acesso.', 'For databases that only accept connections from inside the network, through an access server.')}</small></span>
        </label>
        {#if sshOn}
          <fieldset class="full ssh">
            <legend class="sr">{tr('Túnel SSH', 'SSH tunnel')}</legend>
            <label class="host">
              <span>{tr('Servidor SSH', 'SSH server')}</span>
              <input class="input mono" bind:value={ssh.host} placeholder={tr('bastiao.empresa.com', 'bastion.company.com')} required />
            </label>
            <label class="port">
              <span>{tr('Porta', 'Port')}</span>
              <input class="input mono" type="number" bind:value={ssh.port} min="1" max="65535" />
            </label>
            <label class="full">
              <span>{tr('Usuário SSH', 'SSH user')}</span>
              <input class="input mono" bind:value={ssh.user} autocomplete="off" placeholder={form.user ? tr(`${form.user} (o mesmo do banco)`, `${form.user} (same as the database)`) : tr('o mesmo do banco', 'same as the database')} />
            </label>
            <div class="full seg" role="radiogroup" aria-label={tr('Como entrar no servidor SSH', 'How to log in to the SSH server')}>
              <button type="button" role="radio" aria-checked={sshAuth === 'password'} class:on={sshAuth === 'password'} onclick={() => (sshAuth = 'password')}>{tr('Senha', 'Password')}</button>
              <button type="button" role="radio" aria-checked={sshAuth === 'key'} class:on={sshAuth === 'key'} onclick={() => (sshAuth = 'key')}>{tr('Chave privada', 'Private key')}</button>
            </div>
            {#if sshAuth === 'password'}
              <label class="full">
                <span>{tr('Senha SSH', 'SSH password')}</span>
                <input class="input mono" type="password" bind:value={ssh.password} autocomplete="new-password" placeholder={hadSshSecret ? tr('Deixe em branco para manter a salva', 'Leave blank to keep the saved one') : ''} />
              </label>
            {:else}
              <label class="full">
                <span>{tr('Arquivo da chave', 'Key file')}</span>
                <div class="row">
                  <input class="input mono" bind:value={ssh.keyFile} placeholder="~/.ssh/id_ed25519" required />
                  {#if isTauri}<button type="button" class="btn" onclick={browseKey}>Escolher…</button>{/if}
                </div>
              </label>
              <label class="full">
                <span>{tr('Senha da chave', 'Key password')}</span>
                <input class="input mono" type="password" bind:value={ssh.passphrase} autocomplete="new-password" placeholder={hadSshSecret ? tr('Deixe em branco para manter a salva', 'Leave blank to keep the saved one') : tr('Só se a chave tiver uma', 'Only if the key has one')} />
              </label>
            {/if}
            <div class="full hostkey">
              {#if ssh.hostKey}
                <Icon name="lock" size={13} />
                <span>{tr('Chave do servidor conferida:', 'Server key verified:')} <code>{ssh.hostKey}</code></span>
                <button type="button" class="btn ghost small" title={tr('Use se o servidor trocou de chave de propósito', 'Use this if the server changed its key on purpose')} onclick={() => (ssh.hostKey = null)}>{tr('Esquecer', 'Forget')}</button>
              {:else}
                <Icon name="info" size={13} />
                <span>{tr('A chave do servidor fica guardada na primeira conexão. Se ela mudar depois, o Sonda avisa e não conecta.', "The server key is saved on the first connection. If it changes later, Sonda warns you and doesn't connect.")}</span>
              {/if}
            </div>
          </fieldset>
        {/if}
      {/if}

      <div class="full colors">
        <span>{tr('Cor', 'Color')}</span>
        <div class="swatches">
          {#each COLORS as c (c)}
            <button type="button" class="sw" class:on={form.color === c} style:--c={c ?? 'transparent'} aria-label={c ?? tr('Sem cor', 'No color')} onclick={() => (form.color = c)}>{#if !c}<Icon name="close" size={11} />{/if}</button>
          {/each}
        </div>
      </div>

      <label class="check full">
        <input type="checkbox" bind:checked={form.readOnly} />
        <span>{tr('Somente leitura', 'Read-only')}<small>{tr('Bloqueia INSERT, UPDATE, DELETE e alterações de estrutura. Bom para produção.', 'Blocks INSERT, UPDATE, DELETE and structure changes. Good for production.')}</small></span>
      </label>
    </div>

    {#if test}
      <div class="test" class:ok={test.ok}><Icon name={test.ok ? 'info' : 'warn'} size={15} />{test.text}</div>
    {/if}
    {#if isDemo}<p class="demo">{tr('Este protótipo usa dados de exemplo, então o teste e o salvamento são simulados.', 'This prototype uses sample data, so testing and saving are simulated.')}</p>{/if}

    <footer>
      <button type="button" class="btn ghost" disabled={testing} onclick={runTest}><Icon name="plug" size={14} />{testing ? tr('Testando…', 'Testing…') : tr('Testar', 'Test')}</button>
      <span class="grow"></span>
      <button type="button" class="btn" disabled={saving} onclick={() => save(false)}>{tr('Salvar', 'Save')}</button>
      <button type="submit" class="btn primary" disabled={saving}>{tr('Salvar e conectar', 'Save and connect')}</button>
    </footer>
  </form>
</div>

<style>
  .ssh {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px 14px;
    margin: -4px 0 2px;
    padding: 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: color-mix(in srgb, var(--bg) 55%, transparent);
    min-width: 0;
    animation: open 0.18s ease-out;
  }
  .ssh > label {
    display: grid;
    gap: 5px;
  }
  .ssh > label > span:first-child {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .ssh .host {
    grid-column: span 1;
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
  }
  .seg {
    display: inline-flex;
    justify-self: start;
    padding: 2px;
    border-radius: 8px;
    background: var(--panel-2);
    border: 1px solid var(--line);
  }
  .seg button {
    border: 0;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 12.5px;
    padding: 5px 12px;
    border-radius: 6px;
    cursor: pointer;
  }
  .seg button:hover {
    color: var(--ink);
  }
  .seg button.on {
    background: var(--panel);
    color: var(--ink);
    box-shadow: 0 0 0 1px var(--line);
  }
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .hostkey {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--muted);
    line-height: 1.4;
  }
  .hostkey :global(svg) {
    flex: none;
  }
  .hostkey span {
    flex: 1;
    min-width: 0;
  }
  .hostkey code {
    font-family: var(--mono);
    font-size: 11.5px;
    color: var(--ink);
    word-break: break-all;
  }
  .btn.small {
    padding: 3px 8px;
    font-size: 12px;
  }
  @keyframes open {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .ssh {
      animation: none;
    }
  }
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 8, 24, 0.55);
    backdrop-filter: blur(2px);
    z-index: 40;
    animation: fade 0.15s ease-out;
  }
  .dialog {
    position: fixed;
    z-index: 41;
    left: 50%;
    top: 50%;
    transform: translate(-50%, -50%);
    width: min(560px, calc(100vw - 24px));
    max-height: calc(100vh - 32px);
    overflow: auto;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 12px;
    box-shadow: var(--shadow);
    animation: pop 0.18s cubic-bezier(0.2, 0.9, 0.3, 1.2);
  }
  @keyframes fade {
    from {
      opacity: 0;
    }
  }
  @keyframes pop {
    from {
      opacity: 0;
      transform: translate(-50%, -48%) scale(0.98);
    }
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 16px 18px 6px 22px;
  }
  h2 {
    margin: 0;
    font: 600 18px var(--display);
  }
  form {
    padding: 8px 22px 18px;
  }
  .drivers {
    display: grid;
    grid-template-columns: repeat(2, 1fr);
    gap: 8px;
  }
  .drivers button {
    all: unset;
    box-sizing: border-box;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    cursor: pointer;
    display: grid;
    gap: 3px;
    background: var(--panel-2);
    transition: border-color 0.12s, background 0.12s;
  }
  .drivers button:hover {
    border-color: var(--faint);
  }
  .drivers button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .drivers button.on {
    border-color: var(--accent);
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 1px var(--accent);
  }
  .dname {
    font-weight: 600;
    font-size: 13.5px;
  }
  .dhint {
    font-size: 11.5px;
    color: var(--muted);
    line-height: 1.3;
  }
  .urlrow {
    display: flex;
    gap: 8px;
    margin-top: 14px;
  }
  .urlrow input {
    flex: 1;
  }
  .or {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 12px 0 4px;
    color: var(--faint);
    font-size: 11.5px;
  }
  .or::before,
  .or::after {
    content: '';
    flex: 1;
    height: 1px;
    background: var(--line);
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px 12px;
    margin-top: 12px;
  }
  .full {
    grid-column: 1 / -1;
  }
  .grid > label:not(.check),
  .colors {
    display: grid;
    gap: 5px;
  }
  .grid > label > span:first-child,
  .colors > span {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .host {
    grid-column: 1;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .row input {
    flex: 1;
  }
  .check {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    cursor: pointer;
    font-size: 13px;
  }
  .check input {
    margin-top: 3px;
    accent-color: var(--accent);
    width: 15px;
    height: 15px;
  }
  .check small {
    display: block;
    color: var(--muted);
    font-size: 11.5px;
    margin-top: 1px;
  }
  .swatches {
    display: flex;
    gap: 8px;
  }
  .sw {
    all: unset;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--c);
    border: 1px solid var(--line);
    cursor: pointer;
    display: grid;
    place-items: center;
    color: var(--faint);
    transition: transform 0.1s;
  }
  .sw:hover {
    transform: scale(1.1);
  }
  .sw:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .sw.on {
    box-shadow:
      0 0 0 2px var(--panel),
      0 0 0 4px var(--ink-2);
  }
  .test {
    margin-top: 14px;
    padding: 9px 12px;
    border-radius: 8px;
    display: flex;
    gap: 8px;
    align-items: flex-start;
    font-size: 12.5px;
    color: var(--red);
    background: color-mix(in srgb, var(--red) 9%, transparent);
    word-break: break-word;
  }
  .test :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .test.ok {
    color: var(--green);
    background: color-mix(in srgb, var(--green) 10%, transparent);
  }
  .demo {
    margin: 12px 0 0;
    font-size: 11.5px;
    color: var(--faint);
  }
  footer {
    display: flex;
    gap: 8px;
    margin-top: 18px;
  }
  .grow {
    flex: 1;
  }
  .mono {
    font-family: var(--mono);
  }
  @media (max-width: 520px) {
    .drivers {
      grid-template-columns: 1fr;
    }
    .grid {
      grid-template-columns: 1fr;
    }
  }
</style>
