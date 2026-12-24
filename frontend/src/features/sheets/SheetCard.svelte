<script lang="ts">
  /** On the home screen, while Claude is there: the files already turned into tables, and a new one. */
  import { locale, tr } from '../../lib/i18n';
  import { sheets } from '../../state/sheets.svelte';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';
</script>

{#if sheets.active}
  <section aria-labelledby="sheetstitle">
    <h2 id="sheetstitle">{tr('Arquivos', 'Files')}</h2>
    {#each sheets.list.slice(0, 5) as s (s.table)}
      <button class="line" title={s.file} onclick={() => (ui.dialog = { kind: 'cross', table: s.table })}><Icon name="table" size={14} /><span>{s.table}</span><small>{tr(`cruzar · ${s.rows.toLocaleString(locale)} linhas de ${s.file}, ${new Date(s.at).toLocaleDateString(locale)}`, `cross · ${s.rows.toLocaleString(locale)} rows of ${s.file}, ${new Date(s.at).toLocaleDateString(locale)}`)}</small></button>
    {/each}
    <button class="line" onclick={() => (ui.dialog = { kind: 'sheet' })}><Icon name="plus" size={14} /><span>{tr('Arquivo para tabela', 'File to table')}</span><small>{tr('Excel, CSV, JSON, log… qualquer arquivo com dados: o Claude prepara e você cruza com o banco', 'Excel, CSV, JSON, log… any file with data: Claude prepares it and you cross it with a database')}</small></button>
  </section>
{/if}

<style>
  section { max-width: 940px; margin: 0 auto 30px; }
  h2 { margin: 0 0 8px; font: 600 14px var(--font); color: var(--muted); }
  .line { all: unset; box-sizing: border-box; width: 100%; display: flex; align-items: center; gap: 10px; padding: 7px 10px; border-radius: 7px; cursor: pointer; font-size: 13.5px; }
  .line:hover { background: var(--panel-2); }
  .line:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  .line span { flex: 1; }
  small { color: var(--muted); font-size: 12px; }
</style>
