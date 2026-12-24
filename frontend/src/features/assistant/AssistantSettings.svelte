<script lang="ts">
  /** Which Claude Code and which model the assistant uses. */
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';

  let { open }: { open: boolean } = $props();

  const status = $derived(assistant.status);
  let claudePath = $state('');
  let model = $state('');

  $effect(() => {
    if (status) {
      claudePath = status.config.claudePath ?? '';
      model = status.config.model ?? '';
    }
  });

  async function saveSettings() {
    try {
      await assistant.saveConfig(claudePath.trim(), model.trim());
      ui.notify(assistant.status?.found ? tr('Configurações do assistente guardadas.', 'Assistant settings saved.') : tr('Guardado, mas o Claude Code ainda não foi encontrado.', 'Saved, but Claude Code has not been found yet.'), assistant.status?.found ? 'ok' : 'error');
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }
</script>

{#if open}
  <div class="pane scroll-thin">
    <h3>Claude Code</h3>
    {#if status?.found}
      <p class="ok"><Icon name="check" size={14} />{tr('Encontrado:', 'Found:')} <span class="mono">{status.version}</span></p>
      <p class="muted mono small">{status.path}</p>
    {:else if status}
      <p class="err">{status.problem}</p>
    {/if}
    <p class="muted">{tr('O Sonda roda o Claude Code com a conta em que você entrou nele, e o uso conta no limite do seu plano. O Sonda nunca vê o seu login.', "Sonda runs Claude Code with the account you logged in to there, and the usage counts toward your plan's limit. Sonda never sees your login.")}</p>
    <label class="field">
      <span>{tr('Caminho do programa', 'Program path')}</span>
      <input class="input sm mono" bind:value={claudePath} placeholder={tr('Encontrar sozinho', 'Find automatically')} spellcheck="false" />
    </label>
    <label class="field">
      <span>{tr('Modelo', 'Model')}</span>
      <input class="input sm mono" bind:value={model} placeholder={tr('O padrão do Claude Code (ex.: opus, sonnet)', "Claude Code's default (e.g. opus, sonnet)")} spellcheck="false" />
    </label>
    <p class="muted small">{tr('O que vai para o Claude: suas perguntas, as consultas que você mandar, os nomes de tabelas e colunas, o resultado das consultas que a IA rodar e os arquivos das pastas que ela ler.', 'What goes to Claude: your questions, the queries you send, the names of tables and columns, the results of the queries the AI runs and the files it reads from the folders.')}</p>
    <div class="row end">
      <button class="btn sm ghost" onclick={() => assistant.loadStatus()}><Icon name="refresh" size={13} />{tr('Verificar', 'Check')}</button>
      <button class="btn sm primary" onclick={saveSettings}>{tr('Guardar', 'Save')}</button>
    </div>
  </div>
{/if}

<style>
  .row {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .row.end {
    justify-content: flex-end;
    margin-top: 12px;
  }
  .pane {
    flex: 1;
    overflow: auto;
    padding: 14px 14px 18px;
    font-size: 12.5px;
  }
  .pane h3 {
    margin: 0 0 6px;
    font-size: 13.5px;
  }
  .muted {
    color: var(--muted);
    line-height: 1.5;
    margin: 0 0 10px;
  }
  .small {
    font-size: 11.5px;
  }
  .mono {
    font-family: var(--mono);
  }
  .ok {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--green);
    margin: 0 0 2px;
  }
  .err {
    color: var(--red);
    margin: 6px 0;
  }
  .field {
    display: grid;
    gap: 5px;
    margin-top: 14px;
    color: var(--muted);
  }
</style>
