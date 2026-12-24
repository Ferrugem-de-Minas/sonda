<script lang="ts">
  /** The panel at the right: details of what is selected, or the assistant. */
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import DetailsPanel from '../details/DetailsPanel.svelte';
  import AiPanel from '../assistant/AiPanel.svelte';
  import Icon from '../../components/Icon.svelte';

  const active = $derived(workspace.activeTab);
</script>

<aside class="assist">
  <div class="ptabs" role="tablist">
    {#if ['sql', 'table'].includes(active?.kind ?? '')}<button role="tab" aria-selected={ui.shownPanel === 'details'} onclick={() => ui.showPanel('details')}>{tr('Detalhes', 'Details')}</button>{/if}
    <button role="tab" aria-selected={ui.shownPanel === 'assistant'} onclick={() => ui.showPanel('assistant')}>{tr('Assistente', 'Assistant')}</button>
    <button class="close" aria-label={tr('Fechar o painel', 'Close the panel')} title={tr('Fechar', 'Close') + prefs.hint(ui.shownPanel ?? 'details')} onclick={() => ui.showPanel(null)}><Icon name="close" size={13} /></button>
  </div>
  <div class="pbody">{#if ui.shownPanel === 'details'}<DetailsPanel />{:else}<AiPanel />{/if}</div>
</aside>

<style>
  .assist {
    min-height: 0;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    border-left: 1px solid var(--line);
    background: var(--panel);
  }
  .pbody {
    flex: 1;
    min-height: 0;
  }
  .ptabs {
    display: flex;
    gap: 14px;
    flex: none;
    height: 34px;
    padding: 0 8px 0 14px;
    border-bottom: 1px solid var(--line);
  }
  .ptabs button {
    all: unset;
    display: grid;
    align-items: center;
    font-size: 12.5px;
    color: var(--muted);
    border-bottom: 2px solid transparent;
    cursor: pointer;
  }
  .ptabs button:hover,
  .ptabs [aria-selected='true'] {
    color: var(--ink);
  }
  .ptabs [aria-selected='true'] {
    font-weight: 600;
    border-bottom-color: var(--accent);
  }
  .ptabs button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .ptabs .close {
    margin-left: auto;
    padding: 0 6px;
  }
</style>
