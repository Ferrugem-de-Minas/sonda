<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { connections } from '../../state/connections.svelte';
  import { journal } from '../../state/journal.svelte';
  import type { HistoryTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import Icon from '../../components/Icon.svelte';

  let { tab }: { tab: HistoryTab } = $props();
  let open = $state<number | null>(null);
  const shown = $derived.by(() => {
    const q = tab.filter.trim().toLowerCase();
    return journal.all.filter((h) => (!tab.connId || h.connId === tab.connId) && (!tab.onlyErrors || !h.ok) && (!q || h.sql.toLowerCase().includes(q)));
  });
  const used = $derived([...new Set(journal.all.map((h) => h.connId))].flatMap((id) => connections.get(id) ?? []));
  let most = $state(200);
  const day = (at: number) => new Date(at).toLocaleDateString(locale, { weekday: 'long', day: 'numeric', month: 'long' });
  const took = (ms: number) => (ms < 1000 ? `${ms.toFixed(ms < 10 ? 1 : 0)} ms` : `${(ms / 1000).toFixed(1)} s`);
</script>

<div class="hist">
  <header>
    <h2>{tr('Histórico de comandos', 'Command history')}</h2>
    <input class="input" placeholder={tr('Procurar no SQL', 'Search the SQL')} aria-label={tr('Procurar no SQL', 'Search the SQL')} bind:value={tab.filter} />
    <select class="input" aria-label={tr('Conexão', 'Connection')} bind:value={tab.connId}>
      <option value="">{tr('Todas as conexões', 'All connections')}</option>
      {#each used as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
    </select>
    <label><input type="checkbox" bind:checked={tab.onlyErrors} />{tr('Só com erro', 'Only errors')}</label>
    <span class="grow"></span>
    <button class="btn ghost" disabled={!journal.all.length} onclick={() => ui.confirm({ title: tr('Limpar o histórico?', 'Clear the history?'), body: tr('Os comandos guardados neste computador somem. Os scripts ficam.', 'The commands kept on this computer are gone. The scripts stay.'), buttons: [{ label: tr('Limpar', 'Clear'), tone: 'danger', action: () => journal.clear() }] })}>{tr('Limpar', 'Clear')}</button>
  </header>
  <div class="list scroll-thin">
    {#each shown.slice(0, most) as h, i (h.at + ':' + i)}
      {#if i === 0 || day(shown[i - 1].at) !== day(h.at)}<h3>{day(h.at)}</h3>{/if}
      <div class="item" class:bad={!h.ok}>
        <button class="line" aria-expanded={open === i} onclick={() => (open = open === i ? null : i)}>
          <time>{new Date(h.at).toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' })}</time>
          <code>{h.sql.replace(/\s+/g, ' ').slice(0, 300)}</code>
          <span class="c">{connections.get(h.connId)?.name ?? tr('conexão excluída', 'deleted connection')}</span>
          <span class="ms">{h.ok ? took(h.ms) : tr('erro', 'error')}</span>
        </button>
        {#if open === i}
          <pre>{h.sql}</pre>
          {#if h.error}<p>{h.error}</p>{/if}
          <div class="acts">
            <button class="btn sm" onclick={() => workspace.newSqlTab(connections.get(h.connId) ? h.connId : undefined, h.sql)}><Icon name="sql" size={13} />{tr('Abrir no editor', 'Open in editor')}</button>
            <button class="btn sm ghost" onclick={() => (navigator.clipboard?.writeText(h.sql), ui.notify(tr('SQL copiado.', 'SQL copied.'), 'ok'))}>{tr('Copiar', 'Copy')}</button>
          </div>
        {/if}
      </div>
    {:else}
      <p class="none">{journal.all.length ? tr('Nenhum comando com esse filtro.', 'No commands with this filter.') : tr('Os comandos que você rodar aparecem aqui, de todas as conexões.', 'The commands you run appear here, from every connection.')}</p>
    {/each}
    {#if shown.length > most}<button class="btn" onclick={() => (most += 300)}>{tr('Mostrar mais', 'Show more')}</button>{/if}
  </div>
</div>

<style>
  .hist {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
    padding: 12px 18px;
    border-bottom: 1px solid var(--line);
    font-size: 13px;
  }
  h2 {
    margin: 0 8px 0 0;
    font: 600 16px var(--display);
  }
  header label {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .grow {
    flex: 1;
  }
  .list {
    flex: 1;
    overflow: auto;
    padding: 0 18px 18px;
  }
  h3 {
    margin: 18px 0 6px;
    font: 600 12.5px var(--font);
    color: var(--muted);
  }
  h3::first-letter {
    text-transform: uppercase;
  }
  .line {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: baseline;
    gap: 14px;
    padding: 6px 8px;
    border-radius: 6px;
    cursor: pointer;
    font-size: 12.5px;
  }
  .line:hover {
    background: var(--panel-2);
  }
  .line:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  time,
  .ms {
    font: 12px var(--mono);
    color: var(--muted);
    white-space: nowrap;
  }
  .ms {
    width: 64px;
    text-align: right;
  }
  code {
    flex: 1;
    font: 12.5px var(--mono);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .c {
    color: var(--muted);
    white-space: nowrap;
  }
  .bad .ms,
  .item p {
    color: var(--red);
  }
  pre {
    margin: 4px 8px;
    padding: 10px 12px;
    max-height: 320px;
    overflow: auto;
    border-radius: 8px;
    background: var(--panel-2);
    font: 12.5px/1.55 var(--mono);
    white-space: pre-wrap;
  }
  .item p {
    margin: 6px 8px;
    font-size: 12.5px;
  }
  .acts {
    display: flex;
    gap: 8px;
    margin: 6px 8px 12px;
  }
  .none {
    margin-top: 24px;
    color: var(--muted);
    font-size: 13px;
  }
</style>
