<script lang="ts">
  import { tr } from '../lib/i18n';
  import type { ConfirmDialog } from '../state/types';
  import { ui } from '../state/ui.svelte';

  let { d }: { d: ConfirmDialog } = $props();
  // svelte-ignore state_referenced_locally
  let value = $state(d.input?.value ?? '');
  // svelte-ignore state_referenced_locally
  let choice = $state(d.choice?.value ?? '');
  let busy = $state(false);
  const ready = $derived(!d.input || (d.input.match === undefined ? !!value.trim() || (!!d.choice?.alone && !!choice) : value.trim() === d.input.match));
  let field: HTMLInputElement | HTMLTextAreaElement | undefined = $state();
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
    ui.dialog = null;
    cancel?.();
  }

  async function act(i: number) {
    if (busy) return;
    if (!ready) return;
    busy = true;
    // Read everything first: closing the dialog clears the `d` prop.
    const action = d.buttons[i].action;
    const input = value.trim();
    const picked = choice;
    try {
      ui.dialog = null;
      await action(input, picked);
    } finally {
      busy = false;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && close()} />

<div class="modal-backdrop" role="presentation" onclick={() => close()}></div>
<div class="modal" role="alertdialog" aria-modal="true" aria-labelledby="cftitle" style:--w={d.sql || d.choice ? '560px' : '440px'}>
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
        {#if d.input.long}
          <textarea class="input" rows="4" bind:this={field} bind:value onkeydown={(e) => e.key === 'Enter' && (e.ctrlKey || e.metaKey) && (e.preventDefault(), void act(0))}></textarea>
        {:else}
        <input class="input mono" bind:this={field} bind:value placeholder={d.input.match} spellcheck="false" autocomplete="off" />
        {/if}
      </label>
    {/if}
    {#if d.choice}
      <fieldset class="fld">
        <legend>{d.choice.label}</legend>
        {#each d.choice.options as o (o.id)}
          <label class="opt" class:on={choice === o.id}><input type="radio" name="choice" value={o.id} bind:group={choice} /><span>{o.label}<small>{o.hint}</small></span></label>
        {/each}
      </fieldset>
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
  .fld .input {
    width: 100%;
  }
  textarea {
    resize: vertical;
    line-height: 1.5;
  }
  fieldset.fld {
    display: grid;
    grid-template-columns: 1fr 1fr;
    margin-inline: 0;
    padding: 0;
    border: 0;
  }
  legend {
    margin-bottom: 5px;
    padding: 0;
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 7px 10px;
    border: 1px solid var(--line);
    border-radius: 8px;
    color: var(--ink);
    cursor: pointer;
  }
  .opt.on {
    border-color: var(--accent);
  }
  .opt:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .opt small {
    display: block;
    color: var(--muted);
  }
</style>
