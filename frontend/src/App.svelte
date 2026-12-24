<script lang="ts">
  import { extensions } from './state/extensions.svelte';
  import { tr } from './lib/i18n';
  import { onMount } from 'svelte';
  import { assistant } from './state/assistant.svelte';
  import { connections } from './state/connections.svelte';
  import { library } from './state/library.svelte';
  import { projects } from './state/projects.svelte';
  import { tasks } from './state/tasks.svelte';
  import { ui } from './state/ui.svelte';
  import { workspace } from './state/workspace.svelte';
  import { isDemo, isTauri } from './api';
  import Sidebar from './features/sidebar/Sidebar.svelte';
  import CommandPalette from './features/home/CommandPalette.svelte';
  import Welcome from './features/home/Welcome.svelte';
  import McpHost from './mcp/McpHost.svelte';
  import Dialogs from './features/workspace/Dialogs.svelte';
  import SidePanel from './features/workspace/SidePanel.svelte';
  import TabBar from './features/workspace/TabBar.svelte';
  import TabView from './features/workspace/TabView.svelte';
  import SheetDrop from './features/sheets/SheetDrop.svelte';
  import Toast from './features/workspace/Toast.svelte';
  import TopBar from './features/workspace/TopBar.svelte';
  import { followLook } from './features/workspace/look.svelte';
  import { shortcuts } from './features/workspace/shortcuts';
  import { Widths } from './features/workspace/widths.svelte';

  const widths = new Widths();

  let ready = $state(false);
  let loadError = $state<string | null>(null);

  const active = $derived(workspace.activeTab);
  const activeConn = $derived(connections.get(active?.connId ?? connections.activeId));

  followLook();

  let aliveTimer: ReturnType<typeof setInterval> | undefined;
  let taskTimer: ReturnType<typeof setInterval> | undefined;
  $effect(() => () => (clearInterval(taskTimer), clearInterval(aliveTimer)));

  onMount(async () => {
    try {
      void extensions.load().catch(() => {});
      await connections.load();
      // What Claude makes possible only appears while it is there.
      void assistant.loadStatus();
      if (isDemo) {
        const first = connections.all[0];
        if (first && (await connections.connect(first.id))) {
          workspace.newSqlTab(
            first.id,
            tr(`-- Bem-vindo ao Sonda. Este é um protótipo com dados de exemplo.\n-- Ctrl+Enter roda o comando sob o cursor; Ctrl+Shift+Enter roda tudo.\n\nselect cidade, count(*) as clientes\nfrom clientes\ngroup by cidade\norder by clientes desc;\n\nselect * from pedidos where status = 'pago' order by total desc limit 200;\n\nupdate clientes set ativo = false where id = 7;\n`, "-- Welcome to Sonda. This is a prototype with sample data.\n-- Ctrl+Enter runs the command under the cursor; Ctrl+Shift+Enter runs everything.\n\nselect cidade, count(*) as clientes\nfrom clientes\ngroup by cidade\norder by clientes desc;\n\nselect * from pedidos where status = 'pago' order by total desc limit 200;\n\nupdate clientes set ativo = false where id = 7;\n"),
          );
        }
      } else await library.restoreScripts();
      // Saved tasks with an interval run by themselves while the app is open.
      await tasks.load();
      aliveTimer = setInterval(() => connections.keepAlive(), 60_000);
      taskTimer = setInterval(() => void tasks.tick(), 30_000);
    } catch (e) {
      loadError = String((e as Error).message ?? e);
    } finally {
      ready = true;
    }
  });

  // What opens in another project takes the screen there.
  $effect(() => {
    const t = workspace.activeTab;
    if (t && !projects.inProject(t.connId)) projects.open(connections.get(t.connId)?.project ?? '');
  });
</script>

<svelte:window onkeydowncapture={shortcuts} />

<div class="shell" class:withai={!!ui.shownPanel} style:--side="{widths.side}px" style:--ai="{widths.panel}px">
  <TopBar conn={activeConn} />

  <aside class="side">
    <Sidebar />
  </aside>
  <div class="sidedrag" role="separator" aria-orientation="vertical" onpointerdown={(e) => widths.dragSide(e)}></div>

  <main class="main">
    {#if projects.shownTabs.length > 0}
      <TabBar />
      <div class="view">
        {#each workspace.tabs as t (t.id)}
          <div class="pane" hidden={t.id !== workspace.activeTabId}>
            <TabView {t} visible={t.id === workspace.activeTabId} />
          </div>
        {/each}
      </div>
    {:else if ready}
      {#if loadError}
        <div class="welcome">
          <h1>{tr('Não consegui iniciar', "Couldn't start")}</h1>
          <p>{loadError}</p>
        </div>
      {:else}<Welcome />{/if}
    {/if}
  </main>
  {#if ui.shownPanel}
    <div class="aidrag" role="separator" aria-orientation="vertical" aria-label={tr('Largura do painel', 'Panel width')} onpointerdown={(e) => widths.dragPanel(e)}></div>
    <SidePanel />
  {/if}
</div>

{#if ui.palette}<CommandPalette />{/if}
<Dialogs />
<SheetDrop />

{#if isTauri && !isDemo && ready}<McpHost />{/if}

<Toast />

<style>
  .shell.withai {
    grid-template-columns: var(--side) 0 minmax(0, 1fr) 0 var(--ai);
  }
  .aidrag {
    position: relative;
    z-index: 5;
    cursor: col-resize;
  }
  .aidrag::after {
    content: '';
    position: absolute;
    inset: 0 -3px;
  }
  .shell {
    display: grid;
    grid-template-columns: var(--side) 0 1fr;
    grid-template-rows: 44px 1fr;
    height: 100vh;
    background: var(--bg);
  }
  .side {
    min-height: 0;
    border-right: 1px solid var(--line);
    background: var(--bg);
  }
  .sidedrag {
    position: relative;
    z-index: 5;
    cursor: col-resize;
    touch-action: none;
  }
  .sidedrag::after {
    content: '';
    position: absolute;
    left: -3px;
    width: 6px;
    top: 0;
    bottom: 0;
  }
  .sidedrag:hover::after {
    background: color-mix(in srgb, var(--accent) 40%, transparent);
  }
  .main {
    display: flex;
    flex-direction: column;
    min-height: 0;
    min-width: 0;
  }
  .view {
    flex: 1;
    min-height: 0;
    position: relative;
  }
  .pane {
    position: absolute;
    inset: 0;
  }
  .pane[hidden] {
    display: none;
  }
  .welcome {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 24px;
    gap: 6px;
  }
  h1 {
    margin: 0;
    font: 700 24px var(--display);
    letter-spacing: -0.02em;
  }
  .welcome p {
    margin: 0 0 14px;
    color: var(--muted);
    max-width: 420px;
  }
  @media (max-width: 720px) {
    .shell {
      grid-template-columns: 0 0 1fr;
    }
    .side {
      display: none;
    }
  }
</style>
