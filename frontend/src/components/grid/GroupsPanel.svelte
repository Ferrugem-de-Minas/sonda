<script lang="ts">
  /** The groups of the loaded rows, with how many each has. */
  import type { ColumnInfo } from '../../api/types';
  import { locale, tr } from '../../lib/i18n';
  import Icon from '../Icon.svelte';
  import { showCell, type Group } from './cells';

  let {
    columns,
    groups,
    by,
    pick,
    sum = $bindable(),
    loaded,
    truncated,
    onPick,
    onToggle,
    onClose,
  }: {
    columns: ColumnInfo[];
    groups: Group[];
    by: number[];
    /** The group the grid is narrowed to. */
    pick: string | null;
    sum: number | null;
    loaded: number;
    truncated: boolean;
    onPick: (key: string) => void;
    onToggle: (col: number) => void;
    onClose: () => void;
  } = $props();

  const largest = $derived(groups.length ? groups[0].count : 1);
  const numericCols = $derived(columns.map((c, i) => ({ c, i })).filter((x) => x.c.kind === 'number'));
  const fmtNum = (n: number) => n.toLocaleString(locale, { maximumFractionDigits: 2 });
</script>

<aside class="groups">
  <header>
    <div class="gt">
      <b>{tr('Grupos', 'Groups')}</b>
      <span class="muted">{groups.length.toLocaleString(locale)} {tr('em', 'in')} {loaded.toLocaleString(locale)} {truncated ? tr('linhas carregadas', 'loaded rows') : tr('linhas', 'rows')}</span>
    </div>
    <button class="btn sm icon ghost" aria-label={tr('Fechar agrupamento', 'Close grouping')} title={tr('Parar de agrupar', 'Stop grouping')} onclick={onClose}><Icon name="close" size={13} /></button>
  </header>
  <div class="gby">
    {#each by as ci (ci)}
      <span class="tag"><Icon name="group" size={11} />{columns[ci].name}<button aria-label={tr(`Tirar ${columns[ci].name}`, `Remove ${columns[ci].name}`)} onclick={() => onToggle(ci)}><Icon name="close" size={10} /></button></span>
    {/each}
    {#if numericCols.length}
      <select class="input sm" aria-label={tr('Somar uma coluna por grupo', 'Sum a column per group')} bind:value={sum}>
        <option value={null}>{tr('só contar', 'count only')}</option>
        {#each numericCols as n (n.i)}<option value={n.i}>{tr('somar', 'sum')} {n.c.name}</option>{/each}
      </select>
    {/if}
  </div>
  {#if truncated}<p class="gnote">{tr('Conta só o que já foi carregado. Role a grade até o fim para incluir o resto.', 'Counts only what has been loaded. Scroll the grid to the end to include the rest.')}</p>{/if}
  <ul class="glist scroll-thin" role="listbox" aria-label={tr('Grupos', 'Groups')}>
    {#each groups.slice(0, 500) as g (g.key)}
      <li>
        <button role="option" aria-selected={pick === g.key} class:on={pick === g.key} onclick={() => onPick(g.key)}>
          <span class="gv mono" class:nul={g.values.every((v) => v === null)}>{g.values.map(showCell).join(' · ')}</span>
          <span class="gc">{g.count.toLocaleString(locale)}{#if sum !== null}<small>{fmtNum(g.sum)}</small>{/if}</span>
          <span class="gbar" style:width="{(g.count / largest) * 100}%"></span>
        </button>
      </li>
    {/each}
    {#if groups.length > 500}<li class="gnote">{tr('e mais', 'and')} {(groups.length - 500).toLocaleString(locale)} {tr('grupos', 'more groups')}</li>{/if}
  </ul>
</aside>

<style>
  .groups {
    width: 290px;
    flex: none;
    border-left: 1px solid var(--line);
    background: var(--panel-2);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .groups header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
  }
  .gt {
    flex: 1;
    display: flex;
    flex-direction: column;
  }
  .gt .muted {
    font-size: 11.5px;
  }
  .gby {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line-soft);
  }
  .gby select {
    margin-left: auto;
    max-width: 140px;
  }
  .tag {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 4px 2px 8px;
    border-radius: 999px;
    font-size: 12px;
    color: var(--teal);
    background: color-mix(in srgb, var(--teal) 14%, transparent);
  }
  .tag button {
    all: unset;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    cursor: pointer;
  }
  .tag button:hover,
  .tag button:focus-visible {
    background: color-mix(in srgb, var(--teal) 28%, transparent);
  }
  .gnote {
    margin: 0;
    padding: 6px 10px;
    font-size: 11.5px;
    color: var(--muted);
  }
  .glist {
    list-style: none;
    margin: 0;
    padding: 4px;
    overflow: auto;
    flex: 1;
  }
  .glist button {
    all: unset;
    box-sizing: border-box;
    position: relative;
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px 8px;
    border-radius: 6px;
    cursor: pointer;
    overflow: hidden;
  }
  .glist button:hover {
    background: var(--panel-3);
  }
  .glist button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .glist button.on {
    background: color-mix(in srgb, var(--teal) 16%, var(--panel-2));
  }
  .gv {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--ink);
  }
  .gv.nul {
    color: var(--faint);
  }
  .gc {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    font: 600 12px var(--mono);
    color: var(--ink-2);
    font-variant-numeric: tabular-nums;
  }
  .gc small {
    font-weight: 400;
    font-size: 10.5px;
    color: var(--muted);
  }
  .gbar {
    position: absolute;
    left: 8px;
    bottom: 3px;
    height: 2px;
    max-width: calc(100% - 16px);
    border-radius: 2px;
    background: var(--teal);
    opacity: 0.55;
  }
</style>
