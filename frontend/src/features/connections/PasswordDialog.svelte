<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';

  let { connId }: { connId: string } = $props();
  const conn = $derived(connections.get(connId));
  let password = $state('');
  let busy = $state(false);
  let input: HTMLInputElement | undefined = $state();
  $effect(() => input?.focus());

  async function go(e: Event) {
    e.preventDefault();
    busy = true;
    const ok = await connections.connect(connId, password);
    busy = false;
    if (ok) ui.dialog = null;
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (ui.dialog = null)} />

<div class="backdrop" role="presentation" onclick={() => (ui.dialog = null)}></div>
<div class="dialog" role="dialog" aria-modal="true" aria-labelledby="pwtitle"><form onsubmit={go}>
  <div class="icon"><Icon name="lock" size={18} /></div>
  <h2 id="pwtitle">{tr('Senha para', 'Password for')} {conn?.name}</h2>
  <p class="who">{conn?.user}@{conn?.host}{conn?.port ? ':' + conn.port : ''}</p>
  <input class="input mono" type="password" bind:this={input} bind:value={password} autocomplete="current-password" aria-label={tr('Senha', 'Password')} />
  {#if connections.connectErrors[connId]}<p class="err">{connections.connectErrors[connId]}</p>{/if}
  <p class="note">{tr('Fica só na memória até você fechar o programa.', 'Kept only in memory until you close the program.')}</p>
  <div class="actions">
    <button type="button" class="btn ghost" onclick={() => (ui.dialog = null)}>{tr('Cancelar', 'Cancel')}</button>
    <button type="submit" class="btn primary" disabled={busy}>{busy ? tr('Conectando…', 'Connecting…') : tr('Conectar', 'Connect')}</button>
  </div>
</form></div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(4, 8, 24, 0.55);
    z-index: 40;
  }
  .dialog {
    position: fixed;
    z-index: 41;
    left: 50%;
    top: 38%;
    transform: translate(-50%, -50%);
    width: min(380px, calc(100vw - 24px));
    padding: 20px 22px 18px;
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 12px;
    box-shadow: var(--shadow);
  }
  .icon {
    width: 36px;
    height: 36px;
    border-radius: 9px;
    display: grid;
    place-items: center;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h2 {
    margin: 12px 0 2px;
    font: 600 16px var(--display);
  }
  .who {
    margin: 0 0 12px;
    font: 12px var(--mono);
    color: var(--muted);
  }
  input {
    width: 100%;
  }
  .err {
    color: var(--red);
    font-size: 12.5px;
    margin: 8px 0 0;
  }
  .note {
    margin: 8px 0 0;
    font-size: 11.5px;
    color: var(--faint);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
  .mono {
    font-family: var(--mono);
  }
</style>
