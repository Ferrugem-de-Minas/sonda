<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { connections } from '../../state/connections.svelte';
  import type { AdminView, SessionsTab } from '../../state/types';
  import { databaseLabel } from '../../lib/dialects.svelte';
  import { engineOf, hasAccounts, hasHeavy, hasLocks, hasSessions } from '../../lib/sql/serverSql';
  import Icon from '../../components/Icon.svelte';
  import SessionsTabView from './SessionsTabView.svelte';
  import AdminPanel from './AdminPanel.svelte';
  import AdminLocks from './AdminLocks.svelte';
  import AdminHeavy from './AdminHeavy.svelte';
  import AdminUsers from './AdminUsers.svelte';
  import AdminSpaces from './AdminSpaces.svelte';
  import { hasSpaces } from '../../lib/sql/spaces';
  import AdminBackup from './AdminBackup.svelte';

  let { tab }: { tab: SessionsTab } = $props();

  const conn = $derived(connections.get(tab.connId));
  const engine = $derived(engineOf(conn));

  const SECTIONS: { id: AdminView; label: string; icon: string; hint: string }[] = [
    { id: 'painel', label: tr('Painel', 'Dashboard'), icon: 'gauge', hint: tr('Conexões, cache, volume de trabalho e tamanhos', 'Connections, cache, workload and sizes') },
    { id: 'sessoes', label: tr('Sessões', 'Sessions'), icon: 'activity', hint: tr('Quem está conectado e o que está rodando', 'Who is connected and what is running') },
    { id: 'travas', label: tr('Travas', 'Locks'), icon: 'lock', hint: tr('Quem espera por quem', 'Who is waiting for whom') },
    { id: 'consultas', label: tr('Consultas pesadas', 'Heavy queries'), icon: 'flame', hint: tr('O que mais gasta o tempo do servidor', "What takes most of the server's time") },
    { id: 'usuarios', label: tr('Usuários', 'Users'), icon: 'users', hint: tr('Contas, papéis e permissões', 'Accounts, roles and permissions') },
    { id: 'espaco', label: tr('Espaço', 'Storage'), icon: 'db', hint: tr('Tablespaces e arquivos no disco do servidor', "Tablespaces and files on the server's disk") },
    { id: 'backup', label: 'Backup', icon: 'save', hint: tr('Salvar um esquema em SQL e carregar de volta', 'Save a schema as SQL and load it back') },
  ];
  // SQLite is a file, and other databases don't tell their sessions in a way Sonda knows.
  const sections = $derived(
    SECTIONS.filter((s) => (s.id === 'sessoes' ? hasSessions(engine) : s.id === 'travas' ? hasLocks(engine) : s.id === 'consultas' ? hasHeavy(engine) : s.id === 'usuarios' ? hasAccounts(conn) : s.id === 'espaco' ? hasSpaces(engine) : true)),
  );
  $effect(() => {
    if (!sections.some((s) => s.id === tab.view)) tab.view = 'painel';
  });

  // Arrow keys move between sections, like a tab strip.
  function keys(e: KeyboardEvent) {
    if (e.key !== 'ArrowRight' && e.key !== 'ArrowLeft') return;
    const i = sections.findIndex((s) => s.id === tab.view);
    const next = sections[(i + (e.key === 'ArrowRight' ? 1 : sections.length - 1)) % sections.length];
    tab.view = next.id;
    (e.currentTarget as HTMLElement).querySelector<HTMLElement>(`[data-id="${next.id}"]`)?.focus();
    e.preventDefault();
  }
</script>

<div class="admin">
  <header>
    <div class="who">
      <span class="badge"><Icon name="gear" size={15} /></span>
      <div>
        <h2>{tr('Administração', 'Administration')}</h2>
        <small>{conn?.name ?? ''} · {conn ? databaseLabel(conn) : ''}{#if conn?.readOnly} {tr('· somente leitura', '· read-only')}{/if}</small>
      </div>
    </div>
    <div class="nav" role="tablist" tabindex="-1" aria-label={tr('Seções da administração', 'Administration sections')} onkeydown={keys}>
      {#each sections as s (s.id)}
        <button
          role="tab"
          data-id={s.id}
          class:on={tab.view === s.id}
          aria-selected={tab.view === s.id}
          tabindex={tab.view === s.id ? 0 : -1}
          title={s.hint}
          onclick={() => (tab.view = s.id)}
        >
          <Icon name={s.icon} size={14} />{s.label}
        </button>
      {/each}
    </div>
  </header>
  <div class="body">
    {#if tab.view === 'painel'}
      <AdminPanel {tab} />
    {:else if tab.view === 'sessoes'}
      <SessionsTabView {tab} embedded />
    {:else if tab.view === 'travas'}
      <AdminLocks {tab} />
    {:else if tab.view === 'consultas'}
      <AdminHeavy {tab} />
    {:else if tab.view === 'usuarios'}
      <AdminUsers {tab} />
    {:else if tab.view === 'espaco'}
      <AdminSpaces {tab} />
    {:else}
      <AdminBackup {tab} />
    {/if}
  </div>
</div>

<style>
  .admin {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: 24px;
    padding: 12px 16px 0;
    border-bottom: 1px solid var(--line);
    flex-wrap: wrap;
  }
  .who {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-bottom: 12px;
  }
  .badge {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  h2 {
    margin: 0;
    font: 600 15px/1.2 var(--display);
  }
  small {
    color: var(--muted);
    font-size: 12px;
  }
  .nav {
    display: flex;
    gap: 2px;
    align-self: flex-end;
  }
  .nav button {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 8px 13px 10px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--muted);
    font: inherit;
    font-size: 13px;
    cursor: pointer;
    border-radius: 6px 6px 0 0;
    transition:
      color 0.12s,
      background 0.12s,
      border-color 0.12s;
  }
  .nav button:hover {
    color: var(--ink);
    background: var(--row-hover);
  }
  .nav button:active {
    background: var(--panel-3);
  }
  .nav button.on {
    color: var(--ink);
    border-bottom-color: var(--accent);
  }
  .nav button.on :global(svg) {
    color: var(--accent);
  }
  .nav button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .body > :global(*) {
    flex: 1;
    min-height: 0;
  }
</style>
