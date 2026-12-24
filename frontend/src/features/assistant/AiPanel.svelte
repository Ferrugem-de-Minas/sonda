<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { app, type AiMessage } from '../../state/app.svelte';
  import { parse, type Inline } from './markdown';
  import ReportCard from '../reports/ReportCard.svelte';
  import { readDraft, type Draft } from '../reports/page';
  import type { Given } from '../../state/reports.svelte';
  import { isTauri, pickFolder } from '../../api';
  import type { AiEvent } from '../../api/generated/AiEvent';
  import Keys from '../../components/Keys.svelte';
  import Icon from '../../components/Icon.svelte';

  let view = $state<'chat' | 'knowledge' | 'settings'>('chat');
  let input = $state<HTMLTextAreaElement>();
  let scroller = $state<HTMLElement>();

  const connId = $derived(app.aiConnId);
  const conn = $derived(app.conn(connId));
  const chat = $derived(connId ? (app.aiChats[connId] ?? null) : null);
  const running = $derived(!!chat?.jobId);
  const status = $derived(app.aiStatus);
  const draft = $derived(connId ? (app.aiDraft[connId] ?? '') : '');

  /** The databases that this connection joins. */
  const joined = $derived((conn?.jdbc?.sources ?? []).map((s) => app.conn(s.connectionId)?.name).filter((n) => !!n) as string[]);

  // Knowledge form.
  let folders = $state<string[]>([]);
  let notes = $state('');
  let typedFolder = $state('');
  let savedKnow = $state('');
  let saving = $state(false);
  let knowError = $state<string | null>(null);
  const knowDirty = $derived(JSON.stringify({ folders, notes }) !== savedKnow);

  // Settings form.
  let claudePath = $state('');
  let model = $state('');

  $effect(() => {
    const id = connId;
    if (!id) return;
    void app.loadKnowledge(id).then((k) => {
      if (id !== connId) return;
      folders = [...k.folders];
      notes = k.notes;
      savedKnow = JSON.stringify({ folders, notes });
    });
  });
  $effect(() => {
    if (status) {
      claudePath = status.config.claudePath ?? '';
      model = status.config.model ?? '';
    }
  });
  $effect(() => {
    void app.aiFocus;
    queueMicrotask(() => {
      view = 'chat';
      input?.focus();
      if (input) input.selectionStart = input.selectionEnd = input.value.length;
    });
  });

  // Follow the answer as it grows, unless the reader scrolled up.
  let pinned = true;
  function onScroll() {
    if (!scroller) return;
    pinned = scroller.scrollHeight - scroller.scrollTop - scroller.clientHeight < 40;
  }
  $effect(() => {
    const last = chat?.messages.at(-1);
    void [chat?.messages.length, last?.events?.length, last?.events?.at(-1)?.text.length];
    if (pinned && scroller) queueMicrotask(() => scroller && (scroller.scrollTop = scroller.scrollHeight));
  });

  /** The person's queries a page was asked for, also when it is changed later in the conversation. */
  function givenFor(d: Draft | null, at: number): Given | undefined {
    const before = (chat?.messages.slice(0, at) ?? []).filter((m) => m.role === 'user');
    return before.at(-1)?.given ?? [...before].reverse().find((m) => m.given && d?.queries.every((q) => m.given!.queries.some((g) => g.name === q.name)))?.given;
  }

  function send(text = draft) {
    if (!connId || !text.trim() || running) return;
    app.aiDraft[connId] = '';
    pinned = true;
    void app.askAi(connId, text);
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    } else if (e.key === 'Escape' && running && connId) {
      void app.stopAi(connId);
    }
  }

  // The box grows with what is typed or put in it.
  $effect(() => {
    void draft;
    const el = input;
    if (!el) return;
    el.style.height = 'auto';
    el.style.height = Math.min(el.scrollHeight, 220) + 'px';
  });

  async function addFolder() {
    if (isTauri) {
      const p = await pickFolder();
      if (p && !folders.includes(p)) folders = [...folders, p];
    } else if (typedFolder.trim()) {
      if (!folders.includes(typedFolder.trim())) folders = [...folders, typedFolder.trim()];
      typedFolder = '';
    }
  }

  async function saveKnowledge() {
    if (!connId) return;
    saving = true;
    knowError = null;
    try {
      await app.saveKnowledge(connId, { folders, notes });
      const k = app.aiKnowledge[connId];
      folders = [...k.folders];
      notes = k.notes;
      savedKnow = JSON.stringify({ folders, notes });
      app.notify(tr('Conhecimento guardado. Vale para as próximas conversas.', 'Knowledge saved. It applies to the next conversations.'), 'ok');
    } catch (e) {
      knowError = String((e as Error).message ?? e);
    } finally {
      saving = false;
    }
  }

  async function saveSettings() {
    try {
      await app.saveAiConfig(claudePath.trim(), model.trim());
      app.notify(app.aiStatus?.found ? tr('Configurações do assistente guardadas.', 'Assistant settings saved.') : tr('Guardado, mas o Claude Code ainda não foi encontrado.', 'Saved, but Claude Code has not been found yet.'), app.aiStatus?.found ? 'ok' : 'error');
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    }
  }

  function base(path: string) {
    return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
  }

  /** A line about one thing the assistant did. */
  function toolLine(e: AiEvent): { icon: string; label: string; detail: string; sql: boolean } {
    const name = (e.tool ?? '').replace(/^mcp__sonda__/, '');
    switch (name) {
      case 'Read':
        return { icon: 'script', label: tr(`Leu ${base(e.text)}`, `Read ${base(e.text)}`), detail: e.text, sql: false };
      case 'Glob':
        return { icon: 'folder', label: tr('Procurou arquivos', 'Searched for files'), detail: e.text, sql: false };
      case 'Grep':
        return { icon: 'search', label: tr(`Buscou “${e.text.split(' · ')[0]}”`, `Searched for “${e.text.split(' · ')[0]}”`), detail: e.text, sql: false };
      case 'run_query':
        return { icon: 'play', label: tr('Consultou o banco', 'Queried the database'), detail: e.text, sql: true };
      case 'explain_query':
        return { icon: 'plan', label: tr('Viu o plano de uma consulta', "Looked at a query's plan"), detail: e.text, sql: true };
      case 'describe_table':
        return { icon: 'table', label: tr(`Olhou a tabela ${e.text}`, `Looked at the table ${e.text}`), detail: '', sql: false };
      case 'list_tables':
        return { icon: 'schema', label: e.text ? tr(`Listou as tabelas de ${e.text}`, `Listed the tables of ${e.text}`) : tr('Listou as tabelas', 'Listed the tables'), detail: '', sql: false };
      default:
        return { icon: 'dots', label: name || tr('Usou uma ferramenta', 'Used a tool'), detail: e.text, sql: false };
    }
  }

  function textOf(m: AiMessage) {
    return (m.events ?? []).filter((e) => e.kind === 'text').map((e) => e.text).join('\n\n');
  }

  async function copy(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      app.notify(tr('Copiado.', 'Copied.'), 'ok');
    } catch {
      app.notify(tr('Não consegui copiar.', "Couldn't copy."), 'error');
    }
  }

  const sqlTab = $derived(app.activeTab?.kind === 'sql' && app.activeTab.connId === connId);

  const SUGGESTIONS = $derived(joined.length ? [
    tr('O que tem em cada banco, e o que liga uns aos outros?', 'What is in each database, and what links them?'),
    tr('O que está num banco e falta nos outros?', 'What is in one database and missing in the others?'),
    tr('Escreva uma consulta que cruze as tabelas principais dos bancos.', 'Write a query that joins the main tables of the databases.'),
  ] : [
    tr('O que tem neste banco? Resuma as tabelas principais.', 'What is in this database? Summarize the main tables.'),
    tr('De onde vêm os dados das tabelas mais importantes?', 'Where does the data in the most important tables come from?'),
    tr('Quais consultas eu deveria ter prontas para acompanhar este banco?', 'Which queries should I have ready to keep track of this database?'),
  ]);
</script>

{#snippet line(parts: Inline[])}{#each parts as p, i (i)}{#if p.t === 'code'}<code>{p.v}</code>{:else if p.t === 'b'}<b>{p.v}</b>{:else if p.t === 'i'}<i>{p.v}</i>{:else}{p.v}{/if}{/each}{/snippet}

{#snippet markdown(text: string, actions = true, at = 0)}
  {#each parse(text) as b, i (i)}
    {#if b.type === 'p'}<p>{@render line(b.parts)}</p>
    {:else if b.type === 'h'}<p class="h">{@render line(b.parts)}</p>
    {:else if b.type === 'quote'}<blockquote>{@render line(b.parts)}</blockquote>
    {:else if b.type === 'list'}
      {#if b.ordered}<ol>{#each b.items as it, j (j)}<li>{@render line(it)}</li>{/each}</ol>
      {:else}<ul>{#each b.items as it, j (j)}<li>{@render line(it)}</li>{/each}</ul>{/if}
    {:else if b.type === 'table'}
      <div class="mdtable scroll-thin">
        <table>
          <thead><tr>{#each b.head as c, j (j)}<th>{@render line(c)}</th>{/each}</tr></thead>
          <tbody>{#each b.rows as r, j (j)}<tr>{#each r as c, k (k)}<td>{@render line(c)}</td>{/each}</tr>{/each}</tbody>
        </table>
      </div>
    {:else if b.type === 'code' && b.lang === 'html' && b.text.includes('application/sonda')}
      {@const d = readDraft(b.text)}
      <ReportCard draft={d} given={givenFor(d, at)} {connId} {actions} writing={running && !b.closed} />
    {:else if b.type === 'code'}
      <div class="code">
        <pre class="scroll-thin">{b.text}</pre>
        {#if actions}<div class="codebar">
          {#if b.lang === 'sql' || b.lang === ''}
            {#if sqlTab}<button class="btn sm ghost" onclick={() => connId && app.useAiSql(connId, b.text, 'insert')} title={tr('Colar no cursor do editor aberto', 'Paste at the cursor of the open editor')}><Icon name="sql" size={13} />{tr('Inserir no editor', 'Insert in editor')}</button>{/if}
            <button class="btn sm ghost" onclick={() => connId && app.useAiSql(connId, b.text, 'new')} title={tr('Abrir num editor SQL novo', 'Open in a new SQL editor')}><Icon name="plus" size={13} />{tr('Abrir em novo editor', 'Open in new editor')}</button>
          {/if}
          <button class="btn sm ghost" onclick={() => copy(b.text)}><Icon name="copy" size={13} />{tr('Copiar', 'Copy')}</button>
        </div>{/if}
      </div>
    {/if}
  {/each}
{/snippet}

<section class="ai" aria-label={tr('Assistente', 'Assistant')}>
  <header class="head">
    <div class="title">
      <span class="spark"><Icon name="sparkle" size={16} /></span>
      <div class="tt">
        <b>{tr('Assistente', 'Assistant')}</b>
        <small>{conn ? conn.name : tr('Escolha uma conexão', 'Choose a connection')}{#if connId && app.currentSchema(connId)}{' · '}{app.currentSchema(connId)}{/if}</small>
      </div>
    </div>
    <div class="acts">
      <button class="btn icon sm ghost" class:on={view === 'knowledge'} aria-label={tr('Conhecimento deste banco', 'Knowledge about this database')} title={tr('Pastas e notas que a IA lê sobre este banco', 'Folders and notes the AI reads about this database')} onclick={() => (view = view === 'knowledge' ? 'chat' : 'knowledge')} disabled={!connId}>
        <Icon name="book" size={15} />{#if connId && (app.aiKnowledge[connId]?.folders.length ?? 0) > 0}<span class="count">{app.aiKnowledge[connId].folders.length}</span>{/if}
      </button>
      <button class="btn icon sm ghost" aria-label={tr('Nova conversa', 'New conversation')} title={tr('Nova conversa', 'New conversation')} onclick={() => connId && (app.newAiChat(connId), (view = 'chat'))} disabled={!connId || !chat?.messages.length}><Icon name="plus" size={15} /></button>
      <button class="btn icon sm ghost" class:on={view === 'settings'} aria-label={tr('Configurações do assistente', 'Assistant settings')} title={tr('Claude Code e modelo', 'Claude Code and model')} onclick={() => (view = view === 'settings' ? 'chat' : 'settings')}><Icon name="gear" size={15} /></button>
    </div>
  </header>

  {#if status && !status.found && view !== 'settings'}
    <div class="setup">
      <b>{tr('O assistente usa o Claude Code deste computador', 'The assistant uses Claude Code on this computer')}</b>
      <p>{status.problem}</p>
      <ol>
        <li>{tr('Instale o Claude Code (claude.com/claude-code).', 'Install Claude Code (claude.com/claude-code).')}</li>
        <li>{tr('Num terminal, rode', 'In a terminal, run')} <code>claude</code> {tr('e entre com a sua conta do Claude.', 'and log in to your Claude account.')}</li>
        <li>{tr('Volte aqui e verifique de novo.', 'Come back here and check again.')}</li>
      </ol>
      <div class="row">
        <button class="btn sm" onclick={() => app.loadAiStatus()}><Icon name="refresh" size={13} />{tr('Verificar de novo', 'Check again')}</button>
        <button class="btn sm ghost" onclick={() => (view = 'settings')}>{tr('Indicar o caminho', 'Set the path')}</button>
      </div>
    </div>
  {/if}

  {#if view === 'knowledge' && connId}
    <div class="pane scroll-thin">
      <h3>{tr('Conhecimento de', 'Knowledge about')} {conn?.name}</h3>
      <p class="muted">{tr('A IA lê estas pastas para entender de onde os dados vêm e o que significam, por exemplo o código que carrega o banco. Ela só lê: não altera arquivos nem o banco.', "The AI reads these folders to understand where the data comes from and what it means, for example the code that loads the database. It only reads: it doesn't change files or the database.")}</p>
      {#if joined.length}<p class="muted">{tr(`Esta conexão junta ${joined.join(', ')}. O conhecimento de cada um já vale aqui; escreva só o que é da junção, como a coluna que liga um ao outro.`, `This connection joins ${joined.join(', ')}. What you wrote about each one already applies here; write only what is about joining them, such as the column that links one to the other.`)}</p>{/if}
      <div class="folders">
        {#each folders as f (f)}
          <div class="folder">
            <Icon name="folder" size={14} />
            <span class="path" title={f}><span dir="ltr">{f}</span></span>
            <button class="btn icon sm ghost" aria-label={tr(`Tirar a pasta ${f}`, `Remove the folder ${f}`)} onclick={() => (folders = folders.filter((x) => x !== f))}><Icon name="close" size={12} /></button>
          </div>
        {:else}
          <p class="empty">{tr('Nenhuma pasta ainda.', 'No folders yet.')}</p>
        {/each}
      </div>
      {#if isTauri}
        <button class="btn sm" onclick={addFolder}><Icon name="plus" size={13} />{tr('Adicionar pasta', 'Add folder')}</button>
      {:else}
        <form class="addrow" onsubmit={(e) => (e.preventDefault(), addFolder())}>
          <input class="input sm mono" bind:value={typedFolder} placeholder={tr('/caminho/da/pasta no servidor do Sonda', '/path/to/folder on the Sonda server')} spellcheck="false" />
          <button class="btn sm" disabled={!typedFolder.trim()}>Adicionar</button>
        </form>
      {/if}
      <label class="notes">
        <span>{tr('Notas sobre este banco', 'Notes about this database')}</span>
        <textarea class="input" rows="6" bind:value={notes} placeholder={tr('Ex.: as tabelas fato_* são recarregadas toda noite pelo job em etl/carga.py; valores em centavos; datas em UTC.', 'E.g. the fact_* tables are reloaded every night by the job in etl/load.py; amounts in cents; dates in UTC.')}></textarea>
      </label>
      {#if knowError}<p class="err">{knowError}</p>{/if}
      <div class="row end">
        <button class="btn sm ghost" onclick={() => (view = 'chat')}>{tr('Voltar', 'Back')}</button>
        <button class="btn sm primary" onclick={saveKnowledge} disabled={!knowDirty || saving}>{saving ? tr('Guardando…', 'Saving…') : tr('Guardar', 'Save')}</button>
      </div>
    </div>
  {:else if view === 'settings'}
    <div class="pane scroll-thin">
      <h3>Claude Code</h3>
      {#if status?.found}
        <p class="ok"><Icon name="check" size={14} />{tr('Encontrado:', 'Found:')} <span class="mono">{status.version}</span></p>
        <p class="muted mono small">{status.path}</p>
      {:else if status}
        <p class="err">{status.problem}</p>
      {/if}
      <p class="muted">{tr('O Sonda roda o Claude Code com a conta em que você entrou nele, e o uso conta no limite do seu plano. O Sonda nunca vê o seu login.', "Sonda runs Claude Code with the account you logged in to there, and the usage counts toward your plan's limit. Sonda never sees your login.")}</p>
      <label class="field">
        <span>{tr('Caminho do programa', 'Program path')}</span>
        <input class="input sm mono" bind:value={claudePath} placeholder={tr('Encontrar sozinho', 'Find automatically')} spellcheck="false" />
      </label>
      <label class="field">
        <span>{tr('Modelo', 'Model')}</span>
        <input class="input sm mono" bind:value={model} placeholder={tr('O padrão do Claude Code (ex.: opus, sonnet)', "Claude Code's default (e.g. opus, sonnet)")} spellcheck="false" />
      </label>
      <p class="muted small">{tr('O que vai para o Claude: suas perguntas, as consultas que você mandar, os nomes de tabelas e colunas, o resultado das consultas que a IA rodar e os arquivos das pastas que ela ler.', 'What goes to Claude: your questions, the queries you send, the names of tables and columns, the results of the queries the AI runs and the files it reads from the folders.')}</p>
      <div class="row end">
        <button class="btn sm ghost" onclick={() => app.loadAiStatus()}><Icon name="refresh" size={13} />{tr('Verificar', 'Check')}</button>
        <button class="btn sm primary" onclick={saveSettings}>{tr('Guardar', 'Save')}</button>
      </div>
    </div>
  {:else}
    <div class="msgs scroll-thin" bind:this={scroller} onscroll={onScroll}>
      {#if !connId}
        <p class="hint">{tr('Abra uma conexão para conversar sobre ela.', 'Open a connection to talk about it.')}</p>
      {:else if !chat?.messages.length}
        <div class="intro">
          <p>{tr('Pergunte qualquer coisa sobre', 'Ask anything about')} <b>{conn?.name}</b>{tr(', ou cole uma consulta para eu analisar. Eu consulto o banco só para leitura', ', or paste a query for me to analyze. I query the database read-only')}{#if (app.aiKnowledge[connId]?.folders.length ?? 0) > 0}{tr(' e leio as pastas de conhecimento', ' and read the knowledge folders')}{/if}.</p>
          {#if !(app.aiKnowledge[connId]?.folders.length) && !app.aiKnowledge[connId]?.notes}
            <button class="know" onclick={() => (view = 'knowledge')}><Icon name="book" size={14} /><span><b>{tr('Ensine sobre este banco', 'Teach it about this database')}</b><small>{tr('Aponte a pasta do código que monta os dados.', 'Point to the folder with the code that builds the data.')}</small></span></button>
          {/if}
          <div class="sugg">
            {#each SUGGESTIONS as s (s)}<button onclick={() => send(s)} disabled={status?.found === false}>{s}</button>{/each}
          </div>
          <p class="tip">{tr('No editor SQL, escreva', 'In the SQL editor, write')} <code>@ai</code> {tr('e o que quer numa linha e aperte', 'and what you want on one line, and press')} <Keys id="run" />.</p>
        </div>
      {:else}
        {#each chat.messages as m, mi (mi)}
          {#if m.role === 'user'}
            <div class="user">{@render markdown(m.text ?? '', false)}</div>
          {:else}
            <div class="bot">
              {#each m.events ?? [] as e, ei (ei)}
                {#if e.kind === 'text'}
                  <div class="md">{@render markdown(e.text, true, mi)}</div>
                {:else if e.kind === 'tool'}
                  {@const t = toolLine(e)}
                  {#if t.detail}
                    <details class="tool">
                      <summary><Icon name={t.icon} size={13} /><span>{t.label}</span></summary>
                      <pre class="scroll-thin" class:sql={t.sql}>{t.detail}</pre>
                    </details>
                  {:else}
                    <div class="tool plain"><Icon name={t.icon} size={13} /><span>{t.label}</span></div>
                  {/if}
                {:else if e.kind === 'toolError'}
                  <div class="toolerr" title={e.text}><Icon name="warn" size={12} /><span>{e.text}</span></div>
                {:else if e.kind === 'warning'}
                  <div class="warn"><Icon name="info" size={13} /><span>{e.text}</span></div>
                {:else}
                  <div class="error"><Icon name="warn" size={14} /><div class="md">{@render markdown(e.text)}</div></div>
                {/if}
              {/each}
              {#if m.running}
                <div class="thinking" aria-label={tr('Trabalhando', 'Working')}><span></span><span></span><span></span></div>
              {:else if textOf(m) && !m.events?.some((e) => e.kind === 'error')}
                <div class="msgacts"><button class="btn sm ghost" onclick={() => copy(textOf(m))} title={tr('Copiar a resposta', 'Copy the answer')}><Icon name="copy" size={12} /></button></div>
              {/if}
            </div>
          {/if}
        {/each}
      {/if}
    </div>

    <form class="composer" onsubmit={(e) => (e.preventDefault(), send())}>
      <textarea
        bind:this={input}
        rows="1"
        value={draft}
        oninput={(e) => connId && (app.aiDraft[connId] = e.currentTarget.value)}
        onkeydown={keydown}
        placeholder={connId ? tr('Pergunte ou cole uma consulta…', 'Ask or paste a query…') : tr('Abra uma conexão primeiro', 'Open a connection first')}
        disabled={!connId}
        spellcheck="false"
      ></textarea>
      {#if running}
        <button type="button" class="btn icon stop" aria-label={tr('Parar', 'Stop')} title={tr('Parar (Esc)', 'Stop (Esc)')} onclick={() => connId && app.stopAi(connId)}><Icon name="stop" size={14} /></button>
      {:else}
        <button class="btn icon primary" aria-label={tr('Enviar', 'Send')} title={tr('Enviar (Enter)', 'Send (Enter)')} disabled={!draft.trim() || !connId}><Icon name="send" size={15} /></button>
      {/if}
    </form>
  {/if}
</section>

<style>
  .ai {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 8px 8px 12px;
    border-bottom: 1px solid var(--line);
    min-height: 46px;
  }
  .title {
    display: flex;
    gap: 9px;
    align-items: center;
    min-width: 0;
  }
  .spark {
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 8px;
    color: var(--accent);
    background: var(--accent-soft);
    flex: none;
  }
  .tt {
    display: grid;
    min-width: 0;
    line-height: 1.2;
  }
  .tt b {
    font-size: 13.5px;
  }
  .tt small {
    color: var(--muted);
    font-size: 11.5px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .acts {
    display: flex;
    gap: 2px;
    flex: none;
  }
  .acts .on {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .acts .btn {
    position: relative;
  }
  .count {
    position: absolute;
    top: 1px;
    right: 1px;
    min-width: 13px;
    height: 13px;
    padding: 0 3px;
    border-radius: 7px;
    font: 600 9px/13px var(--font);
    background: var(--accent);
    color: var(--bg);
  }
  .setup {
    margin: 12px;
    padding: 12px 14px;
    border-radius: 10px;
    border: 1px solid color-mix(in srgb, var(--yellow) 45%, var(--line));
    background: color-mix(in srgb, var(--yellow) 8%, transparent);
    font-size: 12.5px;
  }
  .setup p {
    margin: 4px 0 8px;
    color: var(--ink-2);
  }
  .setup ol {
    margin: 0 0 10px;
    padding-left: 18px;
    color: var(--ink-2);
    line-height: 1.6;
  }
  .row {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .row.end {
    justify-content: flex-end;
    margin-top: 12px;
  }
  .pane {
    flex: 1;
    overflow: auto;
    padding: 14px 14px 18px;
    font-size: 12.5px;
  }
  .pane h3 {
    margin: 0 0 6px;
    font-size: 13.5px;
  }
  .muted {
    color: var(--muted);
    line-height: 1.5;
    margin: 0 0 10px;
  }
  .small {
    font-size: 11.5px;
  }
  .mono {
    font-family: var(--mono);
  }
  .ok {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--green);
    margin: 0 0 2px;
  }
  .err {
    color: var(--red);
    margin: 6px 0;
  }
  .folders {
    display: grid;
    gap: 4px;
    margin-bottom: 8px;
  }
  .folder {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 4px 4px 9px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--panel-2);
    color: var(--muted);
  }
  .path {
    flex: 1;
    min-width: 0;
    font: 12px var(--mono);
    color: var(--ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }
  .empty {
    color: var(--faint);
    margin: 0 0 4px;
  }
  .addrow {
    display: flex;
    gap: 6px;
  }
  .addrow .input {
    flex: 1;
  }
  .notes,
  .field {
    display: grid;
    gap: 5px;
    margin-top: 14px;
    color: var(--muted);
  }
  .notes textarea {
    resize: vertical;
    min-height: 110px;
    height: auto;
    padding: 8px 10px;
    font: 12.5px/1.5 var(--font);
  }
  .msgs {
    flex: 1;
    overflow: auto;
    padding: 12px 12px 6px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    font-size: 13px;
    line-height: 1.55;
  }
  .hint {
    color: var(--muted);
  }
  .intro {
    display: grid;
    gap: 12px;
    padding: 4px 2px;
  }
  .intro > p {
    margin: 0;
    color: var(--ink-2);
  }
  .know {
    all: unset;
    display: flex;
    gap: 10px;
    align-items: center;
    padding: 10px 12px;
    border-radius: 10px;
    border: 1px dashed color-mix(in srgb, var(--accent) 55%, var(--line));
    color: var(--accent);
    cursor: pointer;
    transition: background 0.15s;
  }
  .know:hover {
    background: var(--accent-soft);
  }
  .know:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .know span {
    display: grid;
  }
  .know b {
    color: var(--ink);
    font-size: 12.5px;
  }
  .know small {
    color: var(--muted);
    font-size: 11.5px;
  }
  .sugg {
    display: grid;
    gap: 6px;
  }
  .sugg button {
    all: unset;
    padding: 8px 11px;
    border-radius: 9px;
    background: var(--panel-2);
    border: 1px solid var(--line-soft);
    color: var(--ink-2);
    font-size: 12.5px;
    cursor: pointer;
    transition:
      border-color 0.15s,
      color 0.15s;
  }
  .sugg button:hover:not(:disabled) {
    border-color: var(--accent);
    color: var(--ink);
  }
  .sugg button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .sugg button:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .tip {
    margin: 0;
    color: var(--faint);
    font-size: 11.5px;
  }
  .user {
    align-self: flex-end;
    max-width: 90%;
    padding: 8px 12px;
    border-radius: 12px 12px 3px 12px;
    background: var(--accent-soft);
    color: var(--ink);
  }
  .bot {
    display: grid;
    gap: 6px;
  }
  .md :global(p),
  .user :global(p) {
    margin: 0 0 6px;
  }
  .md :global(p:last-child),
  .user :global(p:last-child) {
    margin-bottom: 0;
  }
  .md :global(.h) {
    font-weight: 600;
    color: var(--ink);
    margin-top: 4px;
  }
  .md :global(ul),
  .md :global(ol) {
    margin: 0 0 6px;
    padding-left: 18px;
  }
  .md :global(li) {
    margin: 2px 0;
  }
  .md :global(code),
  .user :global(code) {
    font: 0.92em var(--mono);
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--panel-3);
  }
  .md :global(blockquote) {
    margin: 0 0 6px;
    padding-left: 10px;
    border-left: 2px solid var(--line);
    color: var(--muted);
  }
  .code {
    margin: 4px 0 8px;
    border: 1px solid var(--line);
    border-radius: 9px;
    overflow: hidden;
    background: var(--bg);
  }
  .code pre {
    margin: 0;
    padding: 9px 11px;
    font: 12px/1.5 var(--mono);
    color: var(--ink);
    overflow: auto;
    max-height: 340px;
  }
  .user .code {
    background: color-mix(in srgb, var(--bg) 70%, transparent);
  }
  .user .code pre {
    max-height: 160px;
  }
  .codebar {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 3px 4px;
    border-top: 1px solid var(--line-soft);
    background: var(--panel-2);
  }
  .codebar .btn {
    font-size: 11.5px;
  }
  .mdtable {
    overflow: auto;
    margin: 4px 0 8px;
    border: 1px solid var(--line);
    border-radius: 8px;
  }
  .mdtable table {
    border-collapse: collapse;
    font-size: 12px;
    width: 100%;
  }
  .mdtable th,
  .mdtable td {
    padding: 4px 8px;
    border-bottom: 1px solid var(--line-soft);
    text-align: left;
    white-space: nowrap;
  }
  .mdtable th {
    background: var(--panel-2);
    color: var(--muted);
    font-weight: 500;
  }
  .tool {
    font-size: 12px;
    color: var(--muted);
  }
  .tool summary,
  .tool.plain {
    display: flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    padding: 2px 0;
    width: fit-content;
    list-style: none;
  }
  .tool summary::-webkit-details-marker {
    display: none;
  }
  .tool.plain {
    cursor: default;
  }
  .tool summary:hover {
    color: var(--ink-2);
  }
  .tool summary:focus-visible {
    outline: 2px solid var(--accent);
    border-radius: 4px;
  }
  .tool pre {
    margin: 4px 0 2px 19px;
    padding: 6px 9px;
    border-radius: 7px;
    background: var(--bg);
    border: 1px solid var(--line-soft);
    font: 11.5px/1.5 var(--mono);
    white-space: pre-wrap;
    word-break: break-word;
    max-height: 200px;
    overflow: auto;
  }
  .tool pre.sql {
    color: var(--teal);
  }
  .toolerr,
  .warn {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    font-size: 11.5px;
    line-height: 1.4;
  }
  .toolerr {
    color: color-mix(in srgb, var(--red) 75%, var(--muted));
    padding-left: 19px;
  }
  .toolerr span {
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  .warn {
    color: var(--yellow);
  }
  .error {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 9px 11px;
    border-radius: 9px;
    background: color-mix(in srgb, var(--red) 10%, transparent);
    color: var(--red);
  }
  .error .md {
    color: var(--ink-2);
  }
  .thinking {
    display: flex;
    gap: 4px;
    padding: 4px 0;
  }
  .thinking span {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--muted);
    animation: pulse 1.1s infinite ease-in-out;
  }
  .thinking span:nth-child(2) {
    animation-delay: 0.15s;
  }
  .thinking span:nth-child(3) {
    animation-delay: 0.3s;
  }
  @keyframes pulse {
    0%,
    80%,
    100% {
      opacity: 0.25;
      transform: scale(0.85);
    }
    40% {
      opacity: 1;
      transform: scale(1);
    }
  }
  .msgacts {
    display: flex;
    opacity: 0;
    transition: opacity 0.15s;
  }
  .bot:hover .msgacts,
  .msgacts:focus-within {
    opacity: 1;
  }
  .composer {
    display: flex;
    gap: 6px;
    align-items: flex-end;
    padding: 10px 12px 12px;
    border-top: 1px solid var(--line);
  }
  .composer textarea {
    flex: 1;
    resize: none;
    min-height: 36px;
    max-height: 220px;
    padding: 8px 11px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--bg);
    color: var(--ink);
    font: 13px/1.45 var(--font);
    outline: none;
    transition: border-color 0.15s;
  }
  .composer textarea:focus {
    border-color: var(--accent);
  }
  .composer .btn {
    height: 36px;
    width: 36px;
  }
  .stop {
    color: var(--red);
  }
  @media (prefers-reduced-motion: reduce) {
    .thinking span {
      animation: none;
      opacity: 0.6;
    }
    .know,
    .sugg button,
    .msgacts,
    .composer textarea {
      transition: none;
    }
  }
</style>
