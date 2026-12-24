<script lang="ts">
  import { tick } from 'svelte';
  import { focus } from '../../lib/focus';
  import { tr } from '../../lib/i18n';
  import { connections } from '../../state/connections.svelte';
  import { projects } from '../../state/projects.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { rpc, isTauri, isDemo } from '../../api';
  import type { ConnectionConfig, Dialect, SavedConnection } from '../../api/types';
  import type { SshConfig } from '../../api/generated/SshConfig';
  import type { SecretStorage } from '../../api/generated/SecretStorage';
  import type { DriverProperty } from '../../api/generated/DriverProperty';
  import type { Environment } from '../../api/generated/Environment';
  import type { ProxyConfig } from '../../api/generated/ProxyConfig';
  import type { JdbcConfig } from '../../api/generated/JdbcConfig';
  import { DEFAULT_PORT, databaseLabel, isJoined } from '../../lib/dialects.svelte';
  import { drivers, megabytes } from '../../state/drivers.svelte';
  import { GROUPS, choiceOf, choices, colorOf, type Choice } from './databases';
  import { ENVIRONMENTS } from './environments';
  import Icon from '../../components/Icon.svelte';
  import AccessFields from './AccessFields.svelte';
  import JoinEditor from './JoinEditor.svelte';
  import DatabaseGallery from './DatabaseGallery.svelte';
  import DatabaseTile from './DatabaseTile.svelte';
  import DriverPane from './DriverPane.svelte';
  import MorePane from './MorePane.svelte';
  import TunnelPane from './TunnelPane.svelte';
  import { fillAddress, readAddress, readJdbc, usesHttps } from '../../lib/connectionAddress';
  import { traits } from '../../lib/traits';

  // Where a remembered password goes: the system keychain or the file.
  let vault = $state<SecretStorage | null>(null);
  rpc('secretStorage', {}).then((v) => (vault = v), () => {});

  let { config }: { config: Partial<SavedConnection> | null } = $props();

  const KERBEROS = ['postgresql', 'oracle', 'sqlserver', 'db2', 'hive', 'spark', 'trino', 'presto', 'yugabyte', 'opengauss', 'greenplum'];
  const SSL = [
    ['prefer', tr('Preferir', 'Prefer')],
    ['disable', tr('Desligado', 'Off')],
    ['require', tr('Exigir', 'Require')],
    ['verify-ca', tr('Exigir e verificar a autoridade', 'Require and verify the authority')],
    ['verify-full', tr('Exigir e verificar o certificado', 'Require and verify the certificate')],
  ];
  // ClickHouse talks HTTP; SSL means HTTPS (port 8443).
  const CH_SSL = [
    ['disable', tr('Desligado (HTTP)', 'Off (HTTP)')],
    ['verify-full', tr('HTTPS, verificando o certificado', 'HTTPS, verifying the certificate')],
    ['verify-ca', tr('HTTPS, verificando só a autoridade', 'HTTPS, verifying only the authority')],
    ['require', tr('HTTPS sem verificar o certificado', 'HTTPS without verifying the certificate')],
  ];

  function setSsl(m: string) {
    if (traits(form.driver).overHttp && usesHttps(m) !== usesHttps(form.sslMode)) {
      if (form.port === 8123 && usesHttps(m)) form.port = 8443;
      else if (form.port === 8443 && !usesHttps(m)) form.port = 8123;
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
    sslMode: initial?.sslMode ?? (traits(initial?.driver).overHttp ? 'disable' : 'prefer'),
    file: initial?.file ?? '',
    color: initial?.color ?? '#6273f2',
    readOnly: initial?.readOnly ?? false,
    ssh: null,
    folder: initial?.folder ?? '',
    project: initial?.project ?? projects.current,
    // A new connection has none until it is chosen; a file of this computer hardly is production.
    environment: (initial?.environment && (initial.id || initial.environment !== 'none') ? initial.environment : initial?.id ? 'none' : traits(initial?.driver).file ? 'development' : '') as Environment,
    initSql: initial?.initSql ?? '',
    keepAlive: initial?.keepAlive ?? false,
    manualCommit: initial?.manualCommit ?? null,
  });

  drivers.load().catch((e) => (test = { ok: false, text: String((e as Error).message ?? e) }));
  // The JDBC side, kept apart so that changing the database and back keeps it.
  // svelte-ignore state_referenced_locally
  let jdbc = $state<JdbcConfig | null>(initial?.jdbc ? { ...initial.jdbc, properties: { ...initial.jdbc.properties }, sources: (initial.jdbc.sources ?? []).map((x) => ({ ...x })) } : null);
  const driver = $derived(drivers.get(jdbc?.driver));
  const joined = $derived(isJoined({ driver: form.driver, jdbc }));
  const isFile = $derived(jdbc ? driver?.kind === 'file' : traits(form.driver).file);
  const all = $derived(choices(drivers.list));
  let picked = $state<Choice | null>(null);
  const current = $derived(picked ?? choiceOf(all, form.driver, jdbc?.driver) ?? null);

  /** The gallery comes first for a new connection. */
  // svelte-ignore state_referenced_locally
  let step = $state<'pick' | 'form'>(initial?.id || initial?.driver || initial?.jdbc ? 'form' : 'pick');
  type Pane = 'main' | 'ssh' | 'driver' | 'more';
  let pane = $state<Pane>('main');
  let query = $state('');

  function pick(c: Choice) {
    picked = c;
    const before = form.port;
    const old = jdbc ? driver?.port : DEFAULT_PORT[form.driver];
    if (c.driver) {
      kerberosOn = c.driver === 'postgresql' || (kerberosOn && jdbc?.driver === c.driver);
      if (jdbc?.driver !== c.driver) jdbc = { driver: c.driver, url: null, properties: {}, sources: [] };
      form.driver = c.dialect;
    } else {
      jdbc = null;
      setDriver(c.dialect);
    }
    form.port = before == null || before === old || !editing ? (c.port ?? DEFAULT_PORT[c.dialect]) : before;
    if (c.sslMode) form.sslMode = c.sslMode;
    test = null;
    pane = 'main';
    step = 'form';
  }

  function pickTrevo() {
    picked = null;
    if (!joined) jdbc = { driver: 'trevo', url: null, properties: {}, sources: [] };
    form.driver = drivers.get('trevo')?.dialect ?? 'ansi';
    pane = 'main';
    step = 'form';
    test = null;
  }

  let settings = $state<DriverProperty[] | null>(null);
  $effect(() => {
    void jdbc?.driver;
    settings = null;
  });
  const setCount = $derived(Object.values(jdbc?.properties ?? {}).filter((v) => v !== '').length);

  /** The address the driver will get, without the password. */
  const address = $derived.by(() => {
    if (!jdbc || !driver) return '';
    return fillAddress(driver.url, { host: form.host.trim(), port: String(form.port ?? driver.port ?? ''), database: form.database.trim(), file: (form.file ?? '').trim() });
  });
  const ownUrl = $derived(jdbc?.url != null);
  const usesFields = $derived(!ownUrl && driver?.kind === 'server');
  const download = $derived(jdbc ? drivers.downloads[jdbc.driver] : undefined);
  const missing = $derived(driver && (!driver.installed || !drivers.java) ? drivers.pending(driver) : null);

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
    jump: { host: '', port: 22, user: '', hostKey: null, ...initial?.ssh?.jump },
  });
  // The same goes for the certificates, the proxy and Kerberos.
  // svelte-ignore state_referenced_locally
  let ssl = $state({ ca: '', cert: '', key: '', ...initial?.ssl });
  const useSsl = $derived(!jdbc && !isFile && form.sslMode !== 'disable');
  let proxyOn = $state(!!initial?.proxy?.host);
  let proxy = $state<ProxyConfig>({ kind: 'socks5', host: '', port: null, user: '', ...initial?.proxy, password: '' });
  // svelte-ignore state_referenced_locally
  let kerberosOn = $state(!!initial?.jdbc?.kerberos);
  let kerberos = $state({ principal: '', keytab: '', conf: '', ...initial?.jdbc?.kerberos });
  const takesKerberos = $derived(!!jdbc && !joined && KERBEROS.includes(jdbc.driver));
  let sshAuth = $state<'password' | 'key' | 'agent'>(initial?.ssh?.agent ? 'agent' : initial?.ssh?.keyFile ? 'key' : 'password');
  // svelte-ignore state_referenced_locally
  let jumpOn = $state(!!initial?.ssh?.jump?.host);
  const hadSshSecret = !!initial?.hasSshSecret;
  const editing = !!initial?.id;
  const hadPassword = !!initial?.hasPassword;
  const sslOptions = $derived(traits(form.driver).overHttp ? CH_SSL : SSL);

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
    jdbc = null;
    picked = null;
    if (traits(d).overHttp && !CH_SSL.some(([v]) => v === form.sslMode)) form.sslMode = 'disable';
    if (!traits(d).overHttp && traits(form.driver).overHttp && form.sslMode === 'disable') form.sslMode = 'prefer';
    form.driver = d;
    test = null;
  }

  /** Fills in the fields from the pasted address. */
  function pasteUrl() {
    const text = url.trim();
    const found = readAddress(text, form.driver);
    const other = !found && /^jdbc:/i.test(text) ? readJdbc(text, drivers.list) : null;
    if (found) {
      setDriver(found.driver);
      const { name, ...fields } = found.fields;
      Object.assign(form, fields);
      form.name ||= name ?? '';
      step = 'form';
      pane = 'main';
    } else if (other) {
      const c = choiceOf(all, other.driver.dialect, other.driver.id);
      if (c) pick(c);
      if (jdbc) jdbc.url = text;
      if (other.host) form.host = other.host;
      if (other.port) form.port = other.port;
      form.name ||= other.host ?? other.driver.name;
    } else {
      const text = /^jdbc:/i.test(url.trim())
        ? tr('Nenhum driver da lista reconhece esse endereço. Adicione o driver e tente de novo.', 'No driver in the list recognizes this address. Add the driver and try again.')
        : tr('Não reconheci esse endereço. Use algo como postgres://usuario@servidor:5432/banco', "Couldn't recognize this address. Use something like postgres://user@server:5432/database");
      test = { ok: false, text };
      return;
    }
    url = '';
    test = null;
  }

  function payload(): ConnectionConfig {
    const p: ConnectionConfig = { ...form, environment: form.environment || 'none', password: (!form.noPassword && form.password) || null, ssh: null, folder: form.folder?.trim() ?? '', project: form.project?.trim() ?? '', jdbc: jdbc ? $state.snapshot(jdbc) : null };
    if (p.jdbc && !p.jdbc.url?.trim()) p.jdbc.url = null;
    if (p.jdbc) p.jdbc.sources = p.jdbc.sources ?? [];
    if (p.jdbc) p.jdbc.kerberos = takesKerberos && kerberosOn ? { principal: kerberos.principal.trim(), keytab: kerberos.keytab.trim(), conf: kerberos.conf.trim() } : null;
    if (p.jdbc?.kerberos) Object.assign(p, { noPassword: true, password: null });
    p.ssl = useSsl && Object.values(ssl).some((f) => f.trim()) ? { ca: ssl.ca.trim(), cert: ssl.cert.trim(), key: ssl.key.trim() } : null;
    p.proxy = proxyOn && !isFile && !joined && proxy.host.trim() ? { ...proxy, host: proxy.host.trim(), port: proxy.port || (proxy.kind === 'http' ? 8080 : 1080), user: proxy.user.trim(), password: (proxy.user.trim() && proxy.password) || null } : null;
    if (sshOn && !isFile && !joined && ssh.host.trim()) {
      const key = sshAuth === 'key';
      p.ssh = {
        host: ssh.host.trim(),
        port: ssh.port || 22,
        user: ssh.user.trim(),
        password: sshAuth === 'password' ? ssh.password || null : null,
        keyFile: key ? ssh.keyFile?.trim() || null : null,
        passphrase: key ? ssh.passphrase || null : null,
        hostKey: ssh.hostKey,
        agent: sshAuth === 'agent',
        jump: jumpOn && ssh.jump?.host.trim() ? { ...ssh.jump, host: ssh.jump.host.trim(), port: ssh.jump.port || 22, user: ssh.jump.user.trim() } : null,
      };
    }
    if (!p.name.trim()) {
      const file = form.file?.split(/[\\/]/).pop();
      p.name = joined ? (jdbc!.sources ?? []).map((x) => x.alias).join(' + ') : (isFile ? file : form.database || (usesFields || !jdbc ? form.host : '')) || databaseLabel(p);
    }
    return p;
  }

  async function runTest() {
    testing = true;
    test = null;
    try {
      const info = await drivers.following(jdbc?.driver, () => rpc('testConnection', payload()));
      test = { ok: true, text: tr(`Conectou. ${info.version}`, `Connected. ${info.version}`) };
    } catch (e) {
      test = { ok: false, text: String((e as Error).message ?? e) };
    } finally {
      testing = false;
    }
  }

  let envMissing = $state(false);
  let envBox: HTMLElement | undefined = $state();
  async function save(connect: boolean) {
    if (!form.environment && isFile) form.environment = 'development';
    if (!form.environment) {
      envMissing = true;
      pane = 'main';
      await tick();
      envBox?.scrollIntoView({ block: 'nearest' });
      return envBox?.querySelector('button')?.focus();
    }
    saving = true;
    try {
      if (connect) await drivers.following(jdbc?.driver, async () => {});
      const saved = await connections.save(payload());
      ui.dialog = null;
      const live = connect && (await connections.connect(saved.id, (!form.noPassword && form.password) || undefined));
      // Joined databases are for queries: the editor is what comes next.
      if (live && joined && !editing) workspace.newSqlTab(saved.id);
    } catch (e) {
      test = { ok: false, text: String((e as Error).message ?? e) };
    } finally {
      saving = false;
    }
  }

  async function browse() {
    if (!isTauri) return;
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ multiple: false, directory: jdbc?.driver === 'csv', filters: jdbc ? undefined : [{ name: 'SQLite', extensions: ['db', 'sqlite', 'sqlite3', 'db3'] }, { name: tr('Todos', 'All'), extensions: ['*'] }] });
    if (typeof f === 'string') {
      form.file = f;
      if (!form.name) form.name = f.split(/[\\/]/).pop() ?? '';
    }
  }

  function close() {
    ui.dialog = null;
  }
  function onkey(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    if (query) query = '';
    else close();
  }
</script>

<svelte:window onkeydown={onkey} />


<div class="modal-backdrop" role="presentation" onclick={close}></div>
<div class="modal cd" role="dialog" aria-modal="true" aria-labelledby="cdtitle" style:--w="860px">
  {#if step === 'pick'}
    <DatabaseGallery {all} {test} bind:url onpick={pick} onjoin={pickTrevo} onpaste={pasteUrl} onclose={close} bind:query />
  {:else}
    <header>
      {#if !editing}<button type="button" class="btn icon ghost" aria-label={tr('Voltar para a lista de bancos', 'Back to the list of databases')} title={tr('Trocar de banco', 'Change database')} onclick={() => ((step = 'pick'), (test = null))}><span class="back"><Icon name="chevron" size={15} /></span></button>{/if}
      <DatabaseTile c={joined ? { name: 'Trevo', color: '#5ccf8e', driver: 'trevo', dialect: form.driver } : (current ?? { name: databaseLabel({ driver: form.driver, jdbc }), color: colorOf(jdbc?.driver, form.driver), driver: jdbc?.driver, dialect: form.driver })} big />
      <div class="ttl">
        <h2 id="cdtitle">{joined ? tr('Juntar bancos', 'Join databases') : (current?.name ?? databaseLabel({ driver: form.driver, jdbc }))}</h2>
        <small>{editing ? tr('Editar conexão', 'Edit connection') : tr('Nova conexão', 'New connection')}{joined ? ' · Trevo' : ''}</small>
      </div>
      <button class="btn icon ghost" aria-label={tr('Fechar', 'Close')} onclick={close}><Icon name="close" size={14} /></button>
    </header>
    <div class="tabs" role="tablist" aria-label={tr('Partes da conexão', 'Parts of the connection')}>
      {#each [['main', joined ? tr('Bancos', 'Databases') : tr('Conexão', 'Connection'), ''], ...(isFile || joined ? [] : [['ssh', tr('Túnel e proxy', 'Tunnel and proxy'), sshOn || proxyOn ? '•' : '']]), ...(jdbc && !joined ? [['driver', tr('Ajustes do driver', 'Driver settings'), setCount ? String(setCount) : '']] : []), ['more', tr('Organização e segurança', 'Organization and safety'), '']] as [id, label, mark] (id)}
        <button type="button" role="tab" aria-selected={pane === id} class:on={pane === id} onclick={() => (pane = id as Pane)}>{label}{#if mark}<b>{mark}</b>{/if}</button>
      {/each}
    </div>

    <form
      onsubmit={(e) => {
        e.preventDefault();
        void save(true);
      }}
    >
      <div class="body scroll-thin">
        {#if pane === 'main'}
          <div class="grid">
            <label class="full">
              <span>{tr('Nome', 'Name')}</span>
              <input class="input" bind:this={firstInput} bind:value={form.name} placeholder={joined ? tr('Vendas + Estoque', 'Sales + Stock') : tr('Produção, Local, Relatórios…', 'Production, Local, Reports…')} />
            </label>


            <div class="full envs" class:missing={envMissing} bind:this={envBox}>
              <span class="lbl">{tr('Ambiente', 'Environment')}</span>
              <div class="seg" role="radiogroup" aria-label={tr('Ambiente', 'Environment')}>
                {#each ENVIRONMENTS.filter((e) => e.color || editing) as e (e.id)}
                  <button type="button" role="radio" aria-checked={form.environment === e.id} class:on={form.environment === e.id} style:--e={e.color} onclick={() => ((form.environment = e.id as Environment), (envMissing = false))}>{#if e.color}<i></i>{/if}{e.label}</button>
                {/each}
              </div>
              {#if envMissing}<small class="ask" role="alert">{tr('Escolha o ambiente. Em produção, o Sonda pede confirmação antes de alterar.', 'Choose the environment. In production, Sonda asks for confirmation before changing anything.')}</small>{/if}
            </div>
            {#if form.environment === 'production'}<p class="full note"><Icon name="lock" size={13} />{tr('Em produção, o Sonda mostra o SQL e pede confirmação antes de cada alteração.', 'In production, Sonda shows the SQL and asks for confirmation before each change.')}</p>{/if}
            {#if joined && jdbc}
              <div class="full"><JoinEditor bind:sources={jdbc.sources} self={form.id} /></div>
            {:else}
              {#if isFile && !ownUrl}
                <label class="full">
                  <span>{jdbc?.driver === 'csv' ? tr('Pasta com os arquivos', 'Folder with the files') : tr('Arquivo', 'File')}</span>
                  <div class="row">
                    <input class="input mono" bind:value={form.file} placeholder={jdbc?.driver === 'csv' ? tr('/home/voce/planilhas', '/home/you/spreadsheets') : tr('/home/voce/dados/app.db', '/home/you/data/app.db')} required />
                    {#if isTauri}<button type="button" class="btn" onclick={browse}>{tr('Escolher…', 'Browse…')}</button>{/if}
                  </div>
                </label>
              {/if}
              {#if jdbc && (ownUrl || driver?.kind === 'url')}
                <label class="full">
                  <span>{tr('Endereço JDBC', 'JDBC address')}</span>
                  <input class="input mono" value={jdbc.url ?? driver?.url ?? ''} oninput={(e) => (jdbc!.url = e.currentTarget.value)} spellcheck="false" required />
                  <small class="hint">{tr('Não escreva a senha aqui: use o campo próprio, que é guardado com proteção.', "Don't write the password here: use its own field, which is stored safely.")}</small>
                </label>
              {/if}
              {#if !jdbc ? !isFile : usesFields}
                {#if !jdbc || driver?.url.includes('{host}')}<label class="host">
                  <span>{tr('Servidor', 'Server')}</span>
                  <input class="input mono" bind:value={form.host} required />
                </label>
                <label class="port">
                  <span>{tr('Porta', 'Port')}</span>
                  <input class="input mono" type="number" bind:value={form.port} min="1" max="65535" />
                </label>{/if}
                {#if !jdbc || driver?.url.includes('{database}')}
                  <label>
                    <span>{traits(form.driver).databaseWord()}</span>
                    <input class="input mono" bind:value={form.database} placeholder={jdbc ? (driver?.database ?? tr('opcional', 'optional')) : traits(form.driver).firstDatabase ?? tr('opcional', 'optional')} />
                  </label>
                {/if}
              {/if}
              {#if jdbc || !isFile}
                <label>
                  <span>{tr('Usuário', 'User')}</span>
                  <input class="input mono" bind:value={form.user} autocomplete="off" placeholder={takesKerberos && kerberosOn ? tr('o mesmo do Kerberos', 'the same as in Kerberos') : jdbc ? tr('se o banco pedir', 'if the database asks') : ''} />
                </label>
                {#if !(takesKerberos && kerberosOn)}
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
                {/if}
              {/if}
              {#if !jdbc && !isFile}
                <label class="full">
                  <span>SSL</span>
                  <select class="input" value={form.sslMode} onchange={(e) => setSsl(e.currentTarget.value)}>
                    {#each sslOptions as [v, l] (v)}<option value={v}>{l}</option>{/each}
                  </select>
                  {#if form.sslMode === 'verify-full' && (sshOn || proxyOn)}<small class="hint">{tr('Por um túnel ou proxy, só dá para verificar a autoridade.', 'Through a tunnel or proxy, only the authority can be verified.')}</small>{/if}
                </label>
                {#if useSsl}
                  <details class="full" open={Object.values(initial?.ssl ?? {}).some(Boolean)}>
                    <summary>{tr('Certificados próprios', 'Certificates of your own')}{#if ssl.ca || ssl.cert}<b>•</b>{/if}</summary>
                    <AccessFields bind:ssl client={!traits(form.driver).overHttp || form.sslMode !== 'disable'} />
                  </details>
                {/if}
              {/if}
              {#if takesKerberos}
                <label class="check full">
                  <input type="checkbox" bind:checked={kerberosOn} />
                  <span>{tr('Entrar com Kerberos', 'Log in with Kerberos')}<small>{tr('A conta da empresa, sem senha do banco.', "The company's account, with no database password.")}</small></span>
                </label>
                {#if kerberosOn}<AccessFields bind:kerberos />{/if}
              {/if}
              {#if jdbc && driver && driver.kind !== 'url'}
                <div class="full addr">
                  <span class="lbl">{tr('Endereço usado', 'Address used')}</span>
                  {#if !ownUrl}<code title={address}>{address}</code>{/if}
                  <button type="button" class="btn sm ghost" onclick={() => (jdbc!.url = ownUrl ? null : address)}>{ownUrl ? tr('Voltar aos campos', 'Back to the fields') : tr('Escrever o endereço', 'Write the address')}</button>
                </div>
              {/if}
              {#if jdbc && driver}
                <div class="full drv" class:ok={driver.installed && drivers.java}>
                  <Icon name={driver.installed && drivers.java ? 'check' : 'download'} size={15} />
                  {#if download}
                    <span class="grow">{tr('Baixando o driver…', 'Downloading the driver…')} {#if download.total}{megabytes(download.done)} / {megabytes(download.total)}{/if}<progress max={download.total || 1} value={download.done}></progress></span>
                  {:else if driver.installed && drivers.java}
                    <span class="grow">{driver.bundled ? tr(`O ${driver.name} já vem com o Sonda, rodando no Java ${drivers.java.version}`, `${driver.name} comes with Sonda, running on Java ${drivers.java.version}`) : tr(`Driver pronto, rodando no Java ${drivers.java.version}`, `Driver ready, running on Java ${drivers.java.version}`)}</span>
                  {:else}
                    <span class="grow">{driver.bundled ? tr(`O ${driver.name} já vem com o Sonda; falta o Java.`, `${driver.name} comes with Sonda; Java is missing.`) : driver.installed ? tr('O driver está aqui; falta o Java.', 'The driver is here; Java is missing.') : driver.custom ? tr('O Sonda baixa o driver na primeira conexão', 'Sonda downloads the driver on the first connection') : tr('O Sonda baixa o driver oficial na primeira conexão', 'Sonda downloads the official driver on the first connection')}{#if missing} ({megabytes(missing)}){/if}{#if !drivers.java}. {tr('O Java vem junto, só para o Sonda (cerca de 45 MB).', 'Java comes along, only for Sonda (about 45 MB).')}{/if}</span>
                    <button type="button" class="btn sm" onclick={() => drivers.install(driver.id).catch((e) => (test = { ok: false, text: String(e.message ?? e) }))}>{tr('Baixar agora', 'Download now')}</button>
                  {/if}
                </div>
              {/if}
            {/if}
          </div>
        {:else if pane === 'ssh'}
          <TunnelPane bind:ssh bind:sshOn bind:sshAuth bind:jumpOn bind:proxy bind:proxyOn user={form.user} {hadSshSecret} hadProxySecret={!!initial?.hasProxySecret} />
        {:else if pane === 'driver' && jdbc}
          <DriverPane bind:jdbc bind:settings />
        {:else}
          <MorePane bind:form {joined} />
        {/if}

        {#if test}
          <div class="test" class:ok={test.ok} {@attach (el) => { if (test) el.scrollIntoView({ block: 'nearest' }); }}><Icon name={test.ok ? 'check' : 'warn'} size={15} /><span>{test.text}</span></div>
        {/if}
        {#if isDemo}<p class="demo">{tr('Este protótipo usa dados de exemplo, então o teste e o salvamento são simulados.', 'This prototype uses sample data, so testing and saving are simulated.')}</p>{/if}
      </div>

      <footer class="bar">
        <button type="button" class="btn ghost" disabled={testing} onclick={runTest}><Icon name="plug" size={14} />{testing ? (download ? tr('Baixando o driver…', 'Downloading the driver…') : tr('Testando…', 'Testing…')) : tr('Testar', 'Test')}</button>
        <span class="grow"></span>
        <button type="button" class="btn" disabled={saving} onclick={() => save(false)}>{tr('Salvar', 'Save')}</button>
        <button type="submit" class="btn primary" disabled={saving}>{saving && download ? tr('Baixando o driver…', 'Downloading the driver…') : tr('Salvar e conectar', 'Save and connect')}</button>
      </footer>
    </form>
  {/if}
</div>

<style>
  .envs .ask {
    display: block;
    margin-top: 6px;
    color: var(--red);
  }
  .envs.missing .seg {
    border-color: var(--red);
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
  @keyframes open {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  summary {
    cursor: pointer;
    color: var(--muted);
    font-size: 12.5px;
  }
  summary b {
    margin-left: 6px;
    color: var(--accent);
  }
  details[open] summary {
    margin-bottom: 14px;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
  }
  .full {
    grid-column: 1 / -1;
  }
  .grid > label:not(.check) {
    display: grid;
    gap: 5px;
  }
  .grid > label > span:first-child {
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
  .grow {
    flex: 1;
  }
  .mono {
    font-family: var(--mono);
  }
  .cd {
    display: flex;
    flex-direction: column;
    height: min(660px, calc(100vh - 40px));
    padding: 0;
    overflow: hidden;
  }
  .cd > header {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 0;
    padding: 14px 16px 12px 20px;
  }
  .cd > header h2 {
    margin: 0;
    white-space: nowrap;
  }
  .ttl {
    flex: 1;
  }
  .ttl small {
    color: var(--muted);
    font-size: 12px;
  }
  .back {
    display: grid;
    transform: rotate(180deg);
  }
  .cd form {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-height: 0;
    padding: 0;
  }
  .cd .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 18px 20px;
  }
  .tabs {
    display: flex;
    gap: 2px;
    padding: 0 14px;
    border-bottom: 1px solid var(--line);
    overflow-x: auto;
  }
  .tabs button {
    all: unset;
    padding: 8px 10px 9px;
    font-size: 13px;
    color: var(--muted);
    cursor: pointer;
    white-space: nowrap;
    border-bottom: 2px solid transparent;
  }
  .tabs button:hover {
    color: var(--ink);
  }
  .tabs button.on {
    color: var(--ink);
    border-color: var(--accent);
  }
  .tabs button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .tabs b {
    margin-left: 6px;
    font-size: 11px;
    color: var(--accent);
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 12px 16px;
    border-top: 1px solid var(--line);
    background: var(--panel);
  }
  .lbl {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .hint {
    color: var(--muted);
    font-size: 11.5px;
  }
  .addr {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .addr code {
    flex: 1;
    font: 12px var(--mono);
    color: var(--ink-2);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .drv {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    font-size: 12.5px;
    color: var(--ink-2);
  }
  .drv :global(svg) {
    flex: none;
    color: var(--accent);
  }
  .drv.ok :global(svg) {
    color: var(--green);
  }
  progress {
    display: block;
    width: 100%;
    height: 4px;
    margin-top: 6px;
    accent-color: var(--accent);
  }
  .envs {
    display: grid;
    gap: 5px;
  }
  .envs .seg i {
    display: inline-block;
    width: 7px;
    height: 7px;
    margin-right: 6px;
    border-radius: 50%;
    background: var(--e);
  }
  .note {
    display: flex;
    gap: 7px;
    align-items: center;
    margin: 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  @media (max-width: 620px) {
    .grid {
      grid-template-columns: 1fr;
    }
    .bar {
      flex-wrap: wrap;
    }
  }
</style>
