<script lang="ts">
  import { app } from '../lib/state.svelte';
  import Icon from './Icon.svelte';

  let { names, values, resolve }: { names: string[]; values: Record<string, string>; resolve: (v: Record<string, string> | null) => void } = $props();
  // svelte-ignore state_referenced_locally
  let form = $state<Record<string, string>>({ ...values });
  let first: HTMLInputElement | undefined = $state();
  $effect(() => {
    first?.focus();
    first?.select();
  });

  function close(v: Record<string, string> | null) {
    // Closing clears the props, so take resolve first.
    const done = resolve;
    app.dialog = null;
    done(v);
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && close(null)} />

<div class="modal-backdrop" role="presentation" onclick={() => close(null)}></div>
<div class="modal" role="dialog" aria-modal="true" aria-labelledby="vartitle" style:--w="460px">
  <form
    onsubmit={(e) => {
      e.preventDefault();
      close($state.snapshot(form));
    }}
  >
    <h2 id="vartitle"><Icon name="braces" size={16} /> Valores das variáveis</h2>
    <p class="lead">Cada valor entra no SQL do jeito que você escrever. Texto vai entre aspas: <code>'São Paulo'</code>.</p>
    <div class="vars">
      {#each names as n, i (n)}
        <label>
          <span class="mono">{n}</span>
          {#if i === 0}
            <input class="input mono" bind:this={first} bind:value={form[n]} spellcheck="false" placeholder="NULL, 42, 'texto'…" />
          {:else}
            <input class="input mono" bind:value={form[n]} spellcheck="false" placeholder="NULL, 42, 'texto'…" />
          {/if}
        </label>
      {/each}
    </div>
    <div class="actions">
      <button type="button" class="btn ghost" onclick={() => close(null)}>Cancelar</button>
      <button type="submit" class="btn primary"><Icon name="play" size={13} />Executar</button>
    </div>
  </form>
</div>

<style>
  h2 {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  code {
    font-family: var(--mono);
    color: var(--yellow);
  }
  .vars {
    display: grid;
    gap: 8px;
    max-height: 50vh;
    overflow: auto;
  }
  label {
    display: grid;
    grid-template-columns: 130px 1fr;
    align-items: center;
    gap: 10px;
  }
  label span {
    color: var(--teal);
    font-size: 13px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  input {
    width: 100%;
  }
</style>
