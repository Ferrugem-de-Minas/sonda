<script lang="ts">
  import { tr } from '../lib/i18n';
  import JsonTree from './JsonTree.svelte';

  let {
    value,
    name = null,
    path = '$',
    depth = 0,
    openDepth = 2,
    last = true,
    onPick,
  }: {
    value: unknown;
    name?: string | number | null;
    path?: string;
    depth?: number;
    openDepth?: number;
    last?: boolean;
    onPick?: (path: string) => void;
  } = $props();

  const isArr = $derived(Array.isArray(value));
  const isObj = $derived(value !== null && typeof value === 'object');
  const entries = $derived(isObj ? (isArr ? (value as unknown[]).map((v, i) => [i, v] as const) : Object.entries(value as object)) : []);
  // svelte-ignore state_referenced_locally
  let open = $state(depth < openDepth);
  let shown = $state(200);

  const kind = $derived(value === null ? 'null' : typeof value);
  function lit(v: unknown) {
    if (v === null) return 'null';
    if (typeof v === 'string') return JSON.stringify(v);
    return String(v);
  }
  function child(k: string | number) {
    if (typeof k === 'number') return `${path}[${k}]`;
    return /^[A-Za-z_$][\w$]*$/.test(k) ? `${path}.${k}` : `${path}[${JSON.stringify(k)}]`;
  }
  function summary() {
    const n = entries.length;
    return isArr ? `${n} ${n === 1 ? tr('item', 'item') : tr('itens', 'items')}` : `${n} ${n === 1 ? tr('chave', 'key') : tr('chaves', 'keys')}`;
  }
</script>

<div class="node">
  <div class="line">
    {#if isObj && entries.length}
      <button class="tog" aria-expanded={open} aria-label={open ? tr('Recolher', 'Collapse') : tr('Expandir', 'Expand')} onclick={() => (open = !open)}>{open ? '▾' : '▸'}</button>
    {:else}
      <span class="tog sp"></span>
    {/if}
    {#if name !== null}
      <button class="key" class:idx={typeof name === 'number'} title={tr(`Copiar o caminho ${path}`, `Copy the path ${path}`)} onclick={() => onPick?.(path)}>{typeof name === 'number' ? name : JSON.stringify(name)}</button><span class="colon">:</span>
    {/if}
    {#if isObj}
      <span class="br">{isArr ? '[' : '{'}</span>
      {#if !open || !entries.length}
        {#if entries.length}<button class="more" onclick={() => (open = true)}>{summary()}</button>{/if}<span class="br">{isArr ? ']' : '}'}</span>{#if !last}<span class="comma">,</span>{/if}
      {/if}
    {:else}
      <span class="v {kind}">{lit(value)}</span>{#if !last}<span class="comma">,</span>{/if}
    {/if}
  </div>
  {#if isObj && open && entries.length}
    {#each entries.slice(0, shown) as [k, v], i (k)}
      <JsonTree value={v} name={k} path={child(k)} depth={depth + 1} {openDepth} last={i === entries.length - 1} {onPick} />
    {/each}
    {#if entries.length > shown}
      <div class="line"><span class="tog sp"></span><button class="more" onclick={() => (shown += 500)}>{tr('mostrar mais', 'show')} {Math.min(500, entries.length - shown)} {tr('de', 'more of')} {entries.length - shown} {tr('restantes', 'remaining')}</button></div>
    {/if}
    <div class="line"><span class="tog sp"></span><span class="br">{isArr ? ']' : '}'}</span>{#if !last}<span class="comma">,</span>{/if}</div>
  {/if}
</div>

<style>
  .node {
    font: 12.5px/1.6 var(--mono);
  }
  .line {
    display: flex;
    align-items: baseline;
    gap: 2px;
    white-space: nowrap;
  }
  .node .node {
    border-left: 1px dotted var(--line);
    margin-left: 6px;
    padding-left: 6px;
  }
  .tog {
    all: unset;
    width: 14px;
    flex: none;
    color: var(--faint);
    cursor: pointer;
    text-align: center;
    font-size: 10px;
  }
  .tog:hover,
  .tog:focus-visible {
    color: var(--accent);
  }
  .key {
    all: unset;
    color: var(--teal);
    cursor: pointer;
    border-radius: 3px;
  }
  .key.idx {
    color: var(--faint);
  }
  .key:hover,
  .key:focus-visible {
    background: var(--accent-soft);
    color: var(--ink);
  }
  .colon,
  .comma,
  .br {
    color: var(--muted);
  }
  .colon {
    margin-right: 5px;
  }
  .v {
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  .v.string {
    color: var(--green);
  }
  .v.number {
    color: var(--yellow);
  }
  .v.boolean {
    color: var(--accent);
  }
  .v.null {
    color: var(--faint);
    font-style: italic;
  }
  .more {
    all: unset;
    cursor: pointer;
    color: var(--muted);
    font: 11px var(--font);
    padding: 0 6px;
    margin: 0 3px;
    border-radius: 999px;
    background: var(--panel-3);
  }
  .more:hover,
  .more:focus-visible {
    color: var(--ink);
    background: var(--accent-soft);
  }
</style>
