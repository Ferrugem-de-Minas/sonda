<script lang="ts">
  /** A short notice in the corner. */
  import { tr } from '../../lib/i18n';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';
</script>

{#if ui.toast}
  {#key ui.toast.id}
    <div class="toast {ui.toast.tone}" role="status">
      <Icon name={ui.toast.tone === 'error' ? 'warn' : 'info'} size={15} />
      <span>{ui.toast.text}</span>
      <button class="x" aria-label={tr('Fechar aviso', 'Close notice')} onclick={() => (ui.toast = null)}><Icon name="close" size={12} /></button>
    </div>
  {/key}
{/if}

<style>
  .x {
    all: unset;
    width: 20px;
    height: 20px;
    border-radius: 5px;
    display: grid;
    place-items: center;
    color: var(--faint);
    opacity: 0;
    flex: none;
  }
  .x:focus-visible {
    opacity: 1;
  }
  .x:hover {
    background: var(--panel-3);
    color: var(--ink);
  }
  .x:focus-visible {
    outline: 2px solid var(--accent);
  }
  .toast {
    position: fixed;
    right: 16px;
    bottom: 52px;
    z-index: 60;
    display: flex;
    align-items: flex-start;
    gap: 9px;
    max-width: min(440px, calc(100vw - 32px));
    padding: 11px 10px 11px 14px;
    border-radius: 10px;
    background: var(--panel-3);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    font-size: 13px;
    animation: rise 0.2s ease-out;
  }
  .toast :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .toast.error {
    border-color: color-mix(in srgb, var(--red) 50%, var(--line));
  }
  .toast.error > :global(svg) {
    color: var(--red);
  }
  .toast.ok > :global(svg) {
    color: var(--green);
  }
  .toast .x {
    opacity: 1;
  }
  @keyframes rise {
    from {
      transform: translateY(8px);
      opacity: 0;
    }
  }
</style>
