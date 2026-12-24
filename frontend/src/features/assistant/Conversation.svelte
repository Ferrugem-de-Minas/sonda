<script lang="ts">
  /** The conversation about a connection, or what can be asked when it is empty. */
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { connections } from '../../state/connections.svelte';
  import type { AiMessage } from '../../state/types';
  import { type Draft } from '../../lib/reportPage';
  import type { Given } from '../../state/reports.svelte';
  import Keys from '../../components/Keys.svelte';
  import Icon from '../../components/Icon.svelte';
  import Markdown from './Markdown.svelte';
  import { copy } from './copy';
  import { toolLine } from './toolLine';

  let { connId, onAsk, onTeach }: { connId: string | null; onAsk: (text: string) => void; onTeach: () => void } = $props();

  const conn = $derived(connections.get(connId));
  const chat = $derived(connId ? (assistant.chats[connId] ?? null) : null);
  /** The databases that this connection joins. */
  const joined = $derived((conn?.jdbc?.sources ?? []).map((s) => connections.get(s.connectionId)?.name).filter((n) => !!n) as string[]);

  let scroller = $state<HTMLElement>();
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
  export function follow() {
    pinned = true;
  }

  /** The person's queries a page was asked for, also when it is changed later in the conversation. */
  function givenFor(d: Draft | null, at: number): Given | undefined {
    const before = (chat?.messages.slice(0, at) ?? []).filter((m) => m.role === 'user');
    return before.at(-1)?.given ?? [...before].reverse().find((m) => m.given && d?.queries.every((q) => m.given!.queries.some((g) => g.name === q.name)))?.given;
  }

  function textOf(m: AiMessage) {
    return (m.events ?? []).filter((e) => e.kind === 'text').map((e) => e.text).join('\n\n');
  }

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

<div class="msgs scroll-thin" bind:this={scroller} onscroll={onScroll}>
  {#if !connId}
    <p class="hint">{tr('Abra uma conexão para conversar sobre ela.', 'Open a connection to talk about it.')}</p>
  {:else if !chat?.messages.length}
    <div class="intro">
      <p>{tr('Pergunte qualquer coisa sobre', 'Ask anything about')} <b>{conn?.name}</b>{tr(', ou cole uma consulta para eu analisar. Eu consulto o banco só para leitura', ', or paste a query for me to analyze. I query the database read-only')}{#if (assistant.knowledge[connId]?.folders.length ?? 0) > 0}{tr(' e leio as pastas de conhecimento', ' and read the knowledge folders')}{/if}.</p>
      {#if !(assistant.knowledge[connId]?.folders.length) && !assistant.knowledge[connId]?.notes}
        <button class="know" onclick={onTeach}><Icon name="book" size={14} /><span><b>{tr('Ensine sobre este banco', 'Teach it about this database')}</b><small>{tr('Aponte a pasta do código que monta os dados.', 'Point to the folder with the code that builds the data.')}</small></span></button>
      {/if}
      <div class="sugg">
        {#each SUGGESTIONS as s (s)}<button onclick={() => onAsk(s)} disabled={assistant.status?.found === false}>{s}</button>{/each}
      </div>
      <p class="tip">{tr('No editor SQL, escreva', 'In the SQL editor, write')} <code>@ai</code> {tr('e o que quer numa linha e aperte', 'and what you want on one line, and press')} <Keys id="run" />.</p>
    </div>
  {:else}
    {#each chat.messages as m, mi (mi)}
      {#if m.role === 'user'}
        <div class="user"><Markdown text={m.text ?? ''} {connId} actions={false} /></div>
      {:else}
        <div class="bot">
          {#each m.events ?? [] as e, ei (ei)}
            {#if e.kind === 'text'}
              <div class="md"><Markdown text={e.text} {connId} writing={!!chat.jobId} given={(d) => givenFor(d, mi)} /></div>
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
              <div class="error"><Icon name="warn" size={14} /><div class="md"><Markdown text={e.text} {connId} /></div></div>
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

<style>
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
  @media (prefers-reduced-motion: reduce) {
    .thinking span {
      animation: none;
      opacity: 0.6;
    }
    .know,
  .sugg button,
  .msgacts {
      transition: none;
    }
  }
</style>
