<script lang="ts">
  import { locale, tr } from '../lib/i18n';
  import type { Cell } from '../api/types';

  let { x, y, name, picked, load, onPick, onClose }: { x: number; y: number; name: string; picked: Cell[] | null; load: () => Promise<{ value: Cell; count: number }[]>; onPick: (values: Cell[] | null) => void; onClose: () => void } = $props();

  let list = $state.raw<{ value: Cell; count: number }[] | null>(null);
  let error = $state<string | null>(null);
  let find = $state('');
  // svelte-ignore state_referenced_locally
  let on = $state.raw(new Set<Cell>(picked ?? []));
  let el: HTMLDivElement | undefined = $state();
  // svelte-ignore state_referenced_locally
  let pos = $state({ x, y });
  // svelte-ignore state_referenced_locally
  load().then((l) => (list = l), (e) => (error = String(e?.message ?? e)));
  $effect(() => {
    void list;
    if (!el) return;
    const r = el.getBoundingClientRect();
    pos = { x: Math.max(8, Math.min(x, innerWidth - r.width - 8)), y: Math.max(8, Math.min(y, innerHeight - r.height - 8)) };
  });
  const text = (v: Cell) => (v === null ? 'NULL' : v === '' ? tr('(vazio)', '(empty)') : String(v));
  const shown = $derived((list ?? []).filter((i) => !find || text(i.value).toLowerCase().includes(find.toLowerCase())));
  function flip(v: Cell) {
    const next = new Set(on);
    if (!next.delete(v)) next.add(v);
    on = next;
  }
  const all = $derived(shown.length > 0 && shown.every((i) => on.has(i.value)));
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && onClose()} />
<div class="backdrop" role="presentation" onpointerdown={onClose}></div>
<div class="pop" bind:this={el} style:left="{pos.x}px" style:top="{pos.y}px" role="dialog" aria-label={tr(`Filtrar ${name}`, `Filter ${name}`)}>
  <!-- svelte-ignore a11y_autofocus -->
  <input class="input sm" autofocus placeholder={tr(`Valor de ${name}`, `Value of ${name}`)} aria-label={tr('Procurar valor', 'Search for a value')} bind:value={find} onkeydown={(e) => e.key === 'Enter' && on.size && onPick([...on])} />
  {#if error}<p class="bad">{error}</p>
  {:else if !list}<p><span class="spin"></span> {tr('Contando os valores…', 'Counting the values…')}</p>
  {:else}
    <label class="all"><input type="checkbox" checked={all} onchange={() => (on = all ? new Set([...on].filter((v) => !shown.some((i) => i.value === v))) : new Set([...on, ...shown.map((i) => i.value)]))} />{tr('Marcar todos', 'Check all')}</label>
    <div class="list scroll-thin">
      {#each shown.slice(0, 1000) as i (i.value)}
        <label><input type="checkbox" checked={on.has(i.value)} onchange={() => flip(i.value)} /><span class:dim={i.value === null || i.value === ''}>{text(i.value)}</span><em>{i.count.toLocaleString(locale)}</em></label>
      {:else}<p>{tr('Nenhum valor com esse texto.', 'No value with this text.')}</p>{/each}
    </div>
  {/if}
  <footer>
    {#if picked}<button class="btn sm ghost" onclick={() => onPick(null)}>{tr('Tirar filtro', 'Remove filter')}</button>{/if}
    <button class="btn sm primary" disabled={!on.size} onclick={() => onPick([...on])}>{tr('Filtrar', 'Filter')}</button>
  </footer>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 50;
  }
  .pop {
    position: fixed;
    z-index: 51;
    width: 290px;
    padding: 10px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--panel-2);
    box-shadow: var(--shadow);
    font-size: 13px;
  }
  .pop > input {
    width: 100%;
  }
  .list {
    max-height: 280px;
    overflow: auto;
  }
  label {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 3px 4px;
    border-radius: 5px;
    cursor: pointer;
  }
  .list label:hover {
    background: var(--panel-3);
  }
  .all {
    margin: 7px 0 3px;
    color: var(--muted);
  }
  .list span {
    flex: 1;
    font: 12.5px var(--mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dim,
  em {
    color: var(--muted);
  }
  em {
    font: 11.5px var(--mono);
  }
  p {
    margin: 10px 4px;
    color: var(--muted);
  }
  .bad {
    color: var(--red);
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    margin-top: 9px;
  }
</style>
