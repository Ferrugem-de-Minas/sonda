<script lang="ts">
  /** Which database the new connection is for. */
  import Icon from '../../components/Icon.svelte';
  import { focus } from '../../lib/focus';
  import { tr } from '../../lib/i18n';
  import { ui } from '../../state/ui.svelte';
  import { GROUPS, type Choice } from './databases';
  import DatabaseTile from './DatabaseTile.svelte';

  let {
    all,
    test,
    url = $bindable(),
    query = $bindable(),
    onpick,
    onjoin,
    onpaste,
    onclose,
  }: {
    all: Choice[];
    /** What went wrong with the pasted address. */
    test: { text: string } | null;
    url: string;
    query: string;
    onpick: (c: Choice) => void;
    onjoin: () => void;
    onpaste: () => void;
    onclose: () => void;
  } = $props();
  const found = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return q ? all.filter((c) => `${c.name} ${c.words ?? ''} ${c.driver ?? ''}`.toLowerCase().includes(q)) : all;
  });
</script>

<header>
  <h2 id="cdtitle">{tr('Nova conexão', 'New connection')}</h2>
  <div class="search">
    <Icon name="search" size={14} />
    <input class="input" use:focus placeholder={tr('Qual é o banco?', 'Which database?')} aria-label={tr('Procurar banco', 'Search databases')} bind:value={query} onkeydown={(e) => e.key === 'Enter' && found[0] && onpick(found[0])} />
  </div>
  <button class="btn icon ghost" aria-label={tr('Fechar', 'Close')} onclick={onclose}><Icon name="close" size={14} /></button>
</header>
<div class="body scroll-thin gallery">
  {#if !query}
    <div class="feature">
      <button type="button" class="join" onclick={onjoin}>
        <span class="tiles" aria-hidden="true"><i style:--c="#5b8fd6">PG</i><i style:--c="#e0563f">OR</i><i style:--c="#5ccf8e">CSV</i></span>
        <span><b>{tr('Juntar bancos diferentes', 'Join different databases')}</b><small>{tr('Um SELECT com JOIN entre PostgreSQL, Oracle, planilhas e qualquer outra conexão sua.', 'One SELECT with a JOIN between PostgreSQL, Oracle, spreadsheets and any other connection of yours.')}</small></span>
        <Icon name="chevron" size={15} />
      </button>
    </div>
  {/if}
  {#each GROUPS as g (g.id)}
    {@const list = found.filter((c) => c.group === g.id)}
    {#if list.length}
      <h3>{g.label}</h3>
      <div class="cards">
        {#each list as c (c.key)}
          <button type="button" class="card" onclick={() => onpick(c)}>
            <DatabaseTile {c} />
            <span class="cname">{c.name}{#if c.hint}<small>{c.hint}</small>{/if}</span>
          </button>
        {/each}
      </div>
    {/if}
  {/each}
  {#if !found.length}
    <p class="none">{tr(`Nenhum banco chamado “${query}” na lista. Se ele tem um driver JDBC, dá para adicionar.`, `No database called “${query}” in the list. If it has a JDBC driver, you can add it.`)}</p>
    <button type="button" class="btn" onclick={() => (ui.dialog = { kind: 'drivers', add: true, name: query })}><Icon name="plus" size={14} />{tr('Adicionar driver JDBC', 'Add JDBC driver')}</button>
  {/if}
</div>
{#if test}<div class="test inset"><Icon name="warn" size={15} />{test.text}</div>{/if}
<footer class="bar">
  <div class="urlrow">
    <input class="input mono" placeholder={tr('Ou cole um endereço: postgres://… ou jdbc:…', 'Or paste an address: postgres://… or jdbc:…')} bind:value={url} onkeydown={(e) => e.key === 'Enter' && (e.preventDefault(), onpaste())} aria-label={tr('Endereço de conexão', 'Connection address')} />
    <button type="button" class="btn" disabled={!url.trim()} onclick={onpaste}>{tr('Preencher', 'Fill in')}</button>
  </div>
  <button type="button" class="btn ghost" onclick={() => (ui.dialog = { kind: 'importConnections' })}><Icon name="download" size={14} />{tr('Trazer do DBeaver', 'Bring from DBeaver')}</button>
  <button type="button" class="btn ghost" onclick={() => (ui.dialog = { kind: 'drivers' })}><Icon name="plug" size={14} />{tr('Drivers', 'Drivers')}</button>
</footer>

<style>
  .urlrow {
    display: flex;
    gap: 8px;
    flex: 1;
  }
  .urlrow input {
    flex: 1;
  }
  .test {
    margin-top: 14px;
    padding: 9px 12px;
    border-radius: 8px;
    display: flex;
    gap: 8px;
    align-items: flex-start;
    font-size: 12.5px;
    color: var(--red);
    background: color-mix(in srgb, var(--red) 9%, transparent);
    word-break: break-word;
  }
  .test :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .mono {
    font-family: var(--mono);
  }
  :global(.cd) {
    display: flex;
    flex-direction: column;
    height: min(660px, calc(100vh - 40px));
    padding: 0;
    overflow: hidden;
  }
  :global(.cd) > header {
    display: flex;
    align-items: center;
    gap: 12px;
    margin: 0;
    padding: 14px 16px 12px 20px;
  }
  :global(.cd) > header h2 {
    margin: 0;
    white-space: nowrap;
  }
  .search {
    flex: 1;
    position: relative;
  }
  .search :global(svg) {
    position: absolute;
    left: 11px;
    top: 9px;
    color: var(--faint);
  }
  .search .input {
    width: 100%;
    padding-left: 32px;
  }
  :global(.cd) .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 18px 20px;
  }
  .gallery {
    border-top: 1px solid var(--line);
  }
  .gallery h3 {
    margin: 18px 0 8px;
    font: 600 12.5px var(--font);
    color: var(--muted);
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(186px, 1fr));
    gap: 8px;
  }
  .card,
  .join {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 9px 11px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--panel-2);
    cursor: pointer;
    transition: border-color 0.12s, background 0.12s;
  }
  .card:hover,
  .join:hover {
    border-color: var(--accent);
    background: var(--panel-3);
  }
  .card:focus-visible,
  .join:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .cname {
    font-weight: 600;
    font-size: 13px;
    line-height: 1.25;
  }
  .cname small,
  .join small {
    display: block;
    font-weight: 400;
    font-size: 11.5px;
    color: var(--muted);
    margin-top: 2px;
  }
  .tiles i {
    flex: none;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border-radius: 8px;
    font: 700 11.5px var(--mono);
    font-style: normal;
    color: color-mix(in srgb, var(--c) 72%, var(--ink));
    background: color-mix(in srgb, var(--c) 20%, var(--panel));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--c) 45%, transparent);
  }
  .join {
    width: 100%;
    padding: 13px 16px;
    gap: 16px;
    background: linear-gradient(100deg, color-mix(in srgb, #5ccf8e 14%, var(--panel-2)), var(--panel-2) 62%);
  }
  .join > span:nth-child(2) {
    flex: 1;
  }
  .join small {
    font-size: 12.5px;
  }
  .tiles {
    display: flex;
  }
  .tiles i + i {
    margin-left: -7px;
  }
  .tiles i {
    background: color-mix(in srgb, var(--c) 26%, var(--panel));
  }
  .none {
    color: var(--muted);
    font-size: 13px;
    margin: 6px 0 12px;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
    padding: 12px 16px;
    border-top: 1px solid var(--line);
    background: var(--panel);
  }
  .inset {
    margin: 0 20px 12px;
  }
  @media (max-width: 620px) {
    .bar {
      flex-wrap: wrap;
    }
  }
</style>
