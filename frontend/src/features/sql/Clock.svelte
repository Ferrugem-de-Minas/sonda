<script lang="ts">
  /** How long something has been running. */
  import { formatMs } from '../../lib/units';

  let { since }: { since: number } = $props();

  let now = $state(performance.now());
  $effect(() => {
    const t = setInterval(() => (now = performance.now()), 100);
    return () => clearInterval(t);
  });
</script>

{formatMs(Math.max(0, now - since))}
