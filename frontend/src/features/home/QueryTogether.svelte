<script lang="ts">
  /** On the home screen: pick two or more databases and open an editor that reads all of them. */
  import { projects } from '../../state/projects.svelte';
  import { tr } from '../../lib/i18n';
  import { badge, databaseLabel, isJoined } from '../../lib/dialects.svelte';
  import { connections } from '../../state/connections.svelte';
  import { drivers } from '../../state/drivers.svelte';
  import type { SavedConnection } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import { colorOf } from '../connections/databases';
  import { aliasesOf, queryTogether } from '../connections/together';

  let { recent }: { recent: SavedConnection[] } = $props();

  // The ones used last come first; the home screen only brings some of them.
  const all = $derived([...recent, ...projects.mine.filter((c) => !recent.includes(c))].filter((c) => !isJoined(c)));
  // The two used last, until the user picks others.
  let picked = $state<string[] | null>(null);
  const ids = $derived((picked ?? all.slice(0, 2).map((c) => c.id)).filter((id) => all.some((c) => c.id === id)));
  const MANY = 12;
  let filter = $state('');
  // With many connections, the picked ones stay in sight while the others are searched.
  const shown = $derived.by(() => {
    const f = filter.trim().toLowerCase();
    if (all.length <= MANY) return all;
    const found = all.filter((c) => !ids.includes(c.id) && (!f || `${c.name} ${databaseLabel(c)} ${c.folder ?? ''}`.toLowerCase().includes(f)));
    return [...all.filter((c) => ids.includes(c.id)), ...found.slice(0, Math.max(4, MANY - ids.length))];
  });
  const chosen = $derived(ids.flatMap((id) => connections.get(id) ?? []));
  const names = $derived(aliasesOf(chosen));
  let busy = $state(false);

  const toggle = (id: string) => (picked = ids.includes(id) ? ids.filter((x) => x !== id) : [...ids, id]);
  async function open() {
    busy = true;
    try {
      await queryTogether(chosen);
    } finally {
      busy = false;
    }
  }
  const loading = $derived(busy && drivers.downloads.trevo);
</script>

{#if all.length > 1}
  <section class="together" aria-labelledby="togethertitle">
    <div class="say">
      <h2 id="togethertitle">{tr('Consultar bancos juntos', 'Query databases together')}</h2>
      <p>{tr('Cruze tabelas de bancos diferentes numa consulta só, mesmo que um seja PostgreSQL e o outro Oracle.', 'Cross tables of different databases in a single query, even if one is PostgreSQL and the other Oracle.')}</p>
    </div>
    {#if all.length > MANY}
      <input class="input find" placeholder={tr(`Procurar entre ${all.length} conexões`, `Search ${all.length} connections`)} aria-label={tr('Procurar conexões', 'Search connections')} bind:value={filter} />
    {/if}
    <div class="pick" role="group" aria-labelledby="togethertitle">
      {#each shown as c (c.id)}
        {@const on = ids.includes(c.id)}
        <button class="db" class:on aria-pressed={on} disabled={busy} title={`${c.name} · ${databaseLabel(c)}`} onclick={() => toggle(c.id)}>
          <span class="tile" style:--c={colorOf(c.jdbc?.driver, c.driver)} aria-hidden="true">{badge(c)}</span>
          <span class="name">{c.name}</span>
          <span class="check" aria-hidden="true">{#if on}<Icon name="check" size={12} />{/if}</span>
        </button>
      {/each}
    </div>
    <div class="end">
      <small>
        {#if loading}{tr('Baixando o Trevo, só na primeira vez…', 'Downloading Trevo, only the first time…')}
        {:else if names.length > 1}{tr('Na consulta:', 'In the query:')} {#each names as n, i (n)}{#if i}{', '}{/if}<code>{n}.{tr('tabela', 'table')}</code>{/each}
        {:else}{tr('Marque pelo menos dois bancos.', 'Pick at least two databases.')}{/if}
      </small>
      <button class="btn primary" disabled={busy || chosen.length < 2} onclick={open}>{#if busy}<span class="spin"></span>{:else}<Icon name="link" size={14} />{/if}{tr('Consultar juntos', 'Query together')}</button>
    </div>
  </section>
{/if}

<style>
  .together {
    max-width: 940px;
    box-sizing: border-box;
    margin: 0 auto 30px;
    padding: 18px 20px 16px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
  }
  h2 {
    margin: 0;
    font: 600 16px var(--display);
  }
  p {
    margin: 4px 0 16px;
    font-size: 13px;
    color: var(--muted);
  }
  .find {
    width: min(320px, 100%);
    margin-bottom: 10px;
  }
  .pick {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 8px;
  }
  .db {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    padding: 7px 10px 7px 7px;
    border: 1px solid var(--line);
    border-radius: 9px;
    font-size: 13.5px;
    cursor: pointer;
    transition: border-color 0.12s, background 0.12s;
  }
  .db:hover {
    background: var(--panel-2);
  }
  .db.on {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 14%, transparent);
  }
  .db:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .check {
    flex: none;
    display: grid;
    place-items: center;
    width: 16px;
    height: 16px;
    border: 1px solid var(--muted);
    border-radius: 5px;
  }
  .on .check {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--accent-ink);
  }
  .tile {
    flex: none;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    border-radius: 7px;
    font: 700 11px var(--mono);
    color: color-mix(in srgb, var(--c) 72%, var(--ink));
    background: color-mix(in srgb, var(--c) 20%, var(--panel));
  }
  .end {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    margin-top: 14px;
  }
  small {
    flex: 1;
    font-size: 12.5px;
    color: var(--muted);
  }
  code {
    font: 12px var(--mono);
    color: var(--ink);
  }
</style>
