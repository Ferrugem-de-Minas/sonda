<script lang="ts">
  import Icon from './Icon.svelte';
  export interface Menu {
    x: number;
    y: number;
    items: (MenuItem | '-')[];
  }
  export interface MenuItem {
    label: string;
    icon?: string;
    hint?: string;
    danger?: boolean;
    action: () => void;
  }
  let { x, y, items, onClose }: { x: number; y: number; items: (MenuItem | '-')[]; onClose: () => void } = $props();
  let el: HTMLDivElement;
  let pos = $state({ x: 0, y: 0 });
  $effect(() => {
    const r = el.getBoundingClientRect();
    pos = { x: Math.max(8, Math.min(x, innerWidth - r.width - 8)), y: Math.max(8, Math.min(y, innerHeight - r.height - 8)) };
    (el.querySelector('button') as HTMLButtonElement | null)?.focus();
  });
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') onClose();
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const b = [...el.querySelectorAll('button')];
      const i = b.indexOf(document.activeElement as HTMLButtonElement);
      b[(i + (e.key === 'ArrowDown' ? 1 : b.length - 1)) % b.length]?.focus();
    }
  }
</script>

<svelte:window onkeydown={key} onblur={onClose} />
<div class="backdrop" role="presentation" onpointerdown={onClose} oncontextmenu={(e) => { e.preventDefault(); onClose(); }}></div>
<div class="menu" bind:this={el} style:left="{pos.x}px" style:top="{pos.y}px" role="menu">
  {#each items as it, i (i)}
    {#if it === '-'}
      <div class="sep"></div>
    {:else}
      <button role="menuitem" class:danger={it.danger} onclick={() => { onClose(); it.action(); }}>
        <span class="ic">{#if it.icon}<Icon name={it.icon} size={15} />{/if}</span>
        <span class="lb">{it.label}</span>
        {#if it.hint}<kbd>{it.hint}</kbd>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: 50; }
  .menu {
    position: fixed; z-index: 51; min-width: 210px; max-height: calc(100vh - 16px); overflow-y: auto; padding: 5px;
    background: var(--panel-2); border: 1px solid var(--line); border-radius: 10px; box-shadow: var(--shadow);
    animation: pop 0.09s ease-out;
  }
  @keyframes pop { from { opacity: 0; transform: translateY(-3px); } }
  button {
    all: unset; box-sizing: border-box; display: flex; align-items: center; gap: 9px; width: 100%;
    height: 30px; padding: 0 9px; border-radius: 6px; cursor: pointer; color: var(--ink); font-size: 13px;
  }
  button:hover, button:focus-visible { background: var(--accent); color: var(--accent-ink); }
  button:hover kbd, button:focus-visible kbd { color: inherit; background: transparent; border-color: rgba(255,255,255,.4); }
  .danger { color: var(--red); }
  .ic { width: 15px; display: grid; place-items: center; color: var(--muted); }
  button:hover .ic, button:focus-visible .ic { color: inherit; }
  .lb { flex: 1; }
  .sep { height: 1px; background: var(--line); margin: 5px 4px; }
</style>
