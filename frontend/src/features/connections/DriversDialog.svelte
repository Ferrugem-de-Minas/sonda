<script lang="ts">
  import { focus } from '../../lib/focus';
  import { tr } from '../../lib/i18n';
  import { isTauri, rpc } from '../../api';
  import type { Dialect } from '../../api/types';
  import type { DriverKind } from '../../api/generated/DriverKind';
  import type { DriverStatus } from '../../api/generated/DriverStatus';
  import type { JdbcDriver } from '../../api/generated/JdbcDriver';
  import { badge } from '../../lib/dialects.svelte';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import { drivers, megabytes } from '../../state/drivers.svelte';
  import Icon from '../../components/Icon.svelte';
  import { colorOf } from './databases';

  let { add = false, name = '' }: { add?: boolean; name?: string } = $props();

  let query = $state('');
  let error = $state('');
  let busy = $state(false);
  const fail = (e: unknown) => (error = String((e as Error).message ?? e));
  drivers.load().catch(fail);

  const blank = (): JdbcDriver => ({ id: '', name: '', dialect: 'ansi', kind: 'server', class: '', url: '', port: null, database: null, files: [], custom: true });
  // svelte-ignore state_referenced_locally
  let form = $state<JdbcDriver | null>(add ? { ...blank(), name } : null);
  let classes = $state<string[]>([]);
  let file = $state('');

  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const list = drivers.list.filter((d) => !q || `${d.name} ${d.class}`.toLowerCase().includes(q));
    const rank = (d: DriverStatus) => (d.custom ? 0 : d.id === 'trevo' ? 1 : d.installed ? 2 : 3);
    return [...list].sort((a, b) => rank(a) - rank(b));
  });
  const users = (id: string) => connections.all.filter((c) => c.jdbc?.driver === id);

  const DIALECTS: { id: Dialect; label: string }[] = [
    { id: 'ansi', label: tr('Padrão ("nome", FETCH FIRST)', 'Standard ("name", FETCH FIRST)') },
    { id: 'hive', label: tr('Estilo Hive/Spark (`nome`, LIMIT)', 'Hive/Spark style (`name`, LIMIT)') },
    { id: 'oracle', label: 'Oracle' },
    { id: 'sqlserver', label: 'SQL Server / Sybase' },
  ];
  const KINDS: { id: DriverKind; label: string }[] = [
    { id: 'server', label: tr('Um servidor (endereço e porta)', 'A server (address and port)') },
    { id: 'file', label: tr('Um arquivo ou pasta', 'A file or folder') },
    { id: 'url', label: tr('Um endereço escrito por inteiro', 'An address written in full') },
  ];

  function edit(d: DriverStatus) {
    const { installed: _, ...rest } = $state.snapshot(d);
    form = rest;
    classes = [];
    error = '';
  }
  /** A copy of a built-in driver, to change its version or address. */
  function copy(d: DriverStatus) {
    edit(d);
    Object.assign(form!, { id: '', custom: true, name: tr(`${d.name} (meu)`, `${d.name} (mine)`) });
  }

  async function browse() {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ multiple: true, title: tr('Arquivos do driver', 'Driver files'), filters: [{ name: 'JAR', extensions: ['jar', 'zip'] }] });
    for (const path of Array.isArray(f) ? f : f ? [f] : []) addPath(path);
  }
  function addPath(text: string) {
    if (!form) return;
    const v = text.trim().replace(/^["']|["']$/g, '');
    if (!v) return;
    if (/^https?:\/\//i.test(v)) form.files.push({ link: v, sha256: '', size: 0 });
    else if (/^[\w.-]+:[\w.-]+:[\w.-]+(:[\w.-]+)?$/.test(v) && !/^[a-z]:\\/i.test(v)) form.files.push({ maven: v, sha256: '', size: 0 });
    else form.files.push({ path: v, sha256: '', size: 0 });
    file = '';
    void findClasses();
  }
  const fileLabel = (f: JdbcDriver['files'][number]) => f.path ?? f.maven ?? f.link ?? '';

  /** The JARs usually say which class is the driver. */
  async function findClasses() {
    const jars = (form?.files ?? []).flatMap((f) => (f.path ? [f.path] : []));
    if (!jars.length) return;
    busy = true;
    error = '';
    try {
      classes = await rpc('driverClasses', { jars });
      if (form && !form.class && classes.length) form.class = classes[0];
      if (!classes.length) error = tr('Não encontrei nenhum driver JDBC nesses arquivos.', "Couldn't find a JDBC driver in these files.");
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  async function save(connect: boolean) {
    if (!form) return;
    if (file.trim()) addPath(file);
    busy = true;
    error = '';
    try {
      const saved = await drivers.save($state.snapshot(form));
      if (connect) ui.dialog = { kind: 'connection', config: { jdbc: { driver: saved.id, url: null, properties: {}, sources: [] }, driver: saved.dialect, port: saved.port ?? null } };
      else form = null;
    } catch (e) {
      fail(e);
    } finally {
      busy = false;
    }
  }

  function remove(d: DriverStatus) {
    const inUse = users(d.id).map((c) => c.name);
    ui.confirm({
      title: d.custom ? tr(`Excluir o driver ${d.name}?`, `Delete the driver ${d.name}?`) : tr(`Apagar os arquivos de ${d.name}?`, `Delete the files of ${d.name}?`),
      body: d.custom
        ? inUse.length
          ? tr(`Estas conexões usam o driver e param de funcionar: ${inUse.join(', ')}.`, `These connections use the driver and will stop working: ${inUse.join(', ')}.`)
          : tr('Nenhuma conexão usa este driver. Os arquivos do seu computador não são apagados.', 'No connection uses this driver. The files on your computer are not deleted.')
        : tr('O Sonda baixa de novo quando uma conexão precisar.', 'Sonda downloads them again when a connection needs them.'),
      buttons: [
        {
          label: d.custom ? tr('Excluir', 'Delete') : tr('Apagar', 'Delete'),
          tone: 'danger',
          action: async () => {
            try {
              await (d.custom ? drivers.remove(d.id) : drivers.removeFiles(d.id));
            } catch (e) {
              ui.notify(String((e as Error).message ?? e), 'error');
            }
            ui.dialog = { kind: 'drivers' };
          },
        },
      ],
    });
  }
  const use = (d: DriverStatus) =>
    (ui.dialog = { kind: 'connection', config: { jdbc: { driver: d.id, url: null, properties: {}, sources: [] }, driver: d.dialect, port: d.port ?? null } });
  const size = (d: DriverStatus) => d.files.reduce((n, f) => n + f.size, 0);
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (form && !add ? (form = null) : (ui.dialog = null))} />

<div class="modal-backdrop" role="presentation" onclick={() => (ui.dialog = null)}></div>
<div class="modal dd" role="dialog" aria-modal="true" aria-labelledby="ddtitle" style:--w="780px">
  <header>
    {#if form}<button class="btn icon ghost" aria-label={tr('Voltar para a lista', 'Back to the list')} onclick={() => ((form = null), (error = ''))}><span class="back"><Icon name="chevron" size={15} /></span></button>{/if}
    <h2 id="ddtitle">{form ? (form.id ? tr('Editar driver', 'Edit driver') : tr('Adicionar driver JDBC', 'Add JDBC driver')) : tr('Drivers JDBC', 'JDBC drivers')}</h2>
    {#if !form}
      <input class="input find" placeholder={tr('Procurar', 'Search')} aria-label={tr('Procurar driver', 'Search drivers')} bind:value={query} />
      <button class="btn primary" onclick={() => ((form = blank()), (classes = []), (error = ''))}><Icon name="plus" size={14} />{tr('Adicionar driver', 'Add driver')}</button>
    {/if}
    <button class="btn icon ghost" aria-label={tr('Fechar', 'Close')} onclick={() => (ui.dialog = null)}><Icon name="close" size={14} /></button>
  </header>

  {#if form}
    <form
      class="scroll-thin"
      onsubmit={(e) => {
        e.preventDefault();
        void save(true);
      }}
    >
      <label class="full"><span>{tr('Nome', 'Name')}</span><input class="input" use:focus bind:value={form.name} required placeholder={tr('Banco da empresa', 'Company database')} /></label>
      <div class="full files">
        <span class="lbl">{tr('Arquivos do driver', 'Driver files')}</span>
        {#each form.files as f, i (i)}
          <div class="file"><Icon name={f.path ? 'procedure' : 'download'} size={14} /><code title={fileLabel(f)}>{fileLabel(f)}</code><button type="button" class="btn icon sm ghost" aria-label={tr('Tirar arquivo', 'Remove file')} onclick={() => form!.files.splice(i, 1)}><Icon name="close" size={12} /></button></div>
        {/each}
        <div class="row">
          <input class="input mono" bind:value={file} spellcheck="false" onkeydown={(e) => e.key === 'Enter' && (e.preventDefault(), addPath(file))} placeholder={tr('/caminho/driver.jar, grupo:artefato:versão do Maven ou https://…', '/path/driver.jar, Maven group:artifact:version or https://…')} aria-label={tr('Arquivo, pacote do Maven ou endereço', 'File, Maven package or address')} />
          <button type="button" class="btn" disabled={!file.trim()} onclick={() => addPath(file)}>{tr('Incluir', 'Include')}</button>
          {#if isTauri}<button type="button" class="btn" onclick={browse}>{tr('Escolher…', 'Browse…')}</button>{/if}
        </div>
        <small>{tr('Inclua um por um os pacotes do Maven Central de que o driver precisa.', 'List each Maven Central package the driver needs, one by one.')}</small>
      </div>
      <label class="full"><span>{tr('Classe', 'Class')}</span>
        <input class="input mono" list="ddclasses" bind:value={form.class} spellcheck="false" placeholder={tr('o Sonda descobre sozinho pelos arquivos', 'Sonda finds it in the files by itself')} />
        <datalist id="ddclasses">{#each classes as c (c)}<option value={c}></option>{/each}</datalist>
      </label>
      <label><span>{tr('Conecta em', 'Connects to')}</span><select class="input" bind:value={form.kind}>{#each KINDS as k (k.id)}<option value={k.id}>{k.label}</option>{/each}</select></label>
      <label><span>{tr('Jeito do SQL', 'SQL style')}</span><select class="input" bind:value={form.dialect}>{#each DIALECTS as d (d.id)}<option value={d.id}>{d.label}</option>{/each}</select></label>
      <label class="full"><span>{tr('Endereço', 'Address')}</span>
        <input class="input mono" bind:value={form.url} required spellcheck="false" placeholder={form.kind === 'file' ? 'jdbc:banco:{file}' : 'jdbc:banco://{host}[:{port}]/{database}'} />
        <small>{tr('{host}, {port}, {database} e {file} são trocados pelos campos da conexão. O que estiver entre [ ] some quando o campo fica vazio.', '{host}, {port}, {database} and {file} are replaced by the connection fields. What is between [ ] disappears when the field is empty.')}</small>
      </label>
      {#if form.kind === 'server'}
        <label><span>{tr('Porta comum', 'Usual port')}</span><input class="input mono" type="number" min="1" max="65535" bind:value={form.port} /></label>
        <label><span>{tr('Exemplo de banco', 'Example database')}</span><input class="input mono" bind:value={form.database} /></label>
      {/if}
      {#if error}<p class="error full"><Icon name="warn" size={15} />{error}</p>{/if}
      <footer class="full">
        {#if busy}<span class="muted">{tr('Lendo os arquivos…', 'Reading the files…')}</span>{/if}
        <span class="grow"></span>
        <button type="button" class="btn" disabled={busy} onclick={() => save(false)}>{tr('Salvar', 'Save')}</button>
        <button type="submit" class="btn primary" disabled={busy}>{tr('Salvar e criar conexão', 'Save and create a connection')}</button>
      </footer>
    </form>
  {:else}
    <p class="java">
      {#if drivers.java}{tr(`Os drivers rodam no Java ${drivers.java.version} deste computador.`, `Drivers run on this computer's Java ${drivers.java.version}.`)}
      {:else if drivers.loaded}{tr('Este computador não tem Java. O Sonda baixa um só para ele junto com o primeiro driver.', 'This computer has no Java. Sonda downloads one of its own along with the first driver.')}{/if}
      {tr('PostgreSQL, MySQL, SQLite e ClickHouse não precisam de driver.', "PostgreSQL, MySQL, SQLite and ClickHouse don't need a driver.")}
    </p>
    {#if error}<p class="error"><Icon name="warn" size={15} />{error}</p>{/if}
    <ul class="scroll-thin">
      {#each shown as d (d.id)}
        {@const down = drivers.downloads[d.id]}
        {@const n = users(d.id).length}
        <li>
          <span class="tile" style:--c={colorOf(d.id, d.dialect)} aria-hidden="true">{badge({ driver: d.dialect, jdbc: { driver: d.id } })}</span>
          <span class="who">{d.name}{#if d.custom}<em>{tr('seu', 'yours')}</em>{/if}
            <small>
              {#if down}{tr('Baixando…', 'Downloading…')} {#if down.total}{megabytes(down.done)} / {megabytes(down.total)}{/if}
              {:else if d.installed}<b><Icon name="check" size={11} />{d.bundled ? tr('Já vem com o Sonda', 'Comes with Sonda') : tr('Pronto', 'Ready')}</b>
              {:else if d.files.some((f) => f.path)}{tr('Faltam arquivos', 'Files are missing')}
              {:else}{tr('Não baixado', 'Not downloaded')}{#if size(d)} · {megabytes(size(d))}{/if}{/if}
              {#if n} · {n} {n === 1 ? tr('conexão', 'connection') : tr('conexões', 'connections')}{/if}
              {#if d.files[0]?.maven} · {d.files[0].maven.split(':')[2]}{/if}
            </small>
          </span>
          {#if d.custom}
            <button class="btn sm ghost" onclick={() => edit(d)}>{tr('Editar', 'Edit')}</button>
          {:else if d.id !== 'trevo'}
            <button class="btn sm ghost" title={tr('Criar um driver seu a partir deste, com outra versão ou endereço', 'Create a driver of your own from this one, with another version or address')} onclick={() => copy(d)}>{tr('Personalizar', 'Customize')}</button>
          {/if}
          {#if d.custom || (d.installed && !d.bundled)}<button class="btn sm ghost danger" onclick={() => remove(d)}>{d.custom ? tr('Excluir', 'Delete') : tr('Apagar', 'Remove')}</button>{/if}
          {#if !d.installed && !d.files.some((f) => f.path)}<button class="btn sm" disabled={!!down} onclick={() => drivers.install(d.id).catch(fail)}><Icon name="download" size={13} />{tr('Baixar', 'Download')}</button>{/if}
          <button class="btn sm" onclick={() => use(d)}>{tr('Conectar', 'Connect')}</button>
        </li>
      {:else}
        {#if drivers.loaded}<li class="none">{tr('Nenhum driver com esse nome. Adicione o seu com um arquivo .jar.', 'No driver with that name. Add yours with a .jar file.')}</li>{/if}
      {/each}
    </ul>
  {/if}
</div>

<style>
  .dd {
    height: min(620px, calc(100vh - 40px));
    padding: 0;
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 0;
    padding: 14px 16px 10px 20px;
  }
  h2 {
    flex: 1;
    margin: 0;
    font: 600 18px var(--display);
  }
  .back {
    display: grid;
    transform: rotate(180deg);
  }
  .find {
    width: 180px;
  }
  .java {
    margin: 0;
    padding: 0 20px 12px;
    font-size: 12.5px;
    color: var(--muted);
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 12px 12px;
    overflow: auto;
    border-top: 1px solid var(--line);
  }
  li {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 8px;
    border-bottom: 1px solid color-mix(in srgb, var(--line) 55%, transparent);
  }
  li.none {
    color: var(--muted);
    padding: 18px 8px;
  }
  .tile {
    flex: none;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    margin-right: 4px;
    border-radius: 8px;
    font: 700 11px var(--mono);
    color: color-mix(in srgb, var(--c) 72%, var(--ink));
    background: color-mix(in srgb, var(--c) 20%, var(--panel));
  }
  .who {
    flex: 1;
    font-weight: 600;
    font-size: 13px;
  }
  .who em {
    margin-left: 7px;
    padding: 1px 6px;
    border-radius: 5px;
    background: var(--accent-soft);
    color: var(--accent);
    font: 500 11px var(--font);
  }
  .who small b {
    display: inline-flex;
    align-items: center;
    gap: 3px;
    color: var(--green);
    font-weight: 500;
  }
  small {
    display: block;
    font-weight: 400;
    font-size: 11.5px;
    color: var(--muted);
  }
  form {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
    align-content: start;
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 14px 20px 18px;
    border-top: 1px solid var(--line);
  }
  form label,
  .files {
    display: grid;
    gap: 5px;
  }
  form label > span,
  .lbl {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .full {
    grid-column: 1 / -1;
  }
  .row {
    display: flex;
    gap: 8px;
  }
  .row input {
    flex: 1;
  }
  .file {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 4px 3px 10px;
    border-radius: 7px;
    background: var(--panel-2);
  }
  .file code {
    flex: 1;
    font: 12px var(--mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }
  .error {
    display: flex;
    gap: 8px;
    margin: 0;
    padding: 9px 12px;
    border-radius: 8px;
    font-size: 12.5px;
    color: var(--red);
    background: color-mix(in srgb, var(--red) 9%, transparent);
    overflow-wrap: anywhere;
  }
  p.error:not(.full) {
    margin: 0 20px 12px;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: 4px;
  }
  .grow {
    flex: 1;
  }
  .muted {
    color: var(--muted);
    font-size: 12.5px;
  }
</style>
