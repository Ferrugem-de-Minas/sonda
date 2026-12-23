<script lang="ts">
  import { tr } from '../../lib/i18n';
  import type { Cell, ColumnInfo } from '../../api/types';
  import { app } from '../../state/app.svelte';
  import Icon from '../../components/Icon.svelte';
  import { textTable } from '../../lib/format';

  let { columns, rows }: { columns: ColumnInfo[]; rows: Cell[][] } = $props();
  const MOST = 2000;
  const text = $derived(textTable(columns, rows.slice(0, MOST)));
</script>

<div class="text">
  <button class="btn sm" onclick={() => (navigator.clipboard?.writeText(textTable(columns, rows)), app.notify(tr('Copiado', 'Copied'), 'ok'))}><Icon name="copy" size={13} />{tr('Copiar', 'Copy')}</button>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <pre class="scroll-thin" tabindex="0">{text}{rows.length > MOST ? `\n… ${tr(`mais ${rows.length - MOST} linhas; copiar leva todas`, `${rows.length - MOST} more rows; copying takes them all`)}` : ''}</pre>
</div>

<style>
  .text {
    position: relative;
    height: 100%;
  }
  .btn {
    position: absolute;
    top: 10px;
    right: 18px;
  }
  pre {
    height: 100%;
    margin: 0;
    padding: 12px 16px;
    overflow: auto;
    font: var(--grid-font) / 1.5 var(--mono);
    color: var(--ink-2);
  }
</style>
