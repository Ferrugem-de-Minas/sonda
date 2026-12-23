<script lang="ts">
  /** Creates or changes a calculated column, showing the values while you type. */
  import { focus } from '../lib/focus';
  import { tr } from '../lib/i18n';
  import type { Cell, ColumnInfo } from '../api/types';
  import { compile, FUNCTIONS, type ComputedColumn } from '../lib/formula';
  import Icon from './Icon.svelte';

  let { columns, rows, value, taken, note, onSave, onRemove, onClose }: {
    /** What the formula can use. */
    columns: ColumnInfo[];
    rows: Cell[][];
    value: ComputedColumn | null;
    taken: string[];
    note?: string;
    onSave: (c: ComputedColumn) => void;
    onRemove?: () => void;
    onClose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let name = $state(value?.name ?? '');
  // svelte-ignore state_referenced_locally
  let formula = $state(value?.formula ?? '');
  let area: HTMLTextAreaElement | undefined = $state();

  const names = $derived(columns.map((c) => c.name));
  const result = $derived.by((): { error: string } | { values: Cell[] } | null => {
    if (!formula.trim()) return null;
    try {
      const f = compile(formula, names);
      return { values: rows.slice(0, 4).map((r) => f(r)) };
    } catch (e) {
      return { error: (e as Error).message };
    }
  });
  const nameError = $derived(taken.some((n) => n.toLowerCase() === name.trim().toLowerCase()) ? tr('Já existe uma coluna com esse nome.', 'There is already a column with this name.') : null);
  const ready = $derived(!!result && 'values' in result && !!name.trim() && !nameError);

  function put(text: string, back = 0) {
    if (!area) return;
    const at = area.selectionStart;
    formula = formula.slice(0, at) + text + formula.slice(area.selectionEnd);
    const to = at + text.length - back;
    requestAnimationFrame(() => (area?.focus(), area?.setSelectionRange(to, to)));
  }
  const written = (n: string) => (/^[\p{L}_][\p{L}\p{N}_$]*$/u.test(n) && !/^(and|or|not|is|null|true|false)$/i.test(n) ? n : `"${n.replace(/"/g, '""')}"`);
  function save() {
    if (ready) onSave({ name: name.trim(), formula: formula.trim() });
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && onClose()} />
<div class="modal-backdrop" role="presentation" onclick={onClose}></div>
<div class="modal formula" role="dialog" aria-modal="true" aria-labelledby="ftitle" style:--w="560px">
  <h2 id="ftitle">{value ? tr('Coluna calculada', 'Calculated column') : tr('Nova coluna calculada', 'New calculated column')}</h2>
  <p class="muted">{tr('Só aparece aqui na grade. A tabela não muda.', "It only shows up here in the grid. The table doesn't change.")} {note ?? ''}</p>
  <form onsubmit={(e) => (e.preventDefault(), save())}>
    <label><span>{tr('Nome', 'Name')}</span>
      <input class="input" use:focus bind:value={name} placeholder="total" spellcheck="false" />
    </label>
    {#if nameError}<p class="bad">{nameError}</p>{/if}
    <label><span>{tr('Fórmula', 'Formula')}</span>
      <textarea class="input mono" rows="3" bind:this={area} bind:value={formula} placeholder={tr('preco * quantidade', 'price * quantity')} spellcheck="false" onkeydown={(e) => e.key === 'Enter' && (e.ctrlKey || e.metaKey) && (e.preventDefault(), save())}></textarea>
    </label>
    <div class="chips scroll-thin" role="group" aria-label={tr('Colunas', 'Columns')}>{#each names as n, i (i)}<button type="button" onclick={() => put(written(n))}>{n}</button>{/each}</div>
    <div class="chips fn scroll-thin" role="group" aria-label={tr('Funções', 'Functions')}>{#each Object.entries(FUNCTIONS) as [f, d] (f)}<button type="button" title={d.use} onclick={() => put(`${f}()`, d.max ? 1 : 0)}>{f}</button>{/each}</div>
    <div class="preview" aria-live="polite">
      {#if result && 'error' in result}<p class="bad"><Icon name="warn" size={13} />{result.error}</p>
      {:else if result && result.values.length}<span>{tr('Primeiras linhas', 'First rows')}</span>{#each result.values as v, i (i)}<code class:nul={v === null}>{v === null ? 'NULL' : String(v)}</code>{/each}
      {:else}<span>{tr('Clique numa coluna ou função para pôr na fórmula.', 'Click a column or a function to put it in the formula.')}</span>{/if}
    </div>
    <footer>
      {#if onRemove}<button type="button" class="btn danger" onclick={onRemove}><Icon name="trash" size={13} />{tr('Tirar a coluna', 'Remove the column')}</button>{/if}
      <span class="grow"></span>
      <button type="button" class="btn" onclick={onClose}>{tr('Cancelar', 'Cancel')}</button>
      <button class="btn primary" disabled={!ready}>{value ? tr('Salvar', 'Save') : tr('Adicionar', 'Add')}</button>
    </footer>
  </form>
</div>

<style>
  h2 {
    margin: 0;
  }
  p {
    margin: 4px 0 14px;
    font-size: 13px;
  }
  .muted {
    color: var(--muted);
  }
  form {
    display: grid;
    gap: 11px;
  }
  form p {
    margin: 0;
  }
  label {
    display: grid;
    gap: 5px;
    font-size: 13px;
  }
  textarea {
    height: auto;
    padding: 8px 10px;
    resize: vertical;
    line-height: 1.5;
  }
  .mono {
    font-family: var(--mono);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 5px;
    max-height: 84px;
    overflow: auto;
  }
  .chips button {
    padding: 2px 8px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--panel-2);
    color: var(--ink);
    font: 12px var(--mono);
    cursor: pointer;
  }
  .chips.fn button {
    border-color: transparent;
    background: none;
    color: var(--accent);
  }
  .chips button:hover {
    border-color: var(--accent);
  }
  .chips button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .preview {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 7px;
    min-height: 40px;
    padding: 8px 11px;
    border-radius: 8px;
    background: var(--bg);
    color: var(--muted);
    font-size: 12.5px;
  }
  code {
    max-width: 180px;
    overflow: hidden;
    padding: 1px 7px;
    border-radius: 5px;
    background: var(--panel-3);
    color: var(--ink);
    font: 12.5px var(--mono);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .nul {
    color: var(--faint);
  }
  .bad {
    display: flex;
    gap: 6px;
    color: var(--red);
    font-size: 12.5px;
  }
  footer {
    display: flex;
    gap: 8px;
  }
  .grow {
    flex: 1;
  }
</style>
