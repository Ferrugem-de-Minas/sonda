<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { around, lineDiff } from '../../lib/lineDiff';
  let { before, after }: { before: string; after: string } = $props();
  const lines = $derived(around(lineDiff(before, after)));
  const count = (k: string) => lines.filter((l) => l.kind === k).length;
</script>

{#if !lines.some((l) => l.kind === 'add' || l.kind === 'del')}
  <p>{tr('O texto é o mesmo.', 'The text is the same.')}</p>
{:else}
  <div class="diff scroll-thin" role="group" aria-label={tr(`${count('add')} linhas novas, ${count('del')} removidas`, `${count('add')} lines added, ${count('del')} removed`)}>
    <div class="in">
      {#each lines.slice(0, 5000) as l, i (i)}
        {#if l.kind === 'gap'}<div class="gap">{tr(`${l.text} linhas iguais`, `${l.text} equal lines`)}</div>
        {:else}<div class={l.kind}><span>{l.a || ''}</span><span>{l.b || ''}</span><i>{l.kind === 'add' ? '+' : l.kind === 'del' ? '−' : ''}</i><code>{l.text}</code></div>{/if}
      {/each}
    </div>
  </div>
{/if}

<style>
  .diff {
    flex: 1;
    min-height: 0;
    overflow: auto;
    font: 12.5px/1.65 var(--mono);
  }
  .in {
    width: max-content;
    min-width: 100%;
  }
  .in > div {
    display: flex;
    padding-right: 16px;
  }
  span {
    flex: none;
    width: 44px;
    padding-right: 8px;
    color: var(--faint);
    text-align: right;
    user-select: none;
  }
  i {
    flex: none;
    width: 18px;
    font-style: normal;
    text-align: center;
    user-select: none;
  }
  code {
    font: inherit;
    white-space: pre;
  }
  .add {
    background: color-mix(in srgb, var(--green) 13%, transparent);
  }
  .add i {
    color: var(--green);
  }
  .del {
    background: color-mix(in srgb, var(--red) 13%, transparent);
  }
  .del i {
    color: var(--red);
  }
  .in > .gap {
    justify-content: center;
    padding: 3px;
    background: var(--panel-2);
    color: var(--muted);
    font: 12px var(--font);
  }
  p {
    margin: 24px;
    color: var(--muted);
  }
</style>
