<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import Icon from '../../components/Icon.svelte';
  import AssistantSettings from './AssistantSettings.svelte';
  import Conversation from './Conversation.svelte';
  import KnowledgePane from './KnowledgePane.svelte';

  let view = $state<'chat' | 'knowledge' | 'settings'>('chat');
  let input = $state<HTMLTextAreaElement>();
  let talk = $state<Conversation>();

  const connId = $derived(assistant.connId);
  const conn = $derived(connections.get(connId));
  const chat = $derived(connId ? (assistant.chats[connId] ?? null) : null);
  const running = $derived(!!chat?.jobId);
  const status = $derived(assistant.status);
  const draft = $derived(connId ? (assistant.draft[connId] ?? '') : '');



  $effect(() => {
    void assistant.focus;
    queueMicrotask(() => {
      view = 'chat';
      input?.focus();
      if (input) input.selectionStart = input.selectionEnd = input.value.length;
    });
  });

  function send(text = draft) {
    if (!connId || !text.trim() || running) return;
    assistant.draft[connId] = '';
    talk?.follow();
    void assistant.ask(connId, text);
  }

  function keydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    } else if (e.key === 'Escape' && running && connId) {
      void assistant.stop(connId);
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

</script>

<section class="ai" aria-label={tr('Assistente', 'Assistant')}>
  <header class="head">
    <div class="title">
      <span class="spark"><Icon name="sparkle" size={16} /></span>
      <div class="tt">
        <b>{tr('Assistente', 'Assistant')}</b>
        <small>{conn ? conn.name : tr('Escolha uma conexão', 'Choose a connection')}{#if connId && catalog.currentSchema(connId)}{' · '}{catalog.currentSchema(connId)}{/if}</small>
      </div>
    </div>
    <div class="acts">
      <button class="btn icon sm ghost" class:on={view === 'knowledge'} aria-label={tr('Conhecimento deste banco', 'Knowledge about this database')} title={tr('Pastas e notas que a IA lê sobre este banco', 'Folders and notes the AI reads about this database')} onclick={() => (view = view === 'knowledge' ? 'chat' : 'knowledge')} disabled={!connId}>
        <Icon name="book" size={15} />{#if connId && (assistant.knowledge[connId]?.folders.length ?? 0) > 0}<span class="count">{assistant.knowledge[connId].folders.length}</span>{/if}
      </button>
      <button class="btn icon sm ghost" aria-label={tr('Nova conversa', 'New conversation')} title={tr('Nova conversa', 'New conversation')} onclick={() => connId && (assistant.newChat(connId), (view = 'chat'))} disabled={!connId || !chat?.messages.length}><Icon name="plus" size={15} /></button>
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
        <button class="btn sm" onclick={() => assistant.loadStatus()}><Icon name="refresh" size={13} />{tr('Verificar de novo', 'Check again')}</button>
        <button class="btn sm ghost" onclick={() => (view = 'settings')}>{tr('Indicar o caminho', 'Set the path')}</button>
      </div>
    </div>
  {/if}

  {#if connId}<KnowledgePane {connId} open={view === 'knowledge'} onClose={() => (view = 'chat')} />{/if}
  <AssistantSettings open={view === 'settings'} />
  {#if view === 'chat' || (view === 'knowledge' && !connId)}
    <Conversation bind:this={talk} {connId} onAsk={send} onTeach={() => (view = 'knowledge')} />

    <form class="composer" onsubmit={(e) => (e.preventDefault(), send())}>
      <textarea
        bind:this={input}
        rows="1"
        value={draft}
        oninput={(e) => connId && (assistant.draft[connId] = e.currentTarget.value)}
        onkeydown={keydown}
        placeholder={connId ? tr('Pergunte ou cole uma consulta…', 'Ask or paste a query…') : tr('Abra uma conexão primeiro', 'Open a connection first')}
        disabled={!connId}
        spellcheck="false"
      ></textarea>
      {#if running}
        <button type="button" class="btn icon stop" aria-label={tr('Parar', 'Stop')} title={tr('Parar (Esc)', 'Stop (Esc)')} onclick={() => connId && assistant.stop(connId)}><Icon name="stop" size={14} /></button>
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
    .composer textarea {
      transition: none;
    }
  }
</style>
