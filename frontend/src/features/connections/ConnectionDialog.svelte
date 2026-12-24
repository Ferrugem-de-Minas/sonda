<script lang="ts">
  import { tick } from 'svelte';
  import { focus } from '../../lib/focus';
  import { tr } from '../../lib/i18n';
  import { app } from '../../state/app.svelte';
  import { rpc, isTauri, isDemo } from '../../api';
  import type { ConnectionConfig, Dialect, SavedConnection } from '../../api/types';
  import type { SshConfig } from '../../api/generated/SshConfig';
  import type { SecretStorage } from '../../api/generated/SecretStorage';
  import type { DriverProperty } from '../../api/generated/DriverProperty';
  import type { Environment } from '../../api/generated/Environment';
  import type { ProxyConfig } from '../../api/generated/ProxyConfig';
  import type { JdbcConfig } from '../../api/generated/JdbcConfig';
  import { DEFAULT_PORT, badge, databaseLabel, overJdbc } from '../../lib/dialects.svelte';
  import { drivers, megabytes } from '../../state/drivers.svelte';
  import { GROUPS, choiceOf, choices, colorOf, type Choice } from './databases';
  import { ENVIRONMENTS } from './environments';
  import Icon from '../../components/Icon.svelte';
  import AccessFields from './AccessFields.svelte';
  import JoinEditor from './JoinEditor.svelte';

  // Where a remembered password goes: the system keychain or the file.
  let vault = $state<SecretStorage | null>(null);
  rpc('secretStorage', {}).then((v) => (vault = v), () => {});

  let { config }: { config: Partial<SavedConnection> | null } = $props();

  const KERBEROS = ['postgresql', 'oracle', 'sqlserver', 'db2', 'hive', 'spark', 'trino', 'presto', 'yugabyte', 'opengauss', 'greenplum'];
  const COLORS = ['#6273f2', '#4fc1c6', '#f7e463', '#ef5a3c', '#5ccf8e', '#c084fc', '#f59e0b', null];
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
    folder: initial?.folder ?? '',
    project: initial?.project ?? app.project,
    // A new connection has none until it is chosen; a file of this computer hardly is production.
    environment: (initial?.environment && (initial.id || initial.environment !== 'none') ? initial.environment : initial?.id ? 'none' : initial?.driver === 'sqlite' ? 'development' : '') as Environment,
    initSql: initial?.initSql ?? '',
    keepAlive: initial?.keepAlive ?? false,
    manualCommit: initial?.manualCommit ?? null,
  });

  drivers.load().catch((e) => (test = { ok: false, text: String((e as Error).message ?? e) }));
  // The JDBC side, kept apart so that changing the database and back keeps it.
  // svelte-ignore state_referenced_locally
  let jdbc = $state<JdbcConfig | null>(initial?.jdbc ? { ...initial.jdbc, properties: { ...initial.jdbc.properties }, sources: (initial.jdbc.sources ?? []).map((x) => ({ ...x })) } : null);
  const driver = $derived(drivers.get(jdbc?.driver));
  const joined = $derived(jdbc?.driver === 'trevo');
  const isFile = $derived(jdbc ? driver?.kind === 'file' : form.driver === 'sqlite');
  const all = $derived(choices(drivers.list));
  let picked = $state<Choice | null>(null);
  const current = $derived(picked ?? choiceOf(all, form.driver, jdbc?.driver) ?? null);

  /** The gallery comes first for a new connection. */
  // svelte-ignore state_referenced_locally
  let step = $state<'pick' | 'form'>(initial?.id || initial?.driver || initial?.jdbc ? 'form' : 'pick');
  type Pane = 'main' | 'ssh' | 'driver' | 'more';
  let pane = $state<Pane>('main');
  let query = $state('');
  const found = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return q ? all.filter((c) => `${c.name} ${c.words ?? ''} ${c.driver ?? ''}`.toLowerCase().includes(q)) : all;
  });
  const folders = $derived([...new Set(app.connections.map((c) => c.folder ?? '').filter(Boolean))].sort());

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

  // ---- driver settings
  let settings = $state<DriverProperty[] | null>(null);
  let propsBusy = $state(false);
  let propsError = $state('');
  let propFilter = $state('');
  let onlySet = $state(false);
  async function loadProperties() {
    if (!jdbc) return;
    const id = jdbc.driver;
    propsBusy = true;
    propsError = '';
    try {
      const list = await drivers.following(id, () => rpc('driverProperties', { id }));
      if (jdbc?.driver === id) settings = list;
    } catch (e) {
      propsError = String((e as Error).message ?? e);
    } finally {
      propsBusy = false;
    }
  }
  $effect(() => {
    void jdbc?.driver;
    settings = null;
  });
  const shownProps = $derived.by(() => {
    if (!jdbc) return [];
    const list = [...(settings ?? [])];
    for (const name of Object.keys(jdbc.properties)) if (!list.some((p) => p.name === name)) list.unshift({ name, required: false });
    const q = propFilter.trim().toLowerCase();
    return list.filter((p) => (!q || `${p.name} ${p.description ?? ''}`.toLowerCase().includes(q)) && (!onlySet || jdbc!.properties[p.name] != null));
  });
  const setCount = $derived(Object.values(jdbc?.properties ?? {}).filter((v) => v !== '').length);
  let newProp = $state('');
  function setProp(name: string, value: string, standard?: string | null) {
    if (!jdbc) return;
    if (value === '' || value === standard) delete jdbc.properties[name];
    else jdbc.properties[name] = value;
  }
  function addProp() {
    const name = newProp.trim();
    if (!name || !jdbc) return;
    jdbc.properties[name] ??= '';
    newProp = '';
  }
  const secretName = (n: string) => /pass|secret|token|pwd|private.?key|credential/i.test(n);

  /** The address the driver will get, without the password. */
  const address = $derived.by(() => {
    if (!jdbc || !driver) return '';
    const fields: Record<string, string> = { host: form.host.trim(), port: String(form.port ?? driver.port ?? ''), database: form.database.trim(), file: (form.file ?? '').trim() };
    const fill = (t: string) => t.replace(/\{(host|port|database|file)\}/g, (_, k) => fields[k]);
    return fill(driver.url.replace(/\[([^\]]*)\]/g, (_, part: string) => ([...part.matchAll(/\{(\w+)\}/g)].every((m) => fields[m[1]]) ? part : '')));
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
    jdbc = null;
    picked = null;
    if (d === 'clickhouse' && !CH_SSL.some(([v]) => v === form.sslMode)) form.sslMode = 'disable';
    if (d !== 'clickhouse' && form.driver === 'clickhouse' && form.sslMode === 'disable') form.sslMode = 'prefer';
    form.driver = d;
    test = null;
  }

  /** `jdbc:…`: finds the driver by the start of its address and keeps the address as typed. */
  function pasteJdbc(text: string) {
    const d = drivers.list.find((x) => {
      const start = x.url.split(/[[{]/)[0];
      return start.length > 5 && text.toLowerCase().startsWith(start.toLowerCase().replace(/\/\/$/, ''));
    });
    const native = /^jdbc:(postgresql|mysql|mariadb|clickhouse|sqlite):(.*)$/i.exec(text);
    if (native) {
      url = native[1].toLowerCase() === 'sqlite' ? `sqlite://${native[2]}` : `${native[1]}:${native[2]}`;
      const params = new URL(url).searchParams;
      pasteUrl();
      if (params.get('user')) form.user = params.get('user')!;
      if (params.get('password')) form.password = params.get('password')!;
      return true;
    }
    if (!d) return false;
    const c = choiceOf(all, d.dialect, d.id);
    if (c) pick(c);
    if (jdbc) jdbc.url = text;
    const at = /\/\/([^:/;?@]+)(?::(\d+))?/.exec(text) ?? /@([^:/;?@]+):(\d+)/.exec(text);
    if (at) {
      form.host = at[1];
      if (at[2]) form.port = Number(at[2]);
    }
    if (!form.name) form.name = at?.[1] ?? d.name;
    return true;
  }

  // postgres://user:pass@host:5432/db?sslmode=require
  function pasteUrl() {
    try {
      if (/^jdbc:/i.test(url.trim())) {
        if (!pasteJdbc(url.trim())) {
          test = { ok: false, text: tr('Nenhum driver da lista reconhece esse endereço. Adicione o driver e tente de novo.', 'No driver in the list recognizes this address. Add the driver and try again.') };
          return;
        }
        url = '';
        return;
      }
      const u = new URL(url.trim());
      const scheme = u.protocol.replace(':', '');
      // ClickHouse: clickhouse://, or the HTTP address itself (http://host:8123).
      const chHttp = /^https?$/.test(scheme) && (form.driver === 'clickhouse' || /^(8123|8443)$/.test(u.port) || /clickhouse/i.test(u.hostname));
      const d: Dialect | null = /^postgres(ql)?$/.test(scheme)
        ? 'postgres'
        : /^(mysql|mariadb|singlestore)$/.test(scheme)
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
      step = 'form';
      pane = 'main';
    } catch {
      test = { ok: false, text: tr('Não reconheci esse endereço. Use algo como postgres://usuario@servidor:5432/banco', "Couldn't recognize this address. Use something like postgres://user@server:5432/database") };
    }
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
      const saved = await app.saveConnection(payload());
      app.dialog = null;
      const live = connect && (await app.connect(saved.id, (!form.noPassword && form.password) || undefined));
      // Joined databases are for queries: the editor is what comes next.
      if (live && joined && !editing) app.newSqlTab(saved.id);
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
    if (e.key !== 'Escape') return;
    if (query) query = '';
    else close();
  }
</script>

<svelte:window onkeydown={onkey} />

{#snippet tile(c: { name: string; color: string; driver?: string; dialect: Dialect }, big = false)}
  <span class="tile" class:big style:--c={c.color} aria-hidden="true">{c.driver ? badge({ driver: c.dialect, jdbc: { driver: c.driver } }) : /^(PostgreSQL|ClickHouse)$/.test(c.name) ? badge({ driver: c.dialect }) : c.name.replace(/^(amazon|google|apache) /i, '').slice(0, 2).toUpperCase()}</span>
{/snippet}

<div class="modal-backdrop" role="presentation" onclick={close}></div>
<div class="modal cd" role="dialog" aria-modal="true" aria-labelledby="cdtitle" style:--w="860px">
  {#if step === 'pick'}
    <header>
      <h2 id="cdtitle">{tr('Nova conexão', 'New connection')}</h2>
      <div class="search">
        <Icon name="search" size={14} />
        <input class="input" use:focus placeholder={tr('Qual é o banco?', 'Which database?')} aria-label={tr('Procurar banco', 'Search databases')} bind:value={query} onkeydown={(e) => e.key === 'Enter' && found[0] && pick(found[0])} />
      </div>
      <button class="btn icon ghost" aria-label={tr('Fechar', 'Close')} onclick={close}><Icon name="close" size={14} /></button>
    </header>
    <div class="body scroll-thin gallery">
      {#if !query}
        <div class="feature">
          <button type="button" class="join" onclick={pickTrevo}>
            <span class="tiles" aria-hidden="true"><i style:--c="#5b8fd6">PG</i><i style:--c="#e0563f">OR</i><i style:--c="#5ccf8e">CSV</i></span>
            <span><b>{tr('Juntar bancos diferentes', 'Join different databases')}</b><small>{tr('Um SELECT com JOIN entre PostgreSQL, Oracle, planilhas e qualquer outra conexão sua.', 'One SELECT with a JOIN between PostgreSQL, Oracle, spreadsheets and any other connection of yours.')}</small></span>
            <Icon name="chevron" size={15} />
          </button>
        </div>
      {/if}
      {#each GROUPS as g (g.id)}
        {@const list = found.filter((c) => c.group === g.id)}
        {#if list.length}
          <h3>{g.label}</h3>
          <div class="cards">
            {#each list as c (c.key)}
              <button type="button" class="card" onclick={() => pick(c)}>
                {@render tile(c)}
                <span class="cname">{c.name}{#if c.hint}<small>{c.hint}</small>{/if}</span>
              </button>
            {/each}
          </div>
        {/if}
      {/each}
      {#if !found.length}
        <p class="none">{tr(`Nenhum banco chamado “${query}” na lista. Se ele tem um driver JDBC, dá para adicionar.`, `No database called “${query}” in the list. If it has a JDBC driver, you can add it.`)}</p>
        <button type="button" class="btn" onclick={() => (app.dialog = { kind: 'drivers', add: true, name: query })}><Icon name="plus" size={14} />{tr('Adicionar driver JDBC', 'Add JDBC driver')}</button>
      {/if}
    </div>
    {#if test}<div class="test inset"><Icon name="warn" size={15} />{test.text}</div>{/if}
    <footer class="bar">
      <div class="urlrow">
        <input class="input mono" placeholder={tr('Ou cole um endereço: postgres://… ou jdbc:…', 'Or paste an address: postgres://… or jdbc:…')} bind:value={url} onkeydown={(e) => e.key === 'Enter' && (e.preventDefault(), pasteUrl())} aria-label={tr('Endereço de conexão', 'Connection address')} />
        <button type="button" class="btn" disabled={!url.trim()} onclick={pasteUrl}>{tr('Preencher', 'Fill in')}</button>
      </div>
      <button type="button" class="btn ghost" onclick={() => (app.dialog = { kind: 'importConnections' })}><Icon name="download" size={14} />{tr('Trazer do DBeaver', 'Bring from DBeaver')}</button>
      <button type="button" class="btn ghost" onclick={() => (app.dialog = { kind: 'drivers' })}><Icon name="plug" size={14} />{tr('Drivers', 'Drivers')}</button>
    </footer>
  {:else}
    <header>
      {#if !editing}<button type="button" class="btn icon ghost" aria-label={tr('Voltar para a lista de bancos', 'Back to the list of databases')} title={tr('Trocar de banco', 'Change database')} onclick={() => ((step = 'pick'), (test = null))}><span class="back"><Icon name="chevron" size={15} /></span></button>{/if}
      {@render tile(joined ? { name: 'Trevo', color: '#5ccf8e', driver: 'trevo', dialect: form.driver } : (current ?? { name: databaseLabel({ driver: form.driver, jdbc }), color: colorOf(jdbc?.driver, form.driver), driver: jdbc?.driver, dialect: form.driver }), true)}
      <div class="ttl">
        <h2 id="cdtitle">{joined ? tr('Juntar bancos', 'Join databases') : (current?.name ?? databaseLabel({ driver: form.driver, jdbc }))}</h2>
        <small>{editing ? tr('Editar conexão', 'Edit connection') : tr('Nova conexão', 'New connection')}{joined ? ' · Trevo' : ''}</small>
      </div>
      <button class="btn icon ghost" aria-label={tr('Fechar', 'Close')} onclick={close}><Icon name="close" size={14} /></button>
    </header>
    <div class="tabs" role="tablist" aria-label={tr('Partes da conexão', 'Parts of the connection')}>
      {#each [['main', joined ? tr('Bancos', 'Databases') : tr('Conexão', 'Connection'), ''], ...(isFile || joined ? [] : [['ssh', tr('Túnel e proxy', 'Tunnel and proxy'), sshOn || proxyOn ? '•' : '']]), ...(jdbc && !joined ? [['driver', tr('Ajustes do driver', 'Driver settings'), setCount ? String(setCount) : '']] : []), ['more', tr('Organização e segurança', 'Organization and safety'), '']] as [id, label, mark] (id)}
        <button type="button" role="tab" aria-selected={pane === id} class:on={pane === id} onclick={() => ((pane = id as Pane), id === 'driver' && !settings && loadProperties())}>{label}{#if mark}<b>{mark}</b>{/if}</button>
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
                    <span>{form.driver === 'oracle' ? tr('Serviço', 'Service') : tr('Banco', 'Database')}</span>
                    <input class="input mono" bind:value={form.database} placeholder={jdbc ? (driver?.database ?? tr('opcional', 'optional')) : form.driver === 'postgres' ? 'postgres' : form.driver === 'clickhouse' ? 'default' : tr('opcional', 'optional')} />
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
                    <AccessFields bind:ssl client={form.driver !== 'clickhouse' || form.sslMode !== 'disable'} />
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
          <div class="grid">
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
                  <button type="button" role="radio" aria-checked={sshAuth === 'agent'} class:on={sshAuth === 'agent'} onclick={() => (sshAuth = 'agent')}>{tr('Agente SSH', 'SSH agent')}</button>
                </div>
                {#if sshAuth === 'password'}
                  <label class="full">
                    <span>{tr('Senha SSH', 'SSH password')}</span>
                    <input class="input mono" type="password" bind:value={ssh.password} autocomplete="new-password" placeholder={hadSshSecret ? tr('Deixe em branco para manter a salva', 'Leave blank to keep the saved one') : ''} />
                  </label>
                {:else if sshAuth === 'agent'}
                  <p class="full hint">{tr('Usa as chaves já carregadas no agente deste computador (ssh-agent, 1Password, KeePassXC…).', 'Uses the keys already loaded in this computer\'s agent (ssh-agent, 1Password, KeePassXC…).')}</p>
                {:else}
                  <label class="full">
                    <span>{tr('Arquivo da chave', 'Key file')}</span>
                    <div class="row">
                      <input class="input mono" bind:value={ssh.keyFile} placeholder="~/.ssh/id_ed25519" required />
                      {#if isTauri}<button type="button" class="btn" onclick={browseKey}>{tr('Escolher…', 'Browse…')}</button>{/if}
                    </div>
                  </label>
                  <label class="full">
                    <span>{tr('Senha da chave', 'Key password')}</span>
                    <input class="input mono" type="password" bind:value={ssh.passphrase} autocomplete="new-password" placeholder={hadSshSecret ? tr('Deixe em branco para manter a salva', 'Leave blank to keep the saved one') : tr('Só se a chave tiver uma', 'Only if the key has one')} />
                  </label>
                {/if}
                <label class="check full">
                  <input type="checkbox" bind:checked={jumpOn} />
                  <span>{tr('Passar antes por outro servidor SSH', 'Go through another SSH server first')}<small>{tr('Com a mesma senha, chave ou agente.', 'With the same password, key or agent.')}</small></span>
                </label>
                {#if jumpOn && ssh.jump}
                  <label><span>{tr('Primeiro servidor', 'First server')}</span><input class="input mono" bind:value={ssh.jump.host} required /></label>
                  <label><span>{tr('Porta', 'Port')}</span><input class="input mono" type="number" bind:value={ssh.jump.port} min="1" max="65535" /></label>
                  <label class="full"><span>{tr('Usuário nele', 'User on it')}</span><input class="input mono" bind:value={ssh.jump.user} autocomplete="off" placeholder={tr('o mesmo', 'the same')} /></label>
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
            <label class="check full">
              <input type="checkbox" bind:checked={proxyOn} />
              <span>{tr('Sair por um proxy', 'Go out through a proxy')}<small>{sshOn ? tr('O servidor SSH é alcançado pelo proxy.', 'The SSH server is reached through the proxy.') : tr('Para redes em que só o proxy chega ao banco.', 'For networks where only the proxy reaches the database.')}</small></span>
            </label>
            {#if proxyOn}<AccessFields bind:proxy hadSecret={!!initial?.hasProxySecret} />{/if}
          </div>
        {:else if pane === 'driver' && jdbc}
          <div class="pbar">
            <input class="input" placeholder={tr('Procurar ajuste', 'Search settings')} aria-label={tr('Procurar ajuste', 'Search settings')} bind:value={propFilter} />
            <label class="mini"><input type="checkbox" bind:checked={onlySet} />{tr('Só os alterados', 'Only the changed ones')}</label>
            <span class="grow"></span>
            <input class="input mono np" placeholder={tr('outro ajuste', 'another setting')} aria-label={tr('Nome de outro ajuste', 'Name of another setting')} bind:value={newProp} onkeydown={(e) => e.key === 'Enter' && (e.preventDefault(), addProp())} />
            <button type="button" class="btn icon" aria-label={tr('Adicionar ajuste', 'Add setting')} disabled={!newProp.trim()} onclick={addProp}><Icon name="plus" size={14} /></button>
          </div>
          {#if propsBusy}<p class="none">{tr('Perguntando ao driver quais ajustes ele aceita…', 'Asking the driver which settings it accepts…')}{#if download?.total} {megabytes(download.done)} / {megabytes(download.total)}{/if}</p>
          {:else if propsError}<div class="test"><Icon name="warn" size={15} />{propsError}<button type="button" class="btn sm" onclick={loadProperties}>{tr('Tentar de novo', 'Try again')}</button></div>
          {:else if !shownProps.length}<p class="none">{propFilter || onlySet ? tr('Nenhum ajuste assim.', 'No setting like that.') : tr('Este driver não informa os ajustes que aceita; escreva o nome acima.', "This driver doesn't say which settings it accepts; write the name above.")}</p>{/if}
          <div class="props">
            {#each shownProps as p (p.name)}
              {@const v = jdbc.properties[p.name]}
              <label class:set={v != null}>
                <span class="mono">{p.name}{#if p.required}<em>{tr('obrigatório', 'required')}</em>{/if}</span>
                {#if p.choices?.length && !secretName(p.name)}
                  <select class="input mono" value={v ?? p.value ?? ''} onchange={(e) => setProp(p.name, e.currentTarget.value, p.value)}>
                    {#if !p.value}<option value=""></option>{/if}
                    {#each p.choices as o (o)}<option value={o}>{o}</option>{/each}
                  </select>
                {:else}
                  <input class="input mono" type={secretName(p.name) ? 'password' : 'text'} autocomplete="off" spellcheck="false" value={v ?? ''} placeholder={p.value ?? ''} oninput={(e) => setProp(p.name, e.currentTarget.value, null)} />
                {/if}
                {#if p.description}<small title={p.description}>{p.description}</small>{/if}
              </label>
            {/each}
          </div>
        {:else}
          <div class="grid">
            <label>
              <span>{tr('Projeto', 'Project')}</span>
              <input class="input" list="cdprojects" bind:value={form.project} placeholder={tr('nenhum', 'none')} />
              <datalist id="cdprojects">{#each app.projects as p (p)}<option value={p}></option>{/each}</datalist>
            </label>
            <label>
              <span>{tr('Pasta', 'Folder')}</span>
              <input class="input" list="cdfolders" bind:value={form.folder} placeholder={tr('Cliente/Projeto', 'Client/Project')} />
              <datalist id="cdfolders">{#each folders as f (f)}<option value={f}></option>{/each}</datalist>
            </label>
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

            {#if form.driver !== 'clickhouse'}
              <label>
                <span>{tr('Alterações em editores novos', 'Changes in new editors')}</span>
                <select class="input" value={form.manualCommit === null ? '' : String(form.manualCommit)} onchange={(e) => (form.manualCommit = e.currentTarget.value === '' ? null : e.currentTarget.value === 'true')}>
                  <option value="">{tr('Como nas preferências', 'As in the preferences')}</option>
                  <option value="false">{tr('Valem na hora', 'Take effect at once')}</option>
                  <option value="true">{tr('Esperam eu confirmar', 'Wait for me to commit')}</option>
                </select>
              </label>
            {/if}
            {#if ['postgres', 'mysql', 'oracle', 'sqlserver'].includes(form.driver)}
              <label class="check full">
                <input type="checkbox" bind:checked={form.keepAlive} />
                <span>{tr('Manter as sessões ativas', 'Keep the sessions alive')}<small>{tr('Fala com o servidor a cada minuto. Para redes e VPNs que derrubam conexões paradas.', 'Speaks to the server every minute. For networks and VPNs that drop quiet connections.')}</small></span>
              </label>
            {/if}
            {#if !joined}
              <label class="full">
                <span>{tr('SQL ao conectar', 'SQL when connecting')}</span>
                <textarea class="input mono" rows="3" bind:value={form.initSql} spellcheck="false" placeholder={form.driver === 'postgres' ? "SET search_path TO vendas;" : ''}></textarea>
                <small class="hint">{tr('Roda no começo de cada sessão que o Sonda abre neste banco.', 'Runs at the start of every session Sonda opens in this database.')}</small>
              </label>
            {/if}
          </div>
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
  .ssh > label:not(.check) {
    display: grid;
    gap: 5px;
  }
  .ssh > label:not(.check) > span:first-child {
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
  .urlrow {
    display: flex;
    gap: 8px;
    flex: 1;
  }
  .urlrow input {
    flex: 1;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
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
  .search {
    flex: 1;
    position: relative;
  }
  .search :global(svg) {
    position: absolute;
    left: 11px;
    top: 9px;
    color: var(--faint);
  }
  .search .input {
    width: 100%;
    padding-left: 32px;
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
  .gallery {
    border-top: 1px solid var(--line);
  }
  .gallery h3 {
    margin: 18px 0 8px;
    font: 600 12.5px var(--font);
    color: var(--muted);
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(186px, 1fr));
    gap: 8px;
  }
  .card,
  .join {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 9px 11px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--panel-2);
    cursor: pointer;
    transition: border-color 0.12s, background 0.12s;
  }
  .card:hover,
  .join:hover {
    border-color: var(--accent);
    background: var(--panel-3);
  }
  .card:focus-visible,
  .join:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .cname {
    font-weight: 600;
    font-size: 13px;
    line-height: 1.25;
  }
  .cname small,
  .join small {
    display: block;
    font-weight: 400;
    font-size: 11.5px;
    color: var(--muted);
    margin-top: 2px;
  }
  .tile,
  .tiles i {
    flex: none;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 8px;
    font: 700 11.5px var(--mono);
    font-style: normal;
    color: color-mix(in srgb, var(--c) 72%, var(--ink));
    background: color-mix(in srgb, var(--c) 20%, var(--panel));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--c) 45%, transparent);
  }
  .tile.big {
    width: 38px;
    height: 38px;
    font-size: 13px;
  }
  .join {
    width: 100%;
    padding: 13px 16px;
    gap: 16px;
    background: linear-gradient(100deg, color-mix(in srgb, #5ccf8e 14%, var(--panel-2)), var(--panel-2) 62%);
  }
  .join > span:nth-child(2) {
    flex: 1;
  }
  .join small {
    font-size: 12.5px;
  }
  .tiles {
    display: flex;
  }
  .tiles i + i {
    margin-left: -7px;
  }
  .tiles i {
    background: color-mix(in srgb, var(--c) 26%, var(--panel));
  }
  .none {
    color: var(--muted);
    font-size: 13px;
    margin: 6px 0 12px;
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
  .inset {
    margin: 0 20px 12px;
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
  textarea.input {
    height: auto;
    padding: 8px 10px;
    resize: vertical;
  }
  .pbar {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
  }
  .pbar .mini {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
    white-space: nowrap;
  }
  .np {
    width: 170px;
  }
  .props {
    display: grid;
  }
  .props label {
    display: grid;
    grid-template-columns: minmax(150px, 2fr) 3fr;
    gap: 3px 14px;
    align-items: center;
    padding: 7px 0;
    border-top: 1px solid color-mix(in srgb, var(--line) 60%, transparent);
    font-size: 12.5px;
  }
  .props label > span {
    overflow-wrap: anywhere;
  }
  .props label.set > span {
    color: var(--accent);
  }
  .props em {
    margin-left: 8px;
    font: 11px var(--font);
    color: var(--red);
  }
  .props small {
    grid-column: 1 / -1;
    color: var(--muted);
    font-size: 11.5px;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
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
