<script lang="ts">
  /** Versions of the saved scripts: what changed, the history, and sending to and receiving from a server. */
  import { untrack } from 'svelte';
  import { SvelteSet } from 'svelte/reactivity';
  import { locale, tr } from '../../lib/i18n';
  import { rpc } from '../../api';
  import { library } from '../../state/library.svelte';
  import { projects } from '../../state/projects.svelte';
  import type { GitTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { git, scriptOf } from '../../state/git.svelte';
  import type { GitCommit } from '../../api/generated/GitCommit';
  import type { GitFile } from '../../api/generated/GitFile';
  import type { GitTexts } from '../../api/generated/GitTexts';
  import type { GitSync } from '../../api/generated/GitSync';
  import Icon from '../../components/Icon.svelte';
  import DiffView from './DiffView.svelte';

  let { tab, visible }: { tab: GitTab; visible: boolean } = $props();
  const project = $derived(projects.current);
  const s = $derived(git.status[project]);
  let busy = $state('');
  let error = $state('');
  let message = $state('');
  let url = $state('');
  let name = $state('');
  let mail = $state('');
  let setting = $state(false);
  let log = $state<GitCommit[]>([]);
  let branches = $state<string[]>([]);
  let most = $state(50);
  /** Files left out of the next version; new ones enter by themselves. */
  const out = new SvelteSet<string>();
  let clash = $state<string[] | null>(null);
  let shown = $state<{ path: string; oldPath: string | null; commit: GitCommit | null } | null>(null);
  let texts = $state<GitTexts | null>(null);

  const chosen = $derived((s?.files ?? []).filter((f) => !out.has(f.path)));
  const where = $derived(project || tr('todos os scripts', 'every script'));

  async function doing(what: string, f: () => Promise<unknown>) {
    if (busy) return;
    busy = what;
    error = '';
    try {
      await f();
      return true;
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      busy = '';
    }
  }
  async function history() {
    [log, branches] = s?.folder === null || !s ? [[], []] : await Promise.all([rpc('gitLog', { project, limit: most, path: null }), rpc('gitBranches', { project })]);
  }
  const look = () => doing('look', async () => (await git.refresh(project), await history()));
  $effect(() => {
    void project;
    // Only the project and the tab coming up: looking changes what it reads.
    if (visible) untrack(() => void look());
  });

  $effect(() => {
    const w = shown;
    texts = null;
    if (w) rpc('gitDiff', { project, path: w.path, oldPath: w.oldPath, commit: w.commit?.id ?? null }).then((t) => w === shown && (texts = t), (e) => (error = e.message));
  });

  const commit = () =>
    doing('commit', async () => {
      await git.commit(project, message, chosen.map((f) => f.path));
      message = '';
      shown = null;
      await history();
      ui.notify(tr('Versão salva', 'Version saved'), 'ok');
    });
  const sync = (what: GitSync, prefer: 'mine' | 'theirs' | null = null) =>
    doing(what, async () => {
      clash = null;
      const before = s?.behind;
      const files = await git.sync(project, what, prefer);
      if (files) clash = files;
      else {
        await history();
        if (what === 'push') ui.notify(tr('Versões enviadas', 'Versions sent'), 'ok');
        else if (what === 'pull') ui.notify(before ? tr('Scripts atualizados', 'Scripts updated') : tr('Tudo em dia', 'Up to date'), 'ok');
      }
    });
  function discard(files: GitFile[]) {
    const fresh = files.filter((f) => f.change === 'added').length;
    ui.confirm({
      title: files.length === 1 ? tr(`Desfazer ${files[0].path}?`, `Undo ${files[0].path}?`) : tr(`Desfazer ${files.length} arquivos?`, `Undo ${files.length} files?`),
      body: tr('Voltam à última versão salva.', 'They go back to the last version saved.') + (fresh ? tr(` ${fresh === 1 ? 'Um arquivo novo é apagado' : `${fresh} arquivos novos são apagados`}.`, ` ${fresh === 1 ? 'One new file is deleted' : `${fresh} new files are deleted`}.`) : ''),
      buttons: [{ label: tr('Desfazer', 'Undo'), tone: 'danger', action: () => void doing('discard', async () => (await git.discard(project, files.map((f) => f.path)), (shown = null))) }],
    });
  }
  function changeBranch(to: string) {
    if (to) return void doing('branch', async () => (await git.switch(project, to, false), await history()));
    ui.confirm({
      title: tr('Novo ramo', 'New branch'),
      body: tr('Um caminho separado para mudar os scripts sem mexer no principal.', 'A separate path to change the scripts without touching the main one.'),
      input: { label: tr('Nome', 'Name'), value: '' },
      buttons: [{ label: tr('Criar', 'Create'), tone: 'primary', action: (n) => void doing('branch', async () => (await git.switch(project, n.trim(), true), await history())) }],
    });
  }
  function openSetup() {
    const m = /^(.*) <(.*)>$/.exec(s?.author ?? '');
    [name, mail, url, setting] = [m?.[1] ?? '', m?.[2] ?? '', s?.remote ?? '', !setting];
  }
  const saveSetup = () => doing('setup', async () => (await git.setup(project, { ...(url.trim() !== (s?.remote ?? '') ? { remote: url } : {}), ...(name || mail ? { authorName: name, authorEmail: mail } : {}) }), (setting = false)));

  const CHANGE = { added: tr('novo', 'new'), changed: tr('mudou', 'changed'), deleted: tr('apagado', 'deleted'), renamed: tr('renomeado', 'renamed'), conflict: tr('em conflito', 'in conflict') };
  const when = (at: number) => new Date(at).toLocaleString(locale, { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' });
  const isShown = (path: string, c: GitCommit | null) => shown?.path === path && shown.commit?.id === c?.id;
  let openCommit = $state<string | null>(null);
</script>

<section class="git" aria-label={tab.title}>
  <header>
    <h2>{tr('Versões', 'Versions')} <small>{s?.folder === '' && project ? tr('todos os scripts', 'every script') : where}</small></h2>
    {#if s?.folder != null}
      <select class="input" aria-label={tr('Ramo', 'Branch')} title={tr('Ramo', 'Branch')} value={s.branch} disabled={!!busy} onchange={(e) => { const el = e.target as HTMLSelectElement; const to = el.value; el.value = s.branch; changeBranch(to); }}>
        {#each [...new Set([s.branch, ...branches])] as b (b)}<option value={b}>{b}</option>{/each}
        <option value="">{tr('Novo ramo…', 'New branch…')}</option>
      </select>
      <span class="grow"></span>
      {#if s.remote}
        <button class="btn" disabled={!!busy} onclick={() => sync('pull')} title={s.remote}>{#if busy === 'pull'}<span class="spin sm"></span>{:else}<Icon name="download" size={14} />{/if}{tr('Receber', 'Receive')}{#if s.behind}<b>{s.behind}</b>{/if}</button>
        <button class="btn" class:primary={s.ahead > 0 || (s.hasCommits && !s.upstream)} disabled={!!busy || !s.hasCommits} onclick={() => sync('push')} title={s.remote}>{#if busy === 'push'}<span class="spin sm"></span>{:else}<Icon name="upload" size={14} />{/if}{tr('Enviar', 'Send')}{#if s.ahead}<b>{s.ahead}</b>{/if}</button>
      {:else}<button class="btn" onclick={openSetup}><Icon name="link" size={14} />{tr('Ligar a um servidor…', 'Connect to a server…')}</button>{/if}
      <button class="btn icon ghost" disabled={!!busy} title={tr('Atualizar', 'Refresh')} aria-label={tr('Atualizar', 'Refresh')} onclick={() => (s.remote ? sync('fetch') : look())}>{#if busy === 'look' || busy === 'fetch'}<span class="spin sm"></span>{:else}<Icon name="refresh" size={14} />{/if}</button>
      <button class="btn icon ghost" class:on={setting} title={tr('Servidor e autor', 'Server and author')} aria-label={tr('Servidor e autor', 'Server and author')} aria-expanded={setting} onclick={openSetup}><Icon name="gear" size={14} /></button>
    {/if}
  </header>

  {#if error}<div class="bar bad" role="alert"><Icon name="warn" size={14} /><pre>{error}</pre><button class="btn sm icon ghost" aria-label={tr('Fechar', 'Close')} onclick={() => (error = '')}><Icon name="close" size={12} /></button></div>{/if}
  {#if clash}
    <div class="bar" role="alert">
      <Icon name="warn" size={14} />
      <p>{tr('Você e o servidor mudaram as mesmas linhas de', 'You and the server changed the same lines of')} <b>{clash.join(', ')}</b>. {tr('Nada mudou ainda. Nessas linhas, o que fica?', 'Nothing changed yet. What stays in those lines?')}</p>
      <button class="btn sm" onclick={() => sync('pull', 'mine')}>{tr('O meu', 'Mine')}</button>
      <button class="btn sm" onclick={() => sync('pull', 'theirs')}>{tr('O do servidor', "The server's")}</button>
      <button class="btn sm ghost" onclick={() => (clash = null)}>{tr('Cancelar', 'Cancel')}</button>
    </div>
  {/if}
  {#if setting}
    <form class="setup" onsubmit={(e) => (e.preventDefault(), void saveSetup())}>
      <label class="wide"><span>{tr('Endereço do servidor', 'Address of the server')}</span><input class="input mono" bind:value={url} placeholder="git@example.com:equipe/scripts.git" spellcheck="false" /></label>
      <label><span>{tr('Seu nome', 'Your name')}</span><input class="input" bind:value={name} /></label>
      <label><span>{tr('Seu e-mail', 'Your email')}</span><input class="input" bind:value={mail} /></label>
      <button class="btn primary" disabled={!!busy}>{tr('Salvar', 'Save')}</button>
      <p>{tr('O acesso usa as chaves e senhas que o Git deste computador já tem.', 'Access uses the keys and passwords that Git already has on this computer.')}</p>
    </form>
  {/if}

  {#if !s}
    <div class="center">{#if !error}<span class="spin"></span>{/if}</div>
  {:else if !s.version}
    <div class="center"><h3>{tr('O Git não está neste computador', "Git isn't on this computer")}</h3><p>{tr('Instale o Git para guardar versões dos scripts e trocar com a equipe.', 'Install Git to keep versions of the scripts and share them with the team.')}</p><button class="btn" onclick={look}>{tr('Procurar de novo', 'Look again')}</button></div>
  {:else if s.folder === null}
    <div class="center">
      <h3>{tr(`Guarde as versões de ${where}`, `Keep the versions of ${where}`)}</h3>
      <p>{tr('Volte a qualquer versão de um script e compartilhe a pasta com a equipe, com o Git.', 'Go back to any version of a script and share the folder with the team, with Git.')}{#if !project && projects.all.length} {tr('Para um repositório por projeto, escolha antes o projeto no topo da barra lateral.', 'For one repository per project, first choose the project at the top of the side panel.')}{/if}</p>
      <button class="btn primary lg" disabled={!!busy} onclick={() => doing('start', async () => (await git.start(project, null), await history()))}>{tr('Começar', 'Start')}</button>
      <form onsubmit={(e) => (e.preventDefault(), void doing('start', async () => (await git.start(project, url), (url = ''), await history())))}>
        <input class="input mono" bind:value={url} placeholder={tr('ou traga um: git@example.com:equipe/scripts.git', 'or bring one: git@example.com:team/scripts.git')} aria-label={tr('Endereço do repositório', 'Address of the repository')} spellcheck="false" />
        <button class="btn" disabled={!!busy || !url.trim()}>{#if busy === 'start'}<span class="spin sm"></span>{/if}{tr('Trazer', 'Bring')}</button>
      </form>
    </div>
  {:else}
    <div class="body">
      <div class="left scroll-thin">
        <h3>{tr('O que mudou', 'What changed')} <small>{s.files.length || ''}</small></h3>
        {#if s.files.length}
          <ul>
            {#each s.files as f (f.path)}
              <li class:on={isShown(f.path, null)}>
                <input type="checkbox" aria-label={tr(`Incluir ${f.path}`, `Include ${f.path}`)} checked={!out.has(f.path)} onchange={() => (out.has(f.path) ? out.delete(f.path) : out.add(f.path))} />
                <button class="file" title={f.path} onclick={() => (shown = { path: f.path, oldPath: f.oldPath, commit: null })}><span>{f.path.replace(/\.sql$/, '')}</span><em class={f.change}>{CHANGE[f.change]}</em></button>
                <button class="btn sm icon ghost" title={tr('Desfazer', 'Undo')} aria-label={tr(`Desfazer ${f.path}`, `Undo ${f.path}`)} onclick={() => discard([f])}><Icon name="undo" size={13} /></button>
              </li>
            {/each}
          </ul>
          {#if !s.author}
            <p class="who">{tr('Diga quem assina as versões:', 'Say who signs the versions:')} <button class="link" onclick={openSetup}>{tr('seu nome e e-mail', 'your name and email')}</button></p>
          {:else}
            <form class="commit" onsubmit={(e) => (e.preventDefault(), void commit())}>
              <textarea class="input" rows="2" bind:value={message} placeholder={tr('O que mudou?', 'What changed?')} aria-label={tr('Mensagem da versão', 'Version message')} onkeydown={(e) => e.key === 'Enter' && (e.ctrlKey || e.metaKey) && (e.preventDefault(), void commit())}></textarea>
              <button class="btn primary" disabled={!!busy || !message.trim() || !chosen.length}>{#if busy === 'commit'}<span class="spin sm"></span>{:else}<Icon name="check" size={14} />{/if}{chosen.length === 1 ? tr('Salvar versão com 1 arquivo', 'Save version with 1 file') : tr(`Salvar versão com ${chosen.length} arquivos`, `Save version with ${chosen.length} files`)}</button>
            </form>
          {/if}
        {:else}<p class="none">{tr('Nada mudou desde a última versão.', 'Nothing changed since the last version.')}</p>{/if}

        <h3>{tr('Histórico', 'History')}</h3>
        {#each log as c (c.id)}
          <div class="ver">
            <button class="head" aria-expanded={openCommit === c.id} onclick={() => ((openCommit = openCommit === c.id ? null : c.id), openCommit && c.files[0] && (shown = { path: c.files[0], oldPath: null, commit: c }))}>
              <span>{c.message.split('\n')[0]}</span><small>{c.author} · {when(c.at)}</small>
            </button>
            {#if openCommit === c.id}
              {#if c.message.includes('\n')}<p class="more">{c.message.slice(c.message.indexOf('\n')).trim()}</p>{/if}
              <ul>{#each c.files as f (f)}<li class:on={isShown(f, c)}><button class="file" onclick={() => (shown = { path: f, oldPath: null, commit: c })}><span>{f.replace(/\.sql$/, '')}</span></button></li>{/each}</ul>
            {/if}
          </div>
        {:else}<p class="none">{tr('Nenhuma versão ainda.', 'No versions yet.')}</p>{/each}
        {#if log.length >= most}<button class="btn sm" onclick={() => ((most += 100), void history())}>{tr('Mostrar mais', 'Show more')}</button>{/if}
      </div>
      <div class="right">
        {#if shown}
          {@const open = scriptOf(s, shown.path)}
          <div class="what">
            <b>{shown.path}</b><small>{shown.commit ? when(shown.commit.at) : tr('desde a última versão', 'since the last version')}</small><span class="grow"></span>
            {#if shown.commit && texts}<button class="btn sm" onclick={() => workspace.newSqlTab(open?.connId ?? undefined, texts!.after)}>{tr('Abrir esta versão', 'Open this version')}</button>{/if}
            {#if open}<button class="btn sm" onclick={() => library.openScript(open)}>{tr('Abrir script', 'Open script')}</button>{/if}
          </div>
          {#if texts}<DiffView before={texts.before} after={texts.after} />{:else}<div class="center"><span class="spin"></span></div>{/if}
        {:else}<div class="center"><p>{tr('Escolha um arquivo para ver o que mudou.', 'Choose a file to see what changed.')}</p></div>{/if}
      </div>
    </div>
  {/if}
</section>

<style>
  .git {
    display: flex;
    flex-direction: column;
    height: 100%;
    font-size: 13px;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    padding: 11px 18px;
    border-bottom: 1px solid var(--line);
  }
  header b {
    padding: 0 6px;
    border-radius: 9px;
    background: color-mix(in srgb, currentColor 18%, transparent);
    font: 600 11px var(--mono);
  }
  header select {
    width: auto;
    max-width: 200px;
  }
  h2 {
    margin: 0 8px 0 0;
    font: 600 16px var(--display);
  }
  h2 small {
    margin-left: 6px;
    color: var(--muted);
    font: 13px var(--font);
  }
  h3 {
    margin: 18px 0 8px;
    font: 600 13px var(--font);
  }
  h3 small {
    color: var(--muted);
    font-weight: 400;
  }
  .grow {
    flex: 1;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 9px 18px;
    border-bottom: 1px solid var(--line);
    background: var(--panel-2);
  }
  .bar pre,
  .bar p {
    flex: 1;
    max-height: 120px;
    margin: 0;
    overflow: auto;
    font: inherit;
    white-space: pre-wrap;
  }
  .bar.bad {
    color: var(--red);
  }
  .setup {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 10px 12px;
    padding: 12px 18px;
    border-bottom: 1px solid var(--line);
    background: var(--panel-2);
  }
  .setup label {
    display: grid;
    flex: 1 1 160px;
    gap: 4px;
    color: var(--muted);
    font-size: 12px;
  }
  .setup .wide {
    flex-basis: 300px;
  }
  .setup p {
    flex-basis: 100%;
    margin: 0;
    color: var(--muted);
    font-size: 12px;
  }
  .center {
    display: flex;
    flex: 1;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 24px;
    color: var(--muted);
    text-align: center;
  }
  .center h3 {
    margin: 0;
    color: var(--ink);
    font: 600 18px var(--display);
  }
  .center p {
    max-width: 52ch;
    margin: 0 0 4px;
    line-height: 1.55;
  }
  .center form {
    display: flex;
    gap: 8px;
    width: min(480px, 100%);
    margin-top: 8px;
  }
  .center form input {
    flex: 1;
  }
  .body {
    display: grid;
    flex: 1;
    grid-template-columns: minmax(260px, 360px) minmax(0, 1fr);
    min-height: 0;
  }
  .left {
    overflow: auto;
    padding: 0 16px 20px 18px;
    border-right: 1px solid var(--line);
  }
  .left h3:first-child {
    margin-top: 13px;
  }
  .right {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    background: var(--panel);
  }
  .what {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 16px;
    border-bottom: 1px solid var(--line);
  }
  .what b {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 4px 0 6px;
    border-radius: 6px;
  }
  li:hover {
    background: var(--panel-2);
  }
  li.on {
    background: var(--accent-soft);
  }
  .file {
    display: flex;
    flex: 1;
    align-items: center;
    gap: 8px;
    min-width: 0;
    padding: 6px 0;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .file span {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .file:focus-visible,
  .head:focus-visible {
    border-radius: 4px;
    outline: 2px solid var(--accent);
  }
  em {
    color: var(--muted);
    font-size: 11.5px;
    font-style: normal;
  }
  em.added {
    color: var(--green);
  }
  em.deleted,
  em.conflict {
    color: var(--red);
  }
  .commit {
    display: grid;
    gap: 7px;
    margin-top: 10px;
  }
  .commit textarea {
    height: auto;
    padding: 7px 10px;
    resize: vertical;
  }
  .none,
  .who {
    color: var(--muted);
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
  .head {
    display: grid;
    gap: 1px;
    width: 100%;
    padding: 7px 6px;
    border: 0;
    border-radius: 6px;
    background: none;
    color: var(--ink);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .head:hover {
    background: var(--panel-2);
  }
  .head span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ver ul {
    margin: 0 0 6px 10px;
  }
  .more {
    margin: 2px 6px 6px;
    color: var(--muted);
    white-space: pre-wrap;
  }
  @media (max-width: 760px) {
    .body {
      grid-template-columns: 1fr;
      grid-template-rows: 45% 1fr;
    }
    .left {
      border-right: 0;
      border-bottom: 1px solid var(--line);
    }
  }
</style>
