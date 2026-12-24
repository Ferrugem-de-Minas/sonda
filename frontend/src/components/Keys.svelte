<script lang="ts">
  /** The keys of a shortcut, one by one. */
  import { prefs } from '../state/prefs.svelte';
  import { keyNames, keysOf } from '../lib/shortcuts';
  let { id }: { id: string } = $props();
</script>

{#each keyNames(keysOf(id, prefs.settings.shortcuts)) as k, i (i)}{#if i}{' '}{/if}<kbd>{k}</kbd>{/each}
