<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { rpc } from '../../api';
  import { formatBytes } from '../../lib/units';
  import { connections } from '../../state/connections.svelte';
  import type { SessionsTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';
  import { runAll } from '../objects/create';
  import { recipes, placeOf } from '../../lib/sql/newObject';
  import { engineOf } from '../../lib/sql/serverSql';
  import { areFilegroups, dropSpaceSql, DROP_NOTE, SPACES } from '../../lib/sql/spaces';

  let { tab }: { tab: SessionsTab } = $props();
  const conn = $derived(connections.get(tab.connId));
  const engine = $derived(engineOf(conn));
  const canCreate = $derived(!!conn && !conn.readOnly && recipes(placeOf(conn, '')).some((r) => r.kind === 'tablespace'));

  interface Space {
    name: string;
    place: string;
    used: number | null;
    total: number | null;
    fact: string;
    builtin: boolean;
  }
  let spaces = $state<Space[] | null>(null);
  let error = $state<string | null>(null);
  const biggest = $derived(Math.max(1, ...(spaces ?? []).map((s) => s.total ?? s.used ?? 0)));

  async function load() {
    error = null;
    try {
      await connections.ensureConnected(tab.connId);
      const rs = (await rpc('query', { id: tab.connId, session: tab.id, sql: SPACES[engine], mode: 'exact', limit: 1000 })).results[0];
      if (rs?.error) throw new Error(rs.error.message);
      const n = (v: unknown) => (v == null ? null : Number(v));
      const s = (v: unknown) => (v == null ? '' : String(v).trim());
      spaces = (rs?.rows ?? []).map((r) => ({ name: s(r[0]), place: s(r[1]), used: n(r[2]), total: n(r[3]), fact: s(r[4]), builtin: ['true', '1'].includes(s(r[5])) }));
    } catch (e) {
      error = String((e as Error).message ?? e);
    }
  }
  $effect(() => void load());

  function drop(s: Space) {
    if (!conn) return;
    const run = (contents: boolean) => async () => {
      try {
        await runAll(conn, [dropSpaceSql(engine, conn.driver, s.name, contents)]);
        ui.notify(tr(`${s.name} foi excluído.`, `${s.name} was deleted.`), 'ok');
        await load();
      } catch (e) {
        ui.notify(String((e as Error).message ?? e), 'error');
      }
    };
    ui.confirm({
      title: tr(`Excluir o tablespace ${s.name}?`, `Delete the tablespace ${s.name}?`),
      body: DROP_NOTE(),
      sql: dropSpaceSql(engine, conn.driver, s.name) + ';',
      buttons: [{ label: tr('Excluir', 'Delete'), tone: 'danger', action: run(false) }],
    });
  }
</script>

<div class="spaces scroll-thin">
  <div class="bar">
    <p>{areFilegroups(engine) ? tr('Os grupos de arquivos do banco aberto.', 'The filegroups of the open database.') : tr('Onde o servidor guarda as tabelas no disco.', 'Where the server keeps the tables on disk.')}</p>
    <button class="btn" onclick={load}><Icon name="refresh" size={14} />{tr('Atualizar', 'Refresh')}</button>
    {#if canCreate}<button class="btn primary" onclick={() => (ui.dialog = { kind: 'newObject', connId: tab.connId, schema: '', what: 'tablespace', done: load })}><Icon name="plus" size={14} />Tablespace</button>{/if}
  </div>
  {#if error}
    <div class="empty err"><Icon name="warn" size={16} /><p>{error}</p></div>
  {:else if !spaces}
    <div class="empty"><span class="spin"></span></div>
  {:else}
    <ul>
      {#each spaces as s (s.name)}
        <li>
          <div class="nm"><b class="mono">{s.name}</b><small title={s.place}>{[s.fact, s.place].filter(Boolean).join(' · ')}</small></div>
          <span class="bar2" title={s.total ? tr(`${Math.round(((s.used ?? 0) / s.total) * 100)}% em uso`, `${Math.round(((s.used ?? 0) / s.total) * 100)}% in use`) : ''}><i class="all" style:width="{((s.total ?? s.used ?? 0) / biggest) * 100}%"></i><i class="use" style:width="{((s.used ?? 0) / biggest) * 100}%"></i></span>
          <span class="mono sz">{s.used == null ? '—' : formatBytes(s.used)}{#if s.total}<small> {tr('de', 'of')} {formatBytes(s.total)}</small>{/if}</span>
          <span class="act">{#if canCreate && !s.builtin}<button class="btn icon ghost sm danger" title={tr('Excluir', 'Delete')} aria-label={tr(`Excluir ${s.name}`, `Delete ${s.name}`)} onclick={() => drop(s)}><Icon name="trash" size={13} /></button>{/if}</span>
        </li>
      {:else}
        <li class="none">{tr('Nada para mostrar.', 'Nothing to show.')}</li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .spaces {
    overflow: auto;
    padding: 16px 20px;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
  }
  .bar p {
    flex: 1;
    margin: 0;
    color: var(--muted);
    font-size: 13px;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    grid-template-columns: minmax(180px, 2fr) minmax(100px, 3fr) 190px 32px;
    align-items: center;
    gap: 16px;
    padding: 10px 0;
    border-top: 1px solid var(--line);
    font-size: 13px;
  }
  li.none {
    display: block;
    color: var(--muted);
  }
  .nm {
    min-width: 0;
  }
  .nm small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
  .bar2 {
    position: relative;
    height: 8px;
  }
  .bar2 i {
    position: absolute;
    inset: 0 auto 0 0;
    min-width: 2px;
    border-radius: 4px;
  }
  .bar2 .all {
    background: var(--panel-3);
  }
  .bar2 .use {
    background: var(--accent);
  }
  .sz {
    text-align: right;
  }
</style>
