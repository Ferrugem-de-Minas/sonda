<script lang="ts">
  /** Runs the SQL of a tab and says where: connection, schema and transaction. */
  import { traits } from '../../lib/traits';
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { library } from '../../state/library.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import { projects } from '../../state/projects.svelte';
  import { runner } from '../../state/runner.svelte';
  import type { SqlTab } from '../../state/types';
  import SqlEditor from './SqlEditor.svelte';
  import Icon from '../../components/Icon.svelte';
  import Clock from './Clock.svelte';

  let { tab, editor, showHistory = $bindable(), onExplain, onAsk, onMore }: { tab: SqlTab; editor?: SqlEditor; showHistory: boolean; onExplain: () => void; onAsk: () => void; onMore: (e: MouseEvent) => void } = $props();

  const conn = $derived(connections.get(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const schemaName = $derived(runner.sqlSchema(tab));
  const canTransact = $derived(traits(dialect).transactions && !conn?.readOnly);
</script>

<div class="toolbar">
  <div class="left">
    {#if tab.running}
      <button class="btn run going" onclick={() => runner.cancel(tab)} disabled={!traits(dialect).cancels} title={traits(dialect).cancels ? tr('Cancelar o comando em andamento', 'Cancel the running command') : tr('O SQLite não permite cancelar', "SQLite can't cancel")}>
        <Icon name="stop" size={13} />{traits(dialect).cancels ? tr('Cancelar', 'Cancel') : tr('Executando', 'Running')}<span class="clock"><Clock since={tab.startedAt} /></span>
      </button>
    {:else}
      <button class="btn primary run" onclick={() => editor?.runCurrent()} title={tr('Executar o comando sob o cursor', 'Run the command under the cursor') + prefs.hint('run')}>
        <Icon name="play" size={14} />{tr('Executar', 'Run')}
        {#if prefs.keys('run')}<kbd>{prefs.keys('run')}</kbd>{/if}
      </button>
    {/if}
    <button class="btn ghost" disabled={tab.running} onclick={() => editor?.runAll()} title={tr('Executar o script inteiro', 'Run the whole script') + prefs.hint('run_script')}>
      <Icon name="playall" size={14} />Script
    </button>
    <button class="btn ghost" disabled={tab.running} onclick={onExplain} title={tr('Plano de execução do comando sob o cursor', 'Execution plan of the command under the cursor') + prefs.hint('explain')}>
      <Icon name="plan" size={14} />{tr('Plano', 'Plan')}
    </button>
    <button class="btn ghost ai" onclick={onAsk} title={tr('Perguntar ao assistente sobre o comando sob o cursor', 'Ask the assistant about the command under the cursor')} disabled={tab.aiWorking}>
      {#if tab.aiWorking}<span class="spin"></span>{tr('Escrevendo…', 'Writing…')}{:else}<Icon name="sparkle" size={14} />{tr('IA', 'AI')}{/if}
    </button>
    <button class="btn icon ghost" onclick={onMore} title={tr('Arquivo e mais opções', 'File and more options')} aria-label={tr('Mais opções', 'More options')}><Icon name="dots" size={15} /></button>
  </div>
  <div class="right">
    {#if canTransact}
      <div class="commit" class:manual={tab.manualCommit} role="group" aria-label={tr('Modo de confirmação', 'Commit mode')}>
        <button class:on={!tab.manualCommit} onclick={() => runner.setManualCommit(tab, false)} title={tr('Cada comando é salvo na hora', 'Each command is saved immediately')}>Auto</button>
        <button class:on={tab.manualCommit} onclick={() => runner.setManualCommit(tab, true)} title={tr('As alterações esperam você confirmar ou desfazer', 'Changes wait for you to commit or roll back')}>Manual</button>
      </div>
      {#if tab.inTransaction}
        <span class="txn" title={tr('Há alterações que só valem depois de confirmar', 'There are changes that only take effect after you commit')}><span class="pip"></span>{tr('Transação aberta', 'Open transaction')}</span>
        <button class="btn sm" onclick={() => runner.endTransaction(tab, true)} disabled={tab.running}><Icon name="check" size={13} />{tr('Confirmar', 'Commit')}</button>
        <button class="btn sm" onclick={() => runner.endTransaction(tab, false)} disabled={tab.running}><Icon name="undo" size={13} />{tr('Desfazer', 'Roll back')}</button>
      {/if}
    {/if}
    <label class="target" title={tr('Conexão deste editor', "This editor's connection")}>
      <span class="dot" style:background={conn?.color ?? 'var(--faint)'}></span>
      <select bind:value={tab.connId} aria-label={tr('Conexão', 'Connection')} disabled={tab.inTransaction} onchange={() => { const info = library.scripts.find((x) => x.path === tab.scriptPath); if (info) void library.setScriptMeta(info, { connId: tab.connId }); }}>
        {#each projects.choices(tab.connId) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
      </select>
    </label>
    {#if (catalog.schemas[tab.connId] ?? []).length > 1}
      <label class="target" title={tr('Esquema usado no autocompletar', 'Schema used for autocompletion')}>
        <Icon name="schema" size={13} />
        <select value={schemaName} onchange={(e) => (tab.schema = (e.target as HTMLSelectElement).value)} aria-label={tr('Esquema', 'Schema')}>
          {#each (catalog.schemas[tab.connId] ?? []).filter((s) => !s.system || s.name === schemaName) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
        </select>
      </label>
    {/if}
    <button class="btn icon ghost" class:on={showHistory} title={tr('Histórico', 'History')} aria-label={tr('Histórico', 'History')} onclick={() => (showHistory = !showHistory)}><Icon name="history" /></button>
  </div>
</div>

<style>
  .run {
    min-width: 150px;
    justify-content: center;
  }
  .clock {
    margin-left: 4px;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .commit {
    display: inline-flex;
    height: 30px;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--panel-2);
  }
  .commit button {
    all: unset;
    padding: 0 10px;
    border-radius: 5px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
    line-height: 24px;
  }
  .commit button:hover {
    color: var(--ink);
  }
  .commit button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .commit button.on {
    background: var(--panel-3);
    color: var(--ink);
    font-weight: 600;
  }
  .commit.manual button.on {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .txn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--yellow);
    font-weight: 600;
  }
  .pip {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--yellow);
    box-shadow: 0 0 0 0 color-mix(in srgb, var(--yellow) 60%, transparent);
    animation: pip 1.8s ease-out infinite;
  }
  @keyframes pip {
    70% {
      box-shadow: 0 0 0 6px transparent;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .pip {
      animation: none;
    }
  }
  .btn.on {
    color: var(--accent);
    border-color: var(--accent);
  }
  .toolbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    background: var(--panel);
    flex-wrap: wrap;
  }
  .left,
  .right {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .run kbd {
    background: rgba(255, 255, 255, 0.16);
    border-color: rgba(255, 255, 255, 0.25);
    color: inherit;
    margin-left: 2px;
  }
  .target {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 4px 0 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--panel-2);
    color: var(--muted);
  }
  .target select {
    background-color: transparent;
    border: none;
    color: var(--ink);
    height: 28px;
    outline: none;
    max-width: 180px;
    cursor: pointer;
  }
  .target select option {
    background: var(--panel-2);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .btn.on {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .ai {
    color: var(--accent);
  }
</style>
