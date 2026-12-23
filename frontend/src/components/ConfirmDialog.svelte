<script lang="ts">
  import { tr } from '../lib/i18n';
  import { app, type ConfirmDialog } from '../state/app.svelte';

  let { d }: { d: ConfirmDialog } = $props();
  // svelte-ignore state_referenced_locally
  let value = $state(d.input?.value ?? '');
  let busy = $state(false);
  const ready = $derived(!d.input || (d.input.match === undefined ? !!value.trim() : value.trim() === d.input.match));
  let field: HTMLInputElement | undefined = $state();
  let first: HTMLButtonElement | undefined = $state();

  $effect(() => {
    if (field) {
      field.focus();
      field.select();
    } else first?.focus();
  });

  function close() {
    // Closing the dialog clears the `d` prop.
    const cancel = d.cancel;
    app.dialog = null;
    cancel?.();
  }

  async function act(i: number) {
    if (busy) return;
    if (!ready) return;
    busy = true;
    // Read everything first: closing the dialog clears the `d` prop.
    const action = d.buttons[i].action;
    const input = value.trim();
    try {
      app.dialog = null;
      await action(input);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && close()} />

<div class="modal-backdrop" role="presentation" onclick={() => close()}></div>
<div class="modal" role="alertdialog" aria-modal="true" aria-labelledby="cftitle" style:--w={d.sql ? '560px' : '440px'}>
  <form
    onsubmit={(e) => {
      e.preventDefault();
      void act(0);
    }}
  >
    <h2 id="cftitle">{d.title}</h2>
    {#if d.body}<p class="lead">{d.body}</p>{/if}
    {#if d.input}
      <label class="fld">
        <span>{d.input.label}</span>
        <input class="input mono" bind:this={field} bind:value placeholder={d.input.match} spellcheck="false" autocomplete="off" />
      </label>
    {/if}
    {#if d.sql}<pre class="sql">{d.sql}</pre>{/if}
    <div class="actions">
      <button type="button" class="btn ghost" onclick={() => close()}>{tr('Cancelar', 'Cancel')}</button>
      {#each d.buttons as b, i (i)}
        {#if i === 0}
          <button type="submit" class="btn {b.tone ?? 'primary'}" bind:this={first} disabled={busy || !ready}>{b.label}</button>
        {:else}
          <button type="button" class="btn {b.tone ?? ''}" onclick={() => act(i)} disabled={busy}>{b.label}</button>
        {/if}
      {/each}
    </div>
  </form>
</div>

<style>
  .fld {
    display: flex;
    flex-direction: column;
    gap: 5px;
    margin-bottom: 12px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .fld input {
    width: 100%;
  }
</style>
