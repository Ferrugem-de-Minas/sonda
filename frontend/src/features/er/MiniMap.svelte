<script lang="ts">
  /** The whole diagram in the corner, with the part on the screen. */
  import type { Camera } from './camera.svelte';
  import type { Positions } from './erLayout';
  import { boundsOf, type Shapes } from './geometry';

  let { shapes, pos, camera, selected }: { shapes: Shapes; pos: Positions; camera: Camera; selected: string | null } = $props();

  const MM = { w: 176, h: 118 };
  const mini = $derived.by(() => {
    const b = boundsOf(shapes, pos);
    if (!b) return null;
    const pad = 40;
    const W = b.x2 - b.x1 + pad * 2;
    const H = b.y2 - b.y1 + pad * 2;
    const s = Math.min(MM.w / W, MM.h / H);
    const ox = (MM.w - W * s) / 2 - (b.x1 - pad) * s;
    const oy = (MM.h - H * s) / 2 - (b.y1 - pad) * s;
    return { s, ox, oy };
  });
  function miniJump(e: PointerEvent) {
    if (!mini || (e.type === 'pointermove' && e.buttons !== 1)) return;
    (e.currentTarget as Element).setPointerCapture?.(e.pointerId);
    const r = (e.currentTarget as Element).getBoundingClientRect();
    const wx = (e.clientX - r.left - mini.ox) / mini.s;
    const wy = (e.clientY - r.top - mini.oy) / mini.s;
    const v = camera.current;
    camera.set({ ...v, x: camera.size.w / 2 - wx * v.k, y: camera.size.h / 2 - wy * v.k });
  }
</script>

{#if mini}
  <svg
    class="mini"
    width={MM.w}
    height={MM.h}
    role="presentation"
    onpointerdown={(e) => {
      e.stopPropagation();
      miniJump(e);
    }}
    onpointermove={miniJump}
  >
    {#each [...shapes.values()] as s (s.t.name)}
      {@const p = pos[s.t.name]}
      {#if p}<rect class:sel={selected === s.t.name} x={mini.ox + p.x * mini.s} y={mini.oy + p.y * mini.s} width={Math.max(2, s.w * mini.s)} height={Math.max(2, s.h * mini.s)} rx="1.5" />{/if}
    {/each}
    <rect class="port" x={mini.ox + (-camera.view.x / camera.view.k) * mini.s} y={mini.oy + (-camera.view.y / camera.view.k) * mini.s} width={(camera.size.w / camera.view.k) * mini.s} height={(camera.size.h / camera.view.k) * mini.s} rx="2" />
  </svg>
{/if}

<style>

  .mini {
    position: absolute;
    right: 14px;
    bottom: 14px;
    border-radius: 10px;
    background: var(--panel);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    cursor: pointer;
  }
  .mini rect {
    fill: var(--line);
  }
  .mini rect.sel {
    fill: var(--accent);
  }
  .mini .port {
    fill: color-mix(in srgb, var(--accent) 10%, transparent);
    stroke: var(--accent);
    stroke-width: 1.2;
  }
</style>
