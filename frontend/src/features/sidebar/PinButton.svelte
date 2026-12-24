<script lang="ts">
  /** Keeps an object at the top of its connection. */
  import { tr } from '../../lib/i18n';
  import { library } from '../../state/library.svelte';
  import Icon from '../../components/Icon.svelte';

  let { connId, schema, name, kind }: { connId: string; schema: string; name: string; kind: string } = $props();

  const on = $derived(library.isFavorite(connId, schema, name));
</script>

<button class="pin" class:on aria-pressed={on} aria-label={on ? tr(`Soltar ${name}`, `Unpin ${name}`) : tr(`Fixar ${name}`, `Pin ${name}`)} title={on ? tr('Soltar do alto', 'Unpin from the top') : tr('Fixar no alto', 'Pin to the top')} onclick={() => library.toggleFavorite(connId, schema, name, kind)}><Icon name="pin" size={12} /></button>
