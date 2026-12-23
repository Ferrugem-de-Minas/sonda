<script lang="ts">
  /** The keys of a shortcut, one by one. */
  import { app } from '../state/app.svelte';
  import { keyNames, keysOf } from '../lib/shortcuts';
  let { id }: { id: string } = $props();
</script>

{#each keyNames(keysOf(id, app.settings.shortcuts)) as k, i (i)}{#if i}{' '}{/if}<kbd>{k}</kbd>{/each}
