<script lang="ts">
  /** A file with data dragged over any part of the app. Only with Claude there, and with no window open. */
  import { tr } from '../../lib/i18n';
  import { isSheetFile, sheets, sheetTypes } from '../../state/sheets.svelte';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';

  let over = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const wanted = (e: DragEvent) => sheets.active && !ui.dialog && !!e.dataTransfer?.types.includes('Files');

  function drag(e: DragEvent) {
    if (!wanted(e)) return;
    e.preventDefault();
    over = true;
    // Leaving the window doesn't always say so; while the file is over it, this keeps being called.
    clearTimeout(timer);
    timer = setTimeout(() => (over = false), 250);
  }
  function drop(e: DragEvent) {
    if (!wanted(e)) return;
    e.preventDefault();
    over = false;
    const f = e.dataTransfer?.files[0];
    if (!f) return;
    if (!isSheetFile(f.name)) return ui.notify(tr(`Este tipo não. Os aceitos são ${sheetTypes()}.`, `Not this type. The accepted ones are ${sheetTypes()}.`), 'info');
    ui.dialog = { kind: 'sheet', file: f };
  }
</script>

<svelte:window ondragover={drag} ondrop={drop} />
{#if over}
  <div class="over"><div><Icon name="table" size={30} /><b>{tr('Solte para virar uma tabela', 'Drop to turn it into a table')}</b><small>{sheetTypes()}</small></div></div>
{/if}

<style>
  .over { position: fixed; inset: 0; z-index: 90; display: grid; place-items: center; background: color-mix(in srgb, var(--bg) 78%, transparent); pointer-events: none; }
  .over div { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 36px 56px; border: 2px dashed var(--accent); border-radius: 16px; background: var(--panel); }
  small { color: var(--muted); font-size: 13px; }
</style>
