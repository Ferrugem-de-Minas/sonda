<script lang="ts">
  /** Backups by pg_dump and mysqldump, for databases too big for an .sql written by Sonda. */
  import { traits } from '../../lib/traits';
  import { tr } from '../../lib/i18n';
  import { rpc, isTauri } from '../../api';
  import { formatBytes } from '../../lib/units';
  import { connections } from '../../state/connections.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import type { SessionsTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { nativeBackups, reason } from '../../state/nativeBackups.svelte';
  import type { NativeTools } from '../../api/generated/NativeTools';
  import Icon from '../../components/Icon.svelte';

  let { tab, schemas }: { tab: SessionsTab; schemas: string[] } = $props();
  const conn = $derived(connections.get(tab.connId));
  const pg = $derived(traits(conn?.driver).richDump);

  let tools = $state<NativeTools | null>(null);
  let error = $state<string | null>(null);
  async function look() {
    tools = null;
    error = null;
    try {
      await connections.ensureConnected(tab.connId);
      tools = await rpc('nativeTools', { id: tab.connId, folder: prefs.settings.toolsFolder || null });
    } catch (e) {
      error = String((e as Error).message ?? e);
    }
  }
  $effect(() => void look());

  let mode = $state<'backup' | 'restore'>('backup');
  // svelte-ignore state_referenced_locally
  let format = $state<'custom' | 'directory' | 'sql'>(traits(connections.get(tab.connId)?.driver).ownDump ?? 'custom');
  let content = $state<'all' | 'structure' | 'data'>('all');
  let picked = $state<string[]>([]);
  let clean = $state(false);
  let noOwner = $state(false);
  let one = $state(true);
  let jobs = $state(4);
  let path = $state('');
  let from = $state('');
  let into = $state('');

  const run = $derived(nativeBackups.runs[tab.connId]);
  const p = $derived(run?.progress);
  const busy = $derived(!!run && (!p || p.state === 'running'));
  const extension = $derived(format === 'custom' ? '.dump' : format === 'sql' ? '.sql' : '');

  function name() {
    const d = new Date();
    const two = (n: number) => String(n).padStart(2, '0');
    const clear = (s: string) => s.replace(/[^\p{L}\p{N}_-]+/gu, '-');
    return `${clear(conn?.name ?? 'backup')}${picked.length === 1 ? `-${clear(picked[0])}` : ''}-${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}-${two(d.getHours())}${two(d.getMinutes())}${extension}`;
  }
  async function where() {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const f = await save({ defaultPath: path || name() });
    if (f) path = f;
  }
  async function which(directory: boolean) {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ multiple: false, directory });
    if (typeof f === 'string') from = f;
  }
  async function pickTools() {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ directory: true });
    if (typeof f === 'string') {
      prefs.setSettings({ toolsFolder: f });
      void look();
    }
  }

  async function start(kind: 'backup' | 'restore') {
    error = null;
    try {
      const folder = prefs.settings.toolsFolder || null;
      const { jobId } =
        kind === 'backup'
          ? await rpc('nativeBackup', { id: tab.connId, path: path.trim(), format, content, schemas: $state.snapshot(picked), tables: [], clean, noOwner, jobs, tools: folder })
          : await rpc('nativeRestore', { id: tab.connId, path: from.trim(), database: into || null, clean, noOwner, oneTransaction: one, jobs: one ? 1 : jobs, tools: folder });
      await nativeBackups.follow({ jobId, connId: tab.connId, kind, path: kind === 'backup' ? path : from });
    } catch (e) {
      error = String((e as Error).message ?? e);
    }
  }
  function askRestore() {
    ui.confirm({
      title: tr(`Carregar em ${conn?.name}?`, `Load into ${conn?.name}?`),
      body:
        `${from}\n\n` +
        (clean && pg ? tr('O que existir com os mesmos nomes é apagado antes. ', 'Whatever exists with the same names is dropped first. ') : '') +
        tr('Carregue só arquivos em que você confia: um backup pode rodar qualquer comando no banco.', 'Only load files you trust: a backup can run any command in the database.'),
      buttons: [{ label: tr('Carregar', 'Load'), tone: 'danger', action: () => void start('restore') }],
    });
  }
  const secs = (ms: number) => (ms < 60000 ? `${Math.round(ms / 1000)} s` : `${Math.floor(ms / 60000)} min ${Math.round((ms % 60000) / 1000)} s`);
</script>

{#if tools?.program !== null}
  <section>
    <header>
      <div>
        <h3>{tr('Bancos grandes', 'Big databases')}</h3>
        <p>{tr(`Usa o ${pg ? 'pg_dump' : 'mysqldump'}, o programa do próprio banco. Rápido, e continua mesmo se você sair desta tela.`, `Uses ${pg ? 'pg_dump' : 'mysqldump'}, the database's own program. Fast, and it goes on even if you leave this screen.`)}</p>
      </div>
      <div class="seg" role="radiogroup" aria-label={tr('O que fazer', 'What to do')}>
        <button type="button" role="radio" aria-checked={mode === 'backup'} class:on={mode === 'backup'} onclick={() => (mode = 'backup')}>{tr('Salvar', 'Save')}</button>
        <button type="button" role="radio" aria-checked={mode === 'restore'} class:on={mode === 'restore'} onclick={() => (mode = 'restore')} disabled={conn?.readOnly} title={conn?.readOnly ? tr('A conexão é somente leitura.', 'The connection is read-only.') : ''}>{tr('Carregar', 'Load')}</button>
      </div>
    </header>

    {#if !tools}
      {#if !error}<p class="muted"><span class="spin sm"></span> {tr('Procurando os programas…', 'Looking for the programs…')}</p>{/if}
    {:else if !tools.dump}
      <div class="missing">
        <p>{prefs.settings.toolsFolder ? tr(`Não achei o ${tools.program} em ${prefs.settings.toolsFolder}.`, `Couldn't find ${tools.program} in ${prefs.settings.toolsFolder}.`) : tr(`O ${tools.program} não está neste computador.`, `${tools.program} isn't in this computer.`)}</p>
        <p class="muted">{tr('Ele vem com os programas de cliente do banco:', "It comes with the database's client programs:")} <code>{pg ? 'apt install postgresql-client' : 'apt install mysql-client'}</code>, <code>{pg ? 'brew install libpq' : 'brew install mysql-client'}</code>{tr(' ou o instalador oficial no Windows.', ' or the official installer on Windows.')}</p>
        <button class="btn sm" onclick={look}>{tr('Procurar de novo', 'Look again')}</button>
      </div>
    {:else}
      {#if tools.serverNewer && mode === 'backup'}
        <p class="note"><Icon name="warn" size={14} />{tr(`O servidor é o PostgreSQL ${tools.serverNewer} e o programa daqui é o ${tools.dump.major}: ele vai recusar. Instale o cliente ${tools.serverNewer} ou mais novo.`, `The server is PostgreSQL ${tools.serverNewer} and the program here is ${tools.dump.major}: it will refuse. Install client ${tools.serverNewer} or newer.`)}</p>
      {/if}
      <div class="grid">
        {#if mode === 'backup'}
          {#if pg}
            <label><span>{tr('Formato', 'Format')}</span>
              <select class="input" bind:value={format}>
                <option value="custom">{tr('Comprimido, um arquivo', 'Compressed, one file')}</option>
                <option value="directory">{tr('Pasta, várias tabelas ao mesmo tempo', 'Folder, several tables at a time')}</option>
                <option value="sql">{tr('Script SQL', 'SQL script')}</option>
              </select>
            </label>
          {/if}
          <label><span>{tr('Conteúdo', 'Content')}</span>
            <select class="input" bind:value={content}>
              <option value="all">{tr('Estrutura e dados', 'Structure and data')}</option>
              <option value="structure">{tr('Só a estrutura', 'Only the structure')}</option>
              <option value="data">{tr('Só os dados', 'Only the data')}</option>
            </select>
          </label>
          <div class="full">
            <span class="lbl">{pg ? tr('Esquemas', 'Schemas') : tr('Bancos', 'Databases')} <small>{picked.length ? '' : pg ? tr('nenhum marcado: o banco inteiro', 'none selected: the whole database') : tr('nenhum marcado: o servidor inteiro', 'none selected: the whole server')}</small></span>
            <div class="chips">{#each schemas as s (s)}<button type="button" aria-pressed={picked.includes(s)} class:on={picked.includes(s)} onclick={() => (picked = picked.includes(s) ? picked.filter((x) => x !== s) : [...picked, s])}>{s}</button>{/each}</div>
          </div>
          <label class="full"><span>{format === 'directory' ? tr('Pasta nova', 'New folder') : tr('Arquivo novo', 'New file')}</span>
            <div class="row"><input class="input mono" bind:value={path} placeholder={`~/${name()}`} spellcheck="false" />{#if isTauri}<button type="button" class="btn" onclick={where}>{tr('Escolher…', 'Browse…')}</button>{/if}</div>
          </label>
        {:else}
          <label class="full"><span>{tr('Backup', 'Backup')}</span>
            <div class="row"><input class="input mono" bind:value={from} placeholder={pg ? '~/backup.dump' : '~/backup.sql'} spellcheck="false" />{#if isTauri}<button type="button" class="btn" onclick={() => which(false)}>{tr('Arquivo…', 'File…')}</button>{#if pg}<button type="button" class="btn" onclick={() => which(true)}>{tr('Pasta…', 'Folder…')}</button>{/if}{/if}</div>
          </label>
          {#if !pg}
            <label><span>{tr('Carregar no banco', 'Load into the database')}</span>
              <select class="input" bind:value={into}><option value="">{tr('o que o arquivo disser', 'the one the file says')}</option>{#each schemas as s (s)}<option value={s}>{s}</option>{/each}</select>
            </label>
          {/if}
        {/if}
        {#if pg && ((mode === 'backup' && format === 'directory') || (mode === 'restore' && !one))}
          <label><span>{tr('Tabelas ao mesmo tempo', 'Tables at a time')}</span><input class="input" type="number" min="1" max="32" bind:value={jobs} /></label>
        {/if}
        <div class="full opts">
          {#if mode === 'restore' ? pg : format === 'sql'}<label class="ck"><input type="checkbox" bind:checked={clean} />{tr('Apagar antes o que já existir', 'Drop what exists first')}</label>{/if}
          {#if pg && (mode === 'restore' || format === 'sql')}<label class="ck"><input type="checkbox" bind:checked={noOwner} />{tr('Sem donos nem permissões', 'Without owners or permissions')}</label>{/if}
          {#if pg && mode === 'restore'}<label class="ck"><input type="checkbox" bind:checked={one} />{tr('Tudo ou nada', 'All or nothing')}</label>{/if}
        </div>
      </div>
      <div class="go">
        {#if mode === 'backup'}
          <button class="btn primary" disabled={busy || !path.trim()} onclick={() => start('backup')}><Icon name="download" size={14} />{tr('Salvar backup', 'Save backup')}</button>
        {:else}
          <button class="btn primary" disabled={busy || !from.trim()} onclick={askRestore}><Icon name="upload" size={14} />{tr('Carregar…', 'Load…')}</button>
        {/if}
        <small class="muted" title={tools.dump.path}>{(mode === 'backup' ? tools.dump : (tools.restore ?? tools.script))?.version.replace(/ for .*| \(Ubuntu.*| \(Debian.*/, '')}</small>
      </div>
    {/if}
    {#if tools}
      <p class="tools muted">{prefs.settings.toolsFolder ? tr(`Programas de ${prefs.settings.toolsFolder}`, `Programs from ${prefs.settings.toolsFolder}`) : ''}
        {#if isTauri}<button class="link" onclick={pickTools}>{tr('Usar os programas de outra pasta', 'Use the programs of another folder')}</button>{/if}
        {#if prefs.settings.toolsFolder}<button class="link" onclick={() => (prefs.setSettings({ toolsFolder: '' }), void look())}>{tr('Procurar sozinho', 'Find them by itself')}</button>{/if}</p>
    {/if}

    {#if run && busy}
      <div class="prog" role="status">
        <span class="spin sm"></span>
        <div class="now"><b>{run.kind === 'backup' ? tr('Salvando', 'Saving') : tr('Carregando', 'Loading')}{#if p?.bytes} {formatBytes(p.bytes)}{#if p.total} {tr('de', 'of')} {formatBytes(p.total)}{/if}{/if}{#if p} · {secs(p.elapsedMs)}{/if}</b><small class="mono">{p?.step ?? ''}</small></div>
        <button class="btn sm" onclick={() => nativeBackups.cancel(tab.connId)}><Icon name="stop" size={12} />{tr('Parar', 'Stop')}</button>
      </div>
    {:else if run && p}
      <div class="end" class:bad={p.state === 'failed'}>
        {#if p.state === 'done'}
          <p><Icon name="check" size={14} />{run.kind === 'backup' ? tr(`Salvo em ${secs(p.elapsedMs)}: ${formatBytes(p.bytes)}`, `Saved in ${secs(p.elapsedMs)}: ${formatBytes(p.bytes)}`) : tr(`Carregado em ${secs(p.elapsedMs)}`, `Loaded in ${secs(p.elapsedMs)}`)}</p>
          <code>{run.path}</code>
        {:else if p.state === 'cancelled'}
          <p>{run.kind === 'backup' ? tr('Parado. O arquivo pela metade foi apagado.', 'Stopped. The half-written file was deleted.') : tr('Parado.', 'Stopped.')}</p>
        {:else}
          <p><Icon name="warn" size={14} />{reason(p.log)}</p>
          <details><summary>{tr('Ver o que o programa disse', 'See what the program said')}</summary><pre>{p.log.join('\n')}</pre></details>
        {/if}
      </div>
    {/if}
    {#if error}<p class="note" role="alert"><Icon name="warn" size={14} />{error}</p>{/if}
  </section>
{/if}

<style>
  section {
    grid-column: 1 / -1;
    min-width: 0;
    padding: 18px 20px 20px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
    font-size: 13px;
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: start;
    gap: 16px;
    margin-bottom: 16px;
  }
  h3 {
    margin: 0;
    font: 600 14.5px var(--font);
  }
  header p {
    margin: 3px 0 0;
    color: var(--muted);
    font-size: 12.5px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(220px, 1fr));
    gap: 12px 14px;
  }
  .full {
    grid-column: 1 / -1;
  }
  .grid > label {
    display: grid;
    gap: 5px;
  }
  .grid > label > span,
  .lbl {
    color: var(--muted);
    font-size: 12px;
    font-weight: 600;
  }
  .lbl small {
    font-weight: 400;
  }
  .row,
  .go,
  .opts,
  .chips {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .row input {
    flex: 1;
    min-width: 200px;
  }
  .opts {
    gap: 8px 18px;
  }
  .ck {
    display: flex;
    align-items: center;
    gap: 7px;
    cursor: pointer;
  }
  .chips {
    max-height: 96px;
    margin-top: 6px;
    overflow: auto;
    gap: 6px;
  }
  .chips button {
    padding: 3px 9px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: none;
    color: var(--ink-2);
    font: 12px var(--mono);
    cursor: pointer;
  }
  .chips button.on {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--ink);
  }
  .seg {
    display: inline-flex;
    flex: none;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--panel-2);
  }
  .seg button {
    padding: 5px 12px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--muted);
    font: inherit;
    cursor: pointer;
  }
  .seg button.on {
    background: var(--panel);
    color: var(--ink);
    box-shadow: 0 0 0 1px var(--line);
  }
  .seg button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .chips button:focus-visible,
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .go {
    margin-top: 16px;
    gap: 12px;
  }
  .muted {
    color: var(--muted);
  }
  .missing p {
    margin: 0 0 8px;
  }
  .tools {
    margin: 10px 0 0;
    font-size: 12px;
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .note {
    display: flex;
    gap: 7px;
    margin: 0 0 12px;
    color: var(--red);
  }
  .prog {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 16px;
    padding: 11px 13px;
    border-radius: 9px;
    background: var(--bg);
  }
  .now {
    flex: 1;
    min-width: 0;
  }
  .now small {
    display: block;
    overflow: hidden;
    color: var(--muted);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .end {
    margin-top: 16px;
    padding: 11px 13px;
    border-radius: 9px;
    background: var(--bg);
  }
  .end p {
    display: flex;
    gap: 7px;
    margin: 0;
    color: var(--green);
    overflow-wrap: anywhere;
  }
  .end.bad p {
    color: var(--red);
  }
  code,
  pre,
  .mono {
    font-family: var(--mono);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  pre {
    max-height: 220px;
    overflow: auto;
    white-space: pre-wrap;
  }
  summary {
    margin-top: 8px;
    color: var(--muted);
    cursor: pointer;
  }
</style>
