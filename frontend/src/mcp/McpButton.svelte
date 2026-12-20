<script lang="ts">
  /** The "Claude" button: how to connect Claude Code to the app, and what it did in this session. */
  import { invoke } from '@tauri-apps/api/core';
  import Icon from '../components/Icon.svelte';
  import { locale, tr } from '../lib/i18n';
  import { history, message, undoable, undoFromScreen, type Entry } from './bridge';
  import './mcp.css';

  let open = $state(false);
  let command = $state('');
  let copied = $state(false);
  let busy = $state(false);
  let error = $state('');
  let entries = $state.raw(history.get());
  $effect(() => history.subscribe(() => (entries = history.get())));

  function show() {
    open = true;
    copied = false;
    error = '';
    void invoke<string>('mcp_command').then((c) => (command = c));
  }
  async function copy() {
    await navigator.clipboard.writeText(command);
    copied = true;
  }
  async function undo(entry: Entry) {
    busy = true;
    error = '';
    await undoFromScreen(entry).catch((e) => (error = tr(`Não consegui desfazer tudo: ${message(e)}`, `Couldn't undo everything: ${message(e)}`)));
    busy = false;
  }
  const kept = (n: number) =>
    n ? tr(` ${n} ${n === 1 ? 'item ficou como está, porque mudou' : 'itens ficaram como estão, porque mudaram'} depois.`, ` ${n} ${n === 1 ? 'item was left as it is because it' : 'items were left as they are because they'} changed afterwards.`) : '';
</script>

<svelte:window onkeydown={(e) => open && e.key === 'Escape' && (open = false)} />

<button class="btn sm ghost" onclick={show} title={tr('Usar pelo terminal com o Claude', 'Use from the terminal with Claude')}><Icon name="sql" size={14} />Claude</button>

{#if open}
  <div class="mcp-backdrop" role="presentation" onmousedown={(e) => e.target === e.currentTarget && (open = false)}>
    <div class="mcp-ask" role="dialog" aria-modal="true" aria-label={tr('Claude pelo terminal', 'Claude from the terminal')}>
      <p class="mcp-title">{tr('Claude pelo terminal', 'Claude from the terminal')}</p>
      <p>{tr('Com o Sonda aberto, peça o que quiser pelo Claude Code do terminal. Para ligar os dois, rode uma vez:', 'With Sonda open, ask for anything through Claude Code in the terminal. To connect the two, run once:')}</p>
      <div class="mcp-command">
        <code>{command}</code>
        <button type="button" onclick={copy}>{copied ? tr('Copiado', 'Copied') : tr('Copiar', 'Copy')}</button>
      </div>
      <p class="mcp-title mcp-line">{tr('Feito pelo terminal', 'Done from the terminal')}</p>
      {#each [...entries].reverse() as entry (entry.at)}
        <div class="mcp-entry">
          <p class="mcp-from">{new Date(entry.at).toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' })}</p>
          <ul>
            {#each entry.steps as s, i (i)}<li>{s.label}</li>{/each}
          </ul>
          {#if entry.undone}
            <p class="mcp-from">{tr('Desfeito.', 'Undone.')}{kept(entry.kept)}</p>
          {:else if entry.steps.some((s) => s.undo)}
            <button type="button" disabled={busy || undoable() !== entry} onclick={() => undo(entry)}>{tr('Desfazer', 'Undo')}</button>
          {/if}
        </div>
      {:else}
        <p class="mcp-from">{tr('Nada ainda nesta sessão.', 'Nothing in this session yet.')}</p>
      {/each}
      {#if error}<p class="mcp-error">{error}</p>{/if}
      <div class="mcp-buttons">
        <button type="button" onclick={() => (open = false)}>{tr('Fechar', 'Close')}</button>
      </div>
    </div>
  </div>
{/if}
