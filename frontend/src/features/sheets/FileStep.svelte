<script lang="ts">
  /** The file as it is, and what Claude will see of it. */
  import { locale, tr } from '../../lib/i18n';
  import type { SheetInfo } from '../../api/generated/SheetInfo';
  import type { Block } from '../../lib/extraction/source';
  import { sheetTypes } from '../../state/sheets.svelte';
  import Icon from '../../components/Icon.svelte';

  let { info, first, header, personal, wish = $bindable(), hide = $bindable(), onFile, onChoose, onSheet }: {
    info: SheetInfo | null;
    first: Block | null;
    header: number;
    /** Columns that look personal. */
    personal: string[];
    wish: string;
    hide: boolean;
    onFile: (f: File) => void;
    onChoose: () => void;
    onSheet: (sheet: string) => void;
  } = $props();
  let over = $state(false);

  function drop(e: DragEvent) {
    e.preventDefault();
    over = false;
    const f = e.dataTransfer?.files?.[0];
    if (f) onFile(f);
  }
</script>

{#if !info || !first}
  <button class="drop" class:over onclick={onChoose} ondragover={(e) => (e.preventDefault(), (over = true))} ondragleave={() => (over = false)} ondrop={drop}>
    <Icon name="upload" size={26} />
    <strong>{tr('Escolha qualquer arquivo que tenha dados', 'Choose any file that has data')}</strong>
    <span>{tr('ou arraste para cá. Não precisa estar arrumado: pode ter título no topo, total no fim, células mescladas ou nem ter colunas, como um log. Basta que cada linha seja um registro.', 'or drag it here. It doesn’t have to be tidy: it may have a title at the top, a total at the end, merged cells or no columns at all, like a log. Each line just has to be a record.')}</span>
    <small>{tr('Tipos aceitos:', 'Types accepted:')} {sheetTypes()}</small>
  </button>
{:else}
  <div class="top">
    <span>{info.total.toLocaleString(locale)} {info.total === 1 ? tr('linha', 'line') : tr('linhas', 'lines')}{info.kind === 'text' ? tr(' de texto, sem colunas', ' of text, with no columns') : ` · ${info.width} ${tr('colunas', 'columns')}`}</span>
    {#if info.sheets.length > 1}
      <label>{tr('Aba', 'Sheet')} <select class="input sm" value={info.sheet} onchange={(e) => onSheet(e.currentTarget.value)}>{#each info.sheets as s (s)}<option value={s}>{s}</option>{/each}</select></label>
    {/if}
  </div>
  <div class="raw scroll-thin">
    <table>
      <tbody>
        {#each first.rows.slice(0, 12) as r, i (i)}
          <tr class:head={i === header}><th>{first.lines[i] || ''}</th>{#each r.slice(0, 30) as c, k (k)}<td class:wide={info.width === 1} title={c.slice(0, 1000)}>{c.slice(0, 400)}</td>{/each}</tr>
        {/each}
      </tbody>
    </table>
  </div>
  <label class="fld">
    <span>{tr('Algum cuidado? (opcional)', 'Anything to watch for? (optional)')}</span>
    <textarea class="input" rows="2" bind:value={wish} placeholder={tr('CPF só com números; ignore as linhas canceladas; a coluna Obs não precisa', 'Phone with digits only; ignore the cancelled lines; the Notes column is not needed')}></textarea>
  </label>
  <label class="hide">
    <input type="checkbox" bind:checked={hide} />
    <span>{tr('Trocar nomes e documentos por outros de mentira no que o Claude vê', 'Swap names and documents for made up ones in what Claude sees')}
      <small>{tr('Vão até 34 linhas de exemplo, com os títulos, as datas e os valores. O arquivo inteiro é lido e conferido aqui, no seu computador.', 'Up to 34 sample lines go, with the titles, dates and amounts. The whole file is read and checked here, on your computer.')}</small></span>
  </label>
  {#if personal.length && !hide}<p class="note" role="alert"><Icon name="warn" size={14} />{tr(`Parece haver dado pessoal em ${personal.join(', ')}.`, `There seems to be personal data in ${personal.join(', ')}.`)}</p>{/if}
{/if}

<style>
  .drop { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 44px 20px; border: 1.5px dashed var(--line); border-radius: 12px; background: none; color: var(--ink); cursor: pointer; }
  .drop:hover, .drop.over { border-color: var(--accent); background: var(--accent-soft); }
  .drop span { max-width: 460px; color: var(--muted); font-size: 13px; line-height: 1.5; }
  .drop small { color: var(--muted); font-size: 12px; }
  .top { display: flex; align-items: center; gap: 16px; font-size: 13px; color: var(--muted); }
  .top label { display: flex; align-items: center; gap: 7px; }
  .raw { overflow: auto; max-height: 34vh; border: 1px solid var(--line); border-radius: 9px; }
  table { border-collapse: collapse; font: 12px var(--mono); }
  td, th { max-width: 190px; padding: 5px 10px; border-bottom: 1px solid var(--line); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; text-align: left; }
  .wide { max-width: none; }
  th { color: var(--muted); font-weight: 400; text-align: right; }
  .head td { font-weight: 600; background: var(--accent-soft); }
  .fld { display: flex; flex-direction: column; gap: 5px; color: var(--muted); font-size: 12.5px; }
  textarea { width: 100%; resize: vertical; line-height: 1.5; }
  .hide { display: flex; align-items: flex-start; gap: 9px; font-size: 13px; }
  .hide small { display: block; margin-top: 2px; color: var(--muted); font-size: 12px; line-height: 1.45; }
  .note { display: flex; gap: 8px; margin: 0; font-size: 13px; }
  .note :global(svg) { flex: none; margin-top: 2px; }
</style>
