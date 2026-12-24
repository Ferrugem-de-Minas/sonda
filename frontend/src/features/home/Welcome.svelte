<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { journal } from '../../state/journal.svelte';
  import { library } from '../../state/library.svelte';
  import { projects } from '../../state/projects.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { badge, databaseLabel } from '../../lib/dialects.svelte';
  import { colorOf } from '../connections/databases';
  import { environmentOf } from '../connections/environments';
  import { dashboards } from '../../state/dashboards.svelte';
  import { reports } from '../../state/reports.svelte';
  import SheetCard from '../sheets/SheetCard.svelte';
  import QueryTogether from './QueryTogether.svelte';
  import Keys from '../../components/Keys.svelte';
  import Icon from '../../components/Icon.svelte';

  // The connections used last come first.
  const recent = $derived.by(() => {
    const last = new Map<string, number>();
    for (const h of journal.all) if (!last.has(h.connId)) last.set(h.connId, h.at);
    return [...projects.mine].sort((a, b) => (last.get(b.id) ?? 0) - (last.get(a.id) ?? 0)).slice(0, 9);
  });
  const scripts = $derived([...projects.shownScripts].sort((a, b) => Number(b.favorite) - Number(a.favorite)).slice(0, 6));
  void library.loadScripts();

  async function open(id: string) {
    connections.activeId = id;
    if (connections.needsPassword(id)) ui.dialog = { kind: 'password', connId: id };
    else if (await connections.ensureConnected(id)) catalog.expanded[`c:${id}`] = true;
  }
</script>

<div class="home scroll-thin">
  {#if !projects.mine.length && projects.current}
    <section class="first">
      <h1>{projects.current}</h1>
      <p>{tr('Este projeto ainda não tem conexões. Crie uma, ou traga outra com o botão direito em “Mover para o projeto”.', 'This project has no connections yet. Create one, or bring another with a right-click on “Move to project”.')}</p>
      <div class="go"><button class="btn primary lg" onclick={() => (ui.dialog = { kind: 'connection', config: null })}><Icon name="plus" />{tr('Nova conexão', 'New connection')}</button></div>
    </section>
  {:else if !connections.all.length}
    <section class="first">
      <h1>{tr('Conecte seu primeiro banco', 'Connect your first database')}</h1>
      <p>{tr('PostgreSQL, MySQL, SQLite e ClickHouse sem instalar nada. Oracle, SQL Server, DuckDB, Snowflake e outros 40 com o driver baixado na hora.', 'PostgreSQL, MySQL, SQLite and ClickHouse with nothing to install. Oracle, SQL Server, DuckDB, Snowflake and 40 others with the driver downloaded on the spot.')}</p>
      <div class="go">
        <button class="btn primary lg" onclick={() => (ui.dialog = { kind: 'connection', config: null })}><Icon name="plus" />{tr('Nova conexão', 'New connection')}</button>
        <button class="btn lg" onclick={() => (ui.dialog = { kind: 'importConnections' })}><Icon name="download" />{tr('Trazer do DBeaver', 'Bring from DBeaver')}</button>
      </div>
    </section>
  {:else}
    <section>
      <div class="head">
        <h1>{tr('Onde vamos trabalhar?', 'Where to?')}</h1>
        <button class="btn" onclick={() => (ui.dialog = { kind: 'connection', config: null })}><Icon name="plus" size={14} />{tr('Nova conexão', 'New connection')}</button>
        <button class="btn primary" onclick={() => workspace.newSqlTab()}><Icon name="sql" size={14} />{tr('Novo editor SQL', 'New SQL editor')}</button>
      </div>
      <div class="cards">
        {#each recent as c (c.id)}
          {@const env = environmentOf(c.environment)}
          <button class="card" class:busy={connections.connecting[c.id]} onclick={() => open(c.id)}>
            <span class="tile" style:--c={colorOf(c.jdbc?.driver, c.driver)} aria-hidden="true">{badge(c)}</span>
            <span class="t"><b>{c.name}</b><small>{c.folder ? c.folder + ' · ' : ''}{databaseLabel(c)}{c.host && !c.jdbc?.sources?.length ? ` · ${c.host}` : ''}</small></span>
            {#if env}<i style:--e={env.color}>{env.short}</i>{/if}
            {#if connections.connecting[c.id]}<span class="spin"></span>{:else if connections.servers[c.id]}<span class="on" title={tr('Conectado', 'Connected')}></span>{/if}
          </button>
        {/each}
      </div>
    </section>
    <QueryTogether {recent} />
    <SheetCard />
    {#if dashboards.list.filter((x) => projects.showsDashboard(x)).length}
      <section>
        <h2>{tr('Painéis', 'Dashboards')}</h2>
        {#each dashboards.list.filter((x) => projects.showsDashboard(x)) as d (d.id)}<button class="line" onclick={() => workspace.openDashboard(d.id)}><Icon name="chart" size={14} /><span>{d.name}</span></button>{/each}
      </section>
    {/if}
    {#if recent.length}
      <section>
        <h2>{tr('Relatórios', 'Reports')}</h2>
        {#each reports.list.filter((x) => projects.showsReport(x)) as r (r.id)}<button class="line" onclick={() => workspace.openReport(r.id)}><Icon name="report" size={14} /><span>{r.name}</span></button>{/each}
        <button class="line" onclick={() => assistant.newReport()}><Icon name="plus" size={14} /><span>{tr('Novo relatório', 'New report')}</span><small>{tr('uma página para apresentar, feita pelo Claude', 'a page to present, made by Claude')}</small></button>
      </section>
    {/if}
    {#if scripts.length}
      <section>
        <h2>{'Scripts'}</h2>
        {#each scripts as s (s.path)}
          <button class="line" onclick={() => library.openScript(s)}><Icon name="script" size={14} /><span>{s.name}</span><small>{connections.get(s.connId)?.name ?? ''}</small></button>
        {/each}
      </section>
    {/if}
  {/if}
  <div class="hints">
    <span><Keys id="palette" /> {tr('ir para tabela, script ou ação', 'go to a table, script or action')}</span>
    <span><Keys id="new_editor" /> {tr('novo editor', 'new editor')}</span>
    <span><Keys id="history" /> {tr('histórico', 'history')}</span>
  </div>
</div>

<style>
  .home {
    height: 100%;
    overflow: auto;
    padding: clamp(24px, 7vh, 72px) clamp(20px, 5vw, 64px) 32px;
  }
  section {
    max-width: 940px;
    margin: 0 auto 30px;
  }
  .first {
    margin-top: 8vh;
  }
  h1 {
    margin: 0;
    font: 600 25px var(--display);
  }
  .first p {
    max-width: 56ch;
    color: var(--muted);
  }
  .go {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    margin-top: 20px;
  }
  .btn.lg {
    height: 38px;
    padding: 0 16px;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    margin-bottom: 18px;
  }
  .head h1 {
    flex: 1;
  }
  h2 {
    margin: 0 0 8px;
    font: 600 14px var(--font);
    color: var(--muted);
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
    gap: 10px;
  }
  .card {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: 10px;
    background: var(--panel);
    cursor: pointer;
    transition: border-color 0.12s, background 0.12s;
  }
  .card:hover {
    border-color: var(--accent);
    background: var(--panel-2);
  }
  .card:focus-visible,
  .line:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .tile {
    flex: none;
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 9px;
    font: 700 12px var(--mono);
    color: color-mix(in srgb, var(--c) 72%, var(--ink));
    background: color-mix(in srgb, var(--c) 20%, var(--panel));
  }
  .t {
    flex: 1;
    overflow: hidden;
  }
  .t b,
  .t small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .t b {
    font-weight: 600;
    font-size: 14px;
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
  .card i {
    padding: 1px 6px;
    border-radius: 5px;
    font: 600 10px var(--font);
    color: color-mix(in srgb, var(--e) 78%, var(--ink));
    background: color-mix(in srgb, var(--e) 18%, transparent);
  }
  .on {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--green);
  }
  .line {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border-radius: 7px;
    cursor: pointer;
    font-size: 13.5px;
  }
  .line:hover {
    background: var(--panel-2);
  }
  .line span {
    flex: 1;
  }
  .hints {
    max-width: 940px;
    margin: 0 auto;
    display: flex;
    flex-wrap: wrap;
    gap: 20px;
    font-size: 12px;
    color: var(--muted);
  }
</style>
