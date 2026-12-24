<script lang="ts">
  /** Backup in one step, tested, and restored into a new database. */
  import { databaseLabel } from '../../lib/dialects.svelte';
  import { traits } from '../../lib/traits';
  import { locale, tr } from '../../lib/i18n';
  import { rpc, isTauri } from '../../api';
  import { formatBytes } from '../../lib/units';
  import { connections } from '../../state/connections.svelte';
  import type { SessionsTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { fileName, safeBackups, stamp } from '../../state/safeBackups.svelte';
  import type { BackupRecord } from '../../api/generated/BackupRecord';
  import type { SafeCheck } from '../../api/generated/SafeCheck';
  import type { SafePlan } from '../../api/generated/SafePlan';
  import type { SafeStepId } from '../../api/generated/SafeStepId';
  import type { Trouble } from '../../api/generated/Trouble';
  import Icon from '../../components/Icon.svelte';

  let { tab, supported = $bindable() }: { tab: SessionsTab; supported: boolean | null } = $props();
  const conn = $derived(connections.get(tab.connId));
  const sqlite = $derived(traits(conn?.driver).file);
  const production = $derived(conn?.environment === 'production');
  const nf = new Intl.NumberFormat(locale);

  let plan = $state<SafePlan | null>(null);
  let error = $state('');
  let database = $state('');
  let test = $state(true);
  let path = $state('');
  let changing = $state(false);

  const suggest = (p: SafePlan) => {
    const db = sqlite || !database || database === conn?.name ? '' : database;
    return `${p.folder}${p.folder.includes('\\') ? '\\' : '/'}${fileName(conn?.name ?? 'backup', db, stamp())}.${p.extension}`;
  };
  async function look(first = false) {
    try {
      if (!(await connections.ensureConnected(tab.connId))) return;
      const p = await rpc('safePlan', { id: tab.connId, tools: safeBackups.tools() });
      supported = p.supported;
      if (first) {
        database = p.databases[0] ?? '';
        // A copy of the database costs space and work: in production, only when asked.
        test = !p.cannotTest && (sqlite || !production);
      }
      plan = p;
      if (!changing) path = p.supported ? suggest(p) : '';
    } catch (e) {
      error = String((e as Error).message ?? e);
      supported ??= false;
    }
  }
  $effect(() => {
    void tab.connId;
    void look(true);
  });

  const run = $derived(safeBackups.runs[tab.connId]);
  const p = $derived(run?.progress ?? null);
  const busy = $derived(!!run && (!p || p.state === 'running'));
  const STEPS: Record<SafeStepId, [string, string]> = {
    save: [tr('Salvando a cópia', 'Saving the copy'), tr('Cópia salva', 'Copy saved')],
    restore: [tr('Restaurando', 'Restoring'), tr('Restaurado', 'Restored')],
    compare: [tr('Comparando tabelas e linhas', 'Comparing tables and rows'), tr('Tabelas e linhas conferidas', 'Tables and rows checked')],
    clean: [tr('Apagando o banco temporário', 'Dropping the temporary database'), tr('Banco temporário apagado', 'Temporary database dropped')],
  };
  const stepName = (id: SafeStepId, done: boolean) => (run?.kind === 'backup' && id === 'restore' ? (done ? tr('Teste: restaurado', 'Test: restored') : tr('Testando: restaurando numa cópia', 'Testing: restoring into a copy')) : STEPS[id][done ? 1 : 0]);

  async function save() {
    error = '';
    try {
      await safeBackups.backup(tab.connId, path.trim(), database || null, test && !plan?.cannotTest);
      changing = false;
      await look();
    } catch (e) {
      error = String((e as Error).message ?? e);
    }
  }
  async function where() {
    const { save } = await import('@tauri-apps/plugin-dialog');
    const f = await save({ defaultPath: path });
    if (f) {
      path = f;
      changing = true;
    }
  }

  // ------------------------------------------------------------ restore
  let from = $state('');
  let typing = $state(false);
  let check = $state<SafeCheck | null>(null);
  let checking = $state(false);
  let into = $state('');
  let restoreError = $state('');
  let swapped = $state('');
  const blocked = $derived(!!check?.findings.some((f) => f.kind === 'blocks'));

  async function examine(file: string) {
    from = file;
    check = null;
    checking = true;
    restoreError = swapped = '';
    if (safeBackups.runs[tab.connId]?.kind === 'restore' && !busy) delete safeBackups.runs[tab.connId];
    try {
      check = await rpc('safeCheck', { id: tab.connId, path: file, tools: safeBackups.tools() });
      into = check.suggested;
    } catch (e) {
      restoreError = String((e as Error).message ?? e);
    } finally {
      checking = false;
    }
  }
  async function pick() {
    if (!isTauri) return void (typing = true);
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ multiple: false, directory: false, title: tr('Backup a restaurar', 'Backup to restore') });
    if (typeof f === 'string') await examine(f);
  }
  async function restore() {
    if (!check) return;
    restoreError = '';
    try {
      await safeBackups.restore(tab.connId, from, into.trim(), check.withoutOwners, check.missingExtensions);
    } catch (e) {
      restoreError = String((e as Error).message ?? e);
    }
  }
  async function connect() {
    try {
      await safeBackups.connect(tab.connId, p!.restored!.database);
    } catch (e) {
      restoreError = String((e as Error).message ?? e);
    }
  }
  function swap() {
    const made = p?.restored?.database;
    const current = conn?.database || 'postgres';
    if (!made) return;
    ui.confirm({
      title: tr(`Trocar ${current} por ${made}?`, `Replace ${current} with ${made}?`),
      body: tr(
        `O banco restaurado passa a se chamar ${current}. O atual não é apagado: fica guardado com outro nome. Quem estiver conectado aos dois cai na hora, e o que foi gravado depois do backup fica só no antigo.`,
        `The restored database takes the name ${current}. The current one isn't dropped: it stays with another name. Whoever is connected to them is disconnected, and what was written after the backup stays only in the old one.`,
      ),
      input: { label: tr(`Digite ${current} para confirmar`, `Type ${current} to confirm`), value: '', match: current },
      buttons: [
        {
          label: tr('Trocar', 'Replace'),
          tone: 'danger',
          action: async () => {
            try {
              swapped = await safeBackups.swap(tab.connId, made);
              await look();
            } catch (e) {
              restoreError = String((e as Error).message ?? e);
            }
          },
        },
      ],
    });
  }

  const totals = (b: BackupRecord) => {
    const list = Object.values(b.rows);
    return `${nf.format(list.length)} ${list.length === 1 ? tr('tabela', 'table') : tr('tabelas', 'tables')}, ${nf.format(list.reduce((a, n) => a + (n ?? 0), 0))} ${tr('linhas', 'rows')}`;
  };
  const when = (at: number) => new Date(at).toLocaleString(locale, { dateStyle: 'short', timeStyle: 'short' });
  const base = (f: string) => f.split(/[\\/]/).pop() ?? f;
</script>

{#snippet trouble(t: Trouble)}
  <p><b>{t.title}</b> {t.advice}</p>
  {#if t.raw && t.raw !== t.title}<details><summary>{tr('O que o banco disse', 'What the database said')}</summary><pre>{t.raw}</pre></details>{/if}
{/snippet}

{#snippet steps()}
  <ul class="steps" aria-live="polite">
    {#each p?.steps ?? [] as s, i (i)}
      <li class={s.state}>
        {#if s.state === 'running'}<span class="spin sm"></span>{:else}<Icon name={s.state === 'done' ? 'check' : s.state === 'failed' ? 'warn' : 'close'} size={14} />{/if}
        <span>{stepName(s.id, s.state === 'done')}</span><small>{s.detail}</small>
      </li>
    {:else}
      <li class="running"><span class="spin sm"></span><span>{tr('Começando…', 'Starting…')}</span></li>
    {/each}
  </ul>
{/snippet}

{#if plan?.supported}
  <section class="card">
    <header>
      <span class="ic"><Icon name="save" size={16} /></span>
      <div>
        <h3>{tr('Fazer backup', 'Back up')}</h3>
        <p>{tr('Uma cópia do banco inteiro, testada antes de você precisar dela.', 'A copy of the whole database, tested before you need it.')}</p>
      </div>
    </header>
    {#if traits(conn?.driver).schemaIsDatabase}
      <label class="line"><span>{tr('Banco', 'Database')}</span>
        <select class="input" bind:value={database} disabled={busy} onchange={() => plan && !changing && (path = suggest(plan))}>{#each plan.databases as d (d)}<option value={d}>{d}</option>{/each}</select>
      </label>
    {/if}
    <label class="ck">
      <input type="checkbox" bind:checked={test} disabled={busy || !!plan.cannotTest} />
      <span>{tr('Testar se o backup volta', 'Test that the backup can be restored')}
        <small>
          {#if plan.cannotTest}{plan.cannotTest} {tr('O backup sai sem teste.', 'The backup is made without a test.')}
          {:else if sqlite}{tr('Lê o arquivo inteiro e compara todas as tabelas.', 'Reads the whole file and compares every table.')}
          {:else}{tr('Restaura num banco temporário neste servidor, compara as linhas e apaga.', 'Restores into a temporary database on this server, compares the rows and drops it.')}{#if production} <b>{tr('Ocupa espaço e processamento da produção.', 'It takes space and work from production.')}</b>{/if}{/if}
        </small>
      </span>
    </label>
    <div class="dest">
      {#if changing && !isTauri}
        <input class="input mono" bind:value={path} spellcheck="false" aria-label={tr('Onde salvar', 'Where to save')} disabled={busy} />
      {:else}
        <span title={path}>{tr('Vai para', 'Goes to')} <code>{path}</code></span>
        <button class="btn sm ghost" disabled={busy} onclick={() => (isTauri ? where() : (changing = true))}>{tr('Mudar', 'Change')}</button>
      {/if}
    </div>
    {#if busy && run?.kind === 'backup'}
      {@render steps()}
      <button class="btn" onclick={() => safeBackups.cancel(tab.connId)}><Icon name="stop" size={14} />{tr('Cancelar', 'Cancel')}</button>
    {:else}
      <button class="btn primary big" disabled={busy || !path.trim()} onclick={save}><Icon name="save" size={15} />{tr('Fazer backup agora', 'Back up now')}</button>
    {/if}
    {#if error}<div class="out bad"><p>{error}</p></div>{/if}
    {#if run?.kind === 'backup' && p && !busy}
      {#if p.state === 'done' && p.backup}
        {@const t = p.backup.test}
        <div class="out" class:good={t?.ok} class:bad={t && !t.ok}>
          {#if t?.ok}<p><b>{tr('Backup testado:', 'Backup tested:')}</b> {totals(p.backup)}. {tr('Ele volta.', 'It can be restored.')}</p>
          {:else if t}<p><b>{tr('O backup foi salvo, mas o teste não passou.', 'The backup was saved, but the test didn’t pass.')}</b></p>{#if t.problem}{@render trouble(t.problem)}{/if}
          {:else}<p><b>{tr('Backup salvo, sem teste.', 'Backup saved, not tested.')}</b> {totals(p.backup)}.</p>{/if}
          <small>{formatBytes(p.backup.bytes)} · {p.backup.path}</small>
          {#each p.backup.notes as n (n)}<small class="note"><Icon name="warn" size={12} />{n}</small>{/each}
        </div>
      {:else if p.state === 'cancelled'}<div class="out"><p>{tr('Cancelado. Nada ficou para trás.', 'Cancelled. Nothing was left behind.')}</p></div>
      {:else if p.problem}<div class="out bad">{@render trouble(p.problem)}</div>{/if}
    {/if}
  </section>

  <section class="card">
    <header>
      <span class="ic up"><Icon name="upload" size={16} /></span>
      <div>
        <h3>{tr('Restaurar', 'Restore')}</h3>
        <p>{sqlite ? tr('Sempre num arquivo novo: o banco atual não é tocado.', 'Always into a new file: the current database isn’t touched.') : tr('Sempre num banco novo: o atual não é tocado.', 'Always into a new database: the current one isn’t touched.')}</p>
      </div>
    </header>
    <ul class="list scroll-thin">
      {#each plan.backups as b (b.id)}
        <li class:on={from === b.path}>
          <span class="t"><b>{when(b.at)}</b><small title={b.path}>{sqlite ? '' : `${b.database} · `}{formatBytes(b.bytes)}{Object.keys(b.rows).length ? ` · ${totals(b)}` : ''}</small></span>
          <span class="mark" class:good={b.test?.ok} class:bad={b.test && !b.test.ok} title={b.test?.problem?.title}>{b.test ? (b.test.ok ? tr('Testado', 'Tested') : tr('Teste falhou', 'Test failed')) : tr('Sem teste', 'Not tested')}</span>
          <button class="btn sm" disabled={busy || checking} onclick={() => examine(b.path)}>{tr('Restaurar…', 'Restore…')}</button>
        </li>
      {:else}
        <li class="none">{tr('Nenhum backup desta conexão ainda.', 'No backups of this connection yet.')}</li>
      {/each}
    </ul>
    {#if typing}
      <form class="dest" onsubmit={(e) => { e.preventDefault(); void examine(from); }}>
        <input class="input mono" bind:value={from} placeholder="~/backup.dump" spellcheck="false" aria-label={tr('Arquivo do backup', 'Backup file')} />
        <button class="btn" disabled={busy || checking || !from.trim()}>{tr('Examinar', 'Examine')}</button>
      </form>
    {:else}
      <button class="btn sm ghost" disabled={busy || checking} onclick={pick}><Icon name="folder" size={14} />{tr('Outro arquivo…', 'Another file…')}</button>
    {/if}
    {#if checking}<p class="muted"><span class="spin sm"></span> {tr('Examinando o backup…', 'Examining the backup…')}</p>{/if}
    {#if check}
      <div class="exam">
        <p><b>{base(from)}</b>{#if check.server || check.tables}{' '}<small>{[/^\d/.test(check.server) ? `${databaseLabel({ driver: conn?.driver ?? 'postgres' })} ${check.server}` : check.server.split(' on ')[0], check.tables ? `${nf.format(check.tables)} ${tr('tabelas', 'tables')}` : ''].filter(Boolean).join(' · ')}</small>{/if}</p>
        {#each check.findings as f (f.title)}
          <div class="find {f.kind}"><Icon name={f.kind === 'handled' ? 'check' : 'warn'} size={14} /><span><b>{f.title}</b> {f.advice}</span></div>
        {:else}
          <div class="find handled"><Icon name="check" size={14} /><span>{tr('Nada no caminho: pode restaurar.', 'Nothing in the way: it can be restored.')}</span></div>
        {/each}
        {#if !blocked}
          <label class="line"><span>{sqlite ? tr('Arquivo novo', 'New file') : tr('Banco novo', 'New database')}</span><input class="input mono" bind:value={into} disabled={busy} spellcheck="false" /></label>
          {#if busy && run?.kind === 'restore'}
            {@render steps()}
            <button class="btn" onclick={() => safeBackups.cancel(tab.connId)}><Icon name="stop" size={14} />{tr('Cancelar', 'Cancel')}</button>
          {:else if !(run?.kind === 'restore' && p?.restored)}
            <button class="btn primary" disabled={busy || !into.trim()} onclick={restore}><Icon name="upload" size={14} />{tr('Restaurar', 'Restore')}</button>
          {/if}
        {/if}
      </div>
    {/if}
    {#if restoreError}<div class="out bad"><p>{restoreError}</p></div>{/if}
    {#if run?.kind === 'restore' && p && !busy}
      {#if p.restored}
        <div class="out" class:good={!p.problem} class:bad={!!p.problem}>
          {#if p.problem}{@render trouble(p.problem)}
          {:else}<p><b>{tr('Restaurado em', 'Restored to')} {base(p.restored.database)}:</b> {nf.format(p.restored.tables)} {tr('tabelas', 'tables')}, {nf.format(p.restored.rows)} {tr('linhas', 'rows')}{p.restored.compared ? tr(', iguais às do dia do backup', ', the same as on the day of the backup') : ''}.</p>{/if}
          {#if swapped}<p>{tr(`Trocado. O banco antigo ficou guardado como ${swapped}.`, `Replaced. The old database was kept as ${swapped}.`)}</p>
          {:else}
            <div class="go">
              <button class="btn primary" onclick={connect}><Icon name="plug" size={14} />{tr('Abrir para conferir', 'Open it to check')}</button>
              {#if conn && traits(conn.driver).richDump && !p.problem && !conn.readOnly}<button class="btn" onclick={swap}>{tr('Colocar no lugar do atual…', 'Replace the current one…')}</button>{/if}
            </div>
          {/if}
        </div>
      {:else if p.state === 'cancelled'}<div class="out"><p>{tr('Cancelado. Nada ficou para trás.', 'Cancelled. Nothing was left behind.')}</p></div>
      {:else if p.problem}<div class="out bad">{@render trouble(p.problem)}<p>{tr('Nada ficou pela metade, e o que já existia não foi tocado.', 'Nothing was left half done, and what already existed wasn’t touched.')}</p></div>{/if}
    {/if}
  </section>
{:else if error}
  <section class="card"><div class="out bad"><p>{error}</p></div></section>
{/if}

<style>
  .card {
    display: grid;
    gap: 14px;
    justify-items: start;
    padding: 18px 20px 20px;
    min-width: 0;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
  }
  .card > :global(*) {
    max-width: 100%;
  }
  header {
    display: flex;
    gap: 12px;
  }
  .ic {
    flex: none;
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .ic.up {
    background: color-mix(in srgb, var(--teal) 18%, transparent);
    color: var(--teal);
  }
  h3 {
    margin: 0 0 3px;
    font: 600 15px var(--display);
  }
  header p,
  .muted,
  small {
    margin: 0;
    font-size: 12.5px;
    color: var(--muted);
  }
  .ck {
    display: flex;
    gap: 9px;
    font-size: 13.5px;
  }
  .ck small {
    display: block;
    margin-top: 2px;
  }
  .line {
    display: grid;
    gap: 5px;
    width: 100%;
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .dest {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    font-size: 12.5px;
    color: var(--muted);
  }
  .dest span,
  .dest input {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  code {
    font: 12px var(--mono);
    color: var(--ink);
  }
  .big {
    height: 38px;
    padding: 0 18px;
  }
  ul {
    margin: 0;
    padding: 0;
    width: 100%;
    list-style: none;
  }
  .steps li {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 5px 0;
    font-size: 13.5px;
  }
  .steps .done {
    color: var(--green);
  }
  .steps .failed {
    color: var(--red);
  }
  .list {
    max-height: 260px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 9px;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
  }
  .list li + li {
    border-top: 1px solid var(--line);
  }
  .list .on {
    background: var(--accent-soft);
  }
  .list .none {
    color: var(--muted);
    font-size: 13px;
  }
  .t {
    flex: 1;
    min-width: 0;
    font-size: 13.5px;
  }
  .t small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .t b {
    font-weight: 600;
  }
  .mark {
    flex: none;
    font-size: 12px;
    color: var(--muted);
  }
  .mark.good {
    color: var(--green);
  }
  .mark.bad {
    color: var(--red);
  }
  .exam {
    display: grid;
    gap: 10px;
    justify-items: start;
    width: 100%;
    font-size: 13px;
  }
  .exam p,
  .out p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .find {
    display: flex;
    gap: 8px;
  }
  .find :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .find.handled :global(svg) {
    color: var(--green);
  }
  .find.warns :global(svg) {
    color: var(--amber);
  }
  .find.blocks :global(svg) {
    color: var(--red);
  }
  .out {
    display: grid;
    gap: 6px;
    box-sizing: border-box;
    width: 100%;
    padding: 11px 13px;
    border-radius: 9px;
    font-size: 13.5px;
    background: var(--panel-2);
  }
  .out small {
    overflow-wrap: anywhere;
  }
  .out.good {
    background: color-mix(in srgb, var(--green) 14%, transparent);
  }
  .out.bad {
    background: color-mix(in srgb, var(--red) 13%, transparent);
  }
  .note {
    display: flex;
    gap: 6px;
  }
  .go {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    margin-top: 4px;
  }
  summary {
    cursor: pointer;
    font-size: 12.5px;
    color: var(--muted);
  }
  pre {
    margin: 6px 0 0;
    max-height: 160px;
    overflow: auto;
    font: 12px var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
</style>
