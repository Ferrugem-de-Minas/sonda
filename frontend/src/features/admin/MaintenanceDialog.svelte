<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { rpc } from '../../api';
  import { connections } from '../../state/connections.svelte';
  import { journal } from '../../state/journal.svelte';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';
  import { tools, type Tool } from '../../lib/sql/maintenance';

  let { connId, schema, tables }: { connId: string; schema: string; tables: string[] } = $props();
  const conn = $derived(connections.get(connId));
  const driver = $derived(conn?.driver ?? 'postgres');
  const list = $derived(tools(driver, schema, tables[0] ?? null));
  let pick = $state<string | null>(null);
  const tool = $derived<Tool | null>(list.find((t) => t.id === pick) ?? list[0] ?? null);
  const statements = $derived(tool ? (tables.length ? tables.map((t) => tools(driver, schema, t).find((x) => x.id === tool.id)!.sql) : [tool.sql]) : []);
  let running = $state(false);
  let log = $state<{ text: string; bad?: boolean }[]>([]);
  const session = `maintenance-${Date.now()}`;

  async function run() {
    if (!tool || running) return;
    running = true;
    log = [];
    try {
      await connections.ensureConnected(connId);
      for (const [i, sql] of statements.entries()) {
        const r = await rpc('query', { id: connId, session, sql, mode: 'all', limit: 500 });
        const name = tables[i] ?? schema;
        for (const rs of r.results) {
          journal.remember({ sql: rs.statement, connId, at: Date.now(), ms: rs.durationMs, ok: !rs.error });
          if (rs.error) log.push({ text: `${name}: ${rs.error.message}`, bad: true });
          else {
            log.push(...rs.messages.map((text) => ({ text })));
            for (const row of rs.rows) log.push({ text: row.map((v) => (v == null ? '' : String(v))).filter(Boolean).join(' · ') });
            log.push({ text: tr(`${name}: pronto em ${(rs.durationMs / 1000).toFixed(1)} s`, `${name}: done in ${(rs.durationMs / 1000).toFixed(1)} s`) });
          }
        }
      }
    } catch (e) {
      log.push({ text: String((e as Error).message ?? e), bad: true });
    } finally {
      running = false;
      void rpc('closeSession', { id: connId, session }).catch(() => {});
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !running && (ui.dialog = null)} />
<div class="modal-backdrop" role="presentation" onclick={() => !running && (ui.dialog = null)}></div>
<div class="modal" role="dialog" aria-modal="true" aria-labelledby="mttitle" style:--w="600px">
  <h2 id="mttitle">{tr('Manutenção', 'Maintenance')} · {tables.length === 1 ? tables[0] : tables.length ? tr(`${tables.length} tabelas`, `${tables.length} tables`) : schema}</h2>
  {#if !list.length}
    <p class="lead">{tr('Não há comandos de manutenção para isto neste banco.', 'There are no maintenance commands for this in this database.')}</p>
  {:else}
    <div class="opts" role="radiogroup" aria-label={tr('O que fazer', 'What to do')}>
      {#each list as t (t.id)}
        <button role="radio" aria-checked={tool?.id === t.id} class:on={tool?.id === t.id} disabled={running} onclick={() => ((pick = t.id), (log = []))}>
          <b>{t.label}{#if t.blocks}<em>{tr('trava a tabela', 'locks the table')}</em>{/if}</b><small>{t.what}</small>
        </button>
      {/each}
    </div>
    <pre class="sql">{statements.join('\n')}</pre>
    {#if log.length || running}
      <div class="log scroll-thin" aria-live="polite">
        {#each log as l, i (i)}<div class:bad={l.bad}>{l.text}</div>{/each}
        {#if running}<div><span class="spin"></span> {tr('Rodando…', 'Running…')}</div>{/if}
      </div>
    {/if}
  {/if}
  <div class="actions">
    <button class="btn ghost" onclick={() => (running ? rpc('cancel', { id: connId, session }).catch(() => {}) : (ui.dialog = null))}>{running ? tr('Cancelar', 'Cancel') : tr('Fechar', 'Close')}</button>
    {#if list.length}<button class="btn primary" disabled={running || conn?.readOnly} title={conn?.readOnly ? tr('A conexão é somente leitura.', 'The connection is read-only.') : ''} onclick={run}><Icon name="play" size={13} />{tr('Rodar', 'Run')}</button>{/if}
  </div>
</div>

<style>
  h2 {
    margin: 0 0 14px;
    font: 600 18px var(--display);
  }
  .opts {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    margin-bottom: 12px;
  }
  .opts button {
    all: unset;
    box-sizing: border-box;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--panel-2);
    cursor: pointer;
    font-size: 13px;
  }
  .opts button.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .opts button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .opts em {
    margin-left: 7px;
    color: var(--yellow);
    font: 500 11px var(--font);
  }
  small {
    display: block;
    margin-top: 3px;
    color: var(--muted);
    font-size: 12px;
  }
  .sql,
  .log {
    max-height: 150px;
    overflow: auto;
    margin: 12px 0 0;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--bg);
    font: 12px/1.55 var(--mono);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .log {
    max-height: 220px;
    color: var(--ink-2);
  }
  .bad {
    color: var(--red);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
