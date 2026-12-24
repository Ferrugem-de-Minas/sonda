<script lang="ts">
  /** The square with the letters of a database. */
  import type { Dialect } from '../../api/types';
  import { badge } from '../../lib/dialects.svelte';

  let { c, big = false }: { c: { name: string; color: string; driver?: string; dialect: Dialect }; big?: boolean } = $props();
</script>

<span class="tile" class:big style:--c={c.color} aria-hidden="true">{c.driver ? badge({ driver: c.dialect, jdbc: { driver: c.driver } }) : /^(PostgreSQL|ClickHouse)$/.test(c.name) ? badge({ driver: c.dialect }) : c.name.replace(/^(amazon|google|apache) /i, '').slice(0, 2).toUpperCase()}</span>

<style>
  .tile {
    flex: none;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 8px;
    font: 700 11.5px var(--mono);
    font-style: normal;
    color: color-mix(in srgb, var(--c) 72%, var(--ink));
    background: color-mix(in srgb, var(--c) 20%, var(--panel));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--c) 45%, transparent);
  }
  .tile.big {
    width: 38px;
    height: 38px;
    font-size: 13px;
  }
</style>
