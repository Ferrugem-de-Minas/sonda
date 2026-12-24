<script lang="ts">
  /** The initials of an account; the shape says what it is. */
  import type { DbUser } from '../../api/generated/DbUser';

  let { u, big = false }: { u: DbUser; big?: boolean } = $props();

  function initials(n: string) {
    return n.replace(/[^\p{L}\p{N}]+/gu, ' ').trim().split(' ').slice(0, 2).map((w) => w[0]?.toUpperCase() ?? '').join('') || '?';
  }
</script>

<span class="av" class:big class:role={!u.canLogin} class:su={u.superuser}>{initials(u.name)}</span>

<style>
  .av {
    flex: none;
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 50%;
    background: color-mix(in srgb, var(--teal) 22%, var(--panel-2));
    color: var(--ink);
    font-size: 11.5px;
    font-weight: 600;
  }
  .av.role {
    border-radius: 8px;
    background: color-mix(in srgb, var(--accent) 22%, var(--panel-2));
  }
  .av.su {
    box-shadow: 0 0 0 2px var(--yellow);
  }
  .av.big {
    width: 46px;
    height: 46px;
    font-size: 16px;
  }
</style>
