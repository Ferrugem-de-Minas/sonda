<script lang="ts">
  /** With tabs of more than one database open, says which ones, goes from one to the other and joins them. */
  import { tr } from '../../lib/i18n';
  import { badge } from '../../lib/dialects.svelte';
  import { app } from '../../state/app.svelte';
  import type { JoinedConnection } from '../../api/generated/JoinedConnection';
  import type { SavedConnection } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import { aliasFor } from '../connections/alias';
  import { colorOf } from '../connections/databases';
  import { environmentOf } from '../connections/environments';

  let { list }: { list: SavedConnection[] } = $props();

  const here = $derived(app.activeTab?.connId);
  // The tab each database was on, to go back to it.
  const last: Record<string, string> = {};
  $effect(() => {
    if (app.activeTab?.connId) last[app.activeTab.connId] = app.activeTab.id;
  });
  function go(id: string) {
    const tabs = app.shownTabs.filter((t) => t.connId === id);
    const t = tabs.find((x) => x.id === last[id]) ?? tabs[0];
    if (t) app.activeTabId = t.id;
  }
  const count = (id: string) => app.shownTabs.filter((t) => t.connId === id).length;

  const single = $derived(list.filter((c) => c.jdbc?.driver !== 'trevo'));
  /** A connection that already puts all of them together. */
  const joined = $derived(app.connections.find((c) => c.jdbc?.driver === 'trevo' && single.every((s) => c.jdbc?.sources?.some((x) => x.connectionId === s.id))));
  async function together() {
    if (joined) {
      app.activeConnId = joined.id;
      if (await app.ensureConnected(joined.id)) app.newSqlTab(joined.id);
      return;
    }
    const sources: JoinedConnection[] = [];
    for (const c of single) sources.push({ alias: aliasFor(c.name, sources.map((s) => s.alias)), connectionId: c.id, writable: false });
    const environment = single.some((c) => c.environment === 'production') ? ('production' as const) : undefined;
    app.dialog = { kind: 'connection', config: { name: single.map((c) => c.name).join(' + '), driver: 'ansi', environment, jdbc: { driver: 'trevo', url: null, properties: {}, sources } } };
  }
</script>

<div class="inuse" role="group" aria-label={tr('Bancos em uso', 'Databases in use')}>
  <span class="lead">{tr(`${list.length} bancos em uso`, `${list.length} databases in use`)}</span>
  <div class="dbs scroll-thin">
    {#each list as c (c.id)}
      {@const env = environmentOf(c.environment)}
      <button class="db" class:on={c.id === here} aria-pressed={c.id === here} style:--b={colorOf(c.jdbc?.driver, c.driver)} style:--e={env?.color ?? 'var(--faint)'} onclick={() => go(c.id)} title={tr(`Ir para as abas de ${c.name}`, `Go to the tabs of ${c.name}`)}>
        <span class="bd">{badge(c)}</span>
        <b>{c.name}</b>
        {#if env}<span class="env">{env.short}</span>{/if}
        <span class="n">{count(c.id) === 1 ? tr('1 aba', '1 tab') : tr(`${count(c.id)} abas`, `${count(c.id)} tabs`)}</span>
      </button>
    {/each}
  </div>
  {#if single.length > 1}
    <button class="btn sm ghost" onclick={together} title={joined ? tr(`Abre um editor em ${joined.name}`, `Opens an editor on ${joined.name}`) : tr('Cria uma conexão que cruza tabelas destes bancos no mesmo SELECT', 'Creates a connection that joins tables of these databases in one SELECT')}><Icon name="link" size={13} />{tr('Consultar juntos', 'Query together')}</button>
  {/if}
</div>

<style>
  .inuse {
    display: flex;
    align-items: center;
    gap: 10px;
    flex: none;
    height: 38px;
    padding: 0 8px 0 12px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--line);
    font-size: 12.5px;
  }
  .lead {
    flex: none;
    color: var(--muted);
  }
  .dbs {
    display: flex;
    gap: 6px;
    flex: 1;
    min-width: 0;
    overflow-x: auto;
  }
  .db {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 7px;
    flex: none;
    max-width: 260px;
    height: 26px;
    padding: 0 9px 0 4px;
    border: 1px solid var(--line);
    border-radius: 7px;
    color: var(--muted);
    cursor: pointer;
  }
  .db:hover {
    color: var(--ink);
    border-color: var(--faint);
  }
  .db.on {
    color: var(--ink);
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .db:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -1px;
  }
  .db b {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bd {
    display: grid;
    place-items: center;
    flex: none;
    width: 24px;
    height: 18px;
    border-radius: 4px;
    font: 600 9.5px/1 var(--mono);
    color: color-mix(in srgb, var(--b) 70%, var(--ink));
    background: color-mix(in srgb, var(--b) 24%, var(--panel));
  }
  .env {
    flex: none;
    padding: 1px 5px;
    border-radius: 4px;
    font-size: 9.5px;
    font-weight: 600;
    color: color-mix(in srgb, var(--e) 78%, var(--ink));
    background: color-mix(in srgb, var(--e) 20%, transparent);
  }
  .n {
    flex: none;
    font-size: 11.5px;
    color: var(--muted);
  }
  .inuse > .btn {
    flex: none;
  }
</style>
