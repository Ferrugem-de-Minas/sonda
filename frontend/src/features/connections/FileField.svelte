<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { isTauri } from '../../api';

  let { label, value = $bindable(), placeholder = '', required = false, hint = '' }: { label: string; value: string; placeholder?: string; required?: boolean; hint?: string } = $props();

  async function browse() {
    const { open } = await import('@tauri-apps/plugin-dialog');
    const f = await open({ multiple: false, title: label });
    if (typeof f === 'string') value = f;
  }
</script>

<label>
  <span>{label}</span>
  <div>
    <input class="input mono" bind:value {placeholder} {required} spellcheck="false" />
    {#if isTauri}<button type="button" class="btn" onclick={browse}>{tr('Escolher…', 'Browse…')}</button>{/if}
  </div>
  {#if hint}<small>{hint}</small>{/if}
</label>

<style>
  label {
    display: grid;
    gap: 5px;
    grid-column: 1 / -1;
  }
  span {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  div {
    display: flex;
    gap: 8px;
  }
  input {
    flex: 1;
    min-width: 0;
    font-family: var(--mono);
  }
  small {
    color: var(--muted);
    font-size: 11.5px;
  }
</style>
