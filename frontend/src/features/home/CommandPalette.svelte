<script lang="ts">
  import { focus } from '../../lib/focus';
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { library } from '../../state/library.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import { projects } from '../../state/projects.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { databaseLabel } from '../../lib/dialects.svelte';
  import { engineOf, hasHeavy, hasSessions } from '../../lib/sql/serverSql';
  import { dashboards } from '../../state/dashboards.svelte';
  import { sheets } from '../../state/sheets.svelte';
  import { reports } from '../../state/reports.svelte';
  import { extensions } from '../../state/extensions.svelte';
  import Icon from '../../components/Icon.svelte';

  interface Item {
    label: string;
    note?: string;
    icon: string;
    group: string;
    keys?: string;
    words?: string;
    run: () => unknown;
  }

  let query = $state('');
  let at = $state(0);
  let list: HTMLDivElement | undefined = $state();
  const conn = $derived(connections.get(workspace.activeTab?.connId || connections.activeId) ?? projects.mine.find((c) => connections.servers[c.id]) ?? null);
  const live = $derived(conn && connections.servers[conn.id] ? conn : null);

  // The names of every schema, so a table is found without opening the tree.
  $effect(() => {
    if (!live) return;
    for (const s of (catalog.schemas[live.id] ?? []).filter((s) => !s.system).slice(0, 40)) void catalog.loadObjects(live.id, s.name).catch(() => {});
  });

  const TAB = tr('Abas abertas', 'Open tabs');
  const DO = tr('Ações', 'Actions');
  const OBJ = tr('Tabelas e objetos', 'Tables and objects');
  const items = $derived.by((): Item[] => {
    const out: Item[] = [];
    for (const t of projects.shownTabs) if (t.id !== workspace.activeTabId) out.push({ label: t.title, note: connections.get(t.connId)?.name, icon: t.kind === 'table' ? 'table' : 'sql', group: TAB, run: () => (workspace.activeTabId = t.id) });
    const act = (label: string, icon: string, run: () => unknown, keys?: string, words?: string) => out.push({ label, icon, run, keys, words, group: DO, note: undefined });
    act(tr('Novo editor SQL', 'New SQL editor'), 'sql', () => workspace.newSqlTab(conn?.id), prefs.keys('new_editor'));
    act(tr('Nova conexão', 'New connection'), 'plus', () => (ui.dialog = { kind: 'connection', config: null }));
    if (live) {
      act(tr(`Buscar em ${live.name}`, `Search ${live.name}`), 'search', () => workspace.openSearch(live.id), prefs.keys('search'));
      act(tr(`Administração de ${live.name}`, `Administration of ${live.name}`), 'gear', () => workspace.openAdmin(live.id), undefined, 'painel dashboard servidor server');
      if (hasSessions(engineOf(live))) act(tr('Sessões e travas', 'Sessions and locks'), 'activity', () => workspace.openSessions(live.id), undefined, 'kill lock');
      act(tr('Montar consulta sem escrever SQL', 'Build a query without writing SQL'), 'group', () => workspace.openBuilder(live.id, (catalog.schemas[live.id] ?? []).find((s) => !s.system)?.name ?? ''), undefined, 'visual builder construtor join');
      if (hasHeavy(engineOf(live))) act(tr('Consultas pesadas', 'Heavy queries'), 'flame', () => workspace.openAdmin(live.id, 'consultas'), undefined, 'lentas slow desempenho performance top');
      act(tr('Fazer backup', 'Back up'), 'save', () => workspace.openAdmin(live.id, 'backup'), undefined, 'dump restaurar restore');
      act(tr(`Desconectar de ${live.name}`, `Disconnect from ${live.name}`), 'unplug', () => connections.disconnect(live.id));
    }
    for (const d of dashboards.list.filter((x) => projects.showsDashboard(x))) out.push({ label: d.name, note: tr('Painel', 'Dashboard'), icon: 'chart', group: tr('Painéis', 'Dashboards'), run: () => workspace.openDashboard(d.id) });
    for (const r of reports.list.filter((x) => projects.showsReport(x))) out.push({ label: r.name, note: tr('Relatório', 'Report'), icon: 'report', group: tr('Relatórios', 'Reports'), run: () => workspace.openReport(r.id) });
    if (sheets.active) act(tr('Arquivo para tabela', 'File to table'), 'table', () => (ui.dialog = { kind: 'sheet' }), undefined, 'excel csv xlsx json jsonl txt log planilha cruzar importar arquivo spreadsheet file join cross');
    act(tr('Novo relatório', 'New report'), 'report', () => assistant.newReport(live?.id), undefined, 'html pdf apresentar present report');
    act(tr('Novo painel', 'New dashboard'), 'chart', () => workspace.newDashboard(), undefined, 'dashboard grafico chart');
    act(tr('Histórico de comandos', 'Command history'), 'history', () => workspace.openHistory(), prefs.keys('history'), 'log query manager');
    act(tr('Versões dos scripts', 'Versions of the scripts'), 'undo', () => workspace.openGit(), undefined, 'git commit push pull');
    act(tr('Tarefas', 'Tasks'), 'event', () => workspace.openTasks(), undefined, 'agendar schedule');
    act(tr('Drivers JDBC', 'JDBC drivers'), 'plug', () => (ui.dialog = { kind: 'drivers' }), undefined, 'oracle jar');
    act(tr('Trazer conexões do DBeaver', 'Bring connections from DBeaver'), 'download', () => (ui.dialog = { kind: 'importConnections' }), undefined, 'importar import');
    act(tr('Detalhes da linha ou da tabela', 'Details of the row or table'), 'record', () => ui.toggleDetails(), prefs.keys('details'), 'painel panel inspector valor value');
    act(tr('Assistente', 'Assistant'), 'sparkle', () => ui.toggleAi(), prefs.keys('assistant'), 'claude ia ai');
    act(tr('Aparência e preferências', 'Appearance and preferences'), 'gear', () => (ui.dialog = { kind: 'settings' }), prefs.keys('settings'), 'tema theme');
    act(tr('Extensões', 'Extensions'), 'extension', () => (ui.dialog = { kind: 'settings', pane: 'extensions' }), undefined, 'plugin');
    if (live) for (const { extension, command } of extensions.commands('connection', live)) act(command.title, 'extension', () => extensions.run(extension.id, command.id, { connId: live.id }), undefined, extension.manifest!.name);
    act(tr('Atalhos do teclado', 'Keyboard shortcuts'), 'gear', () => (ui.dialog = { kind: 'settings', pane: 'keys' }), undefined, 'keys teclas shortcuts');
    for (const p of projects.all) if (p !== projects.current) out.push({ label: p, note: tr('Projeto', 'Project'), icon: 'folder', group: tr('Projetos', 'Projects'), run: () => projects.open(p) });
    if (projects.current) act(tr('Ver todos os projetos', 'See every project'), 'folder', () => projects.open(''));
    for (const c of projects.mine) {
      out.push({
        label: c.name,
        note: `${c.folder ? c.folder + ' · ' : ''}${databaseLabel(c)}`,
        icon: 'db',
        group: tr('Conexões', 'Connections'),
        run: async () => {
          connections.activeId = c.id;
          if (await connections.ensureConnected(c.id)) catalog.expanded[`c:${c.id}`] = true;
        },
      });
    }
    for (const s of projects.shownScripts) out.push({ label: s.name, note: 'Script', icon: 'script', group: 'Scripts', run: () => library.openScript(s) });
    for (const [key, objs] of Object.entries(catalog.objects)) {
      if (!Array.isArray(objs)) continue;
      const i = key.indexOf('|');
      const [id, schema] = [key.slice(0, i), key.slice(i + 1)];
      const c = connections.get(id);
      if (!c || !connections.servers[id]) continue;
      for (const o of objs) out.push({ label: o.name, note: `${c.name} · ${schema}`, icon: o.kind === 'system' ? 'table' : o.kind, group: OBJ, run: () => workspace.openTable(id, schema, o.name, o.kind) });
    }
    return out;
  });

  const plain = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
  /** How well the words match: the start of the name first, then of a word, then anywhere. */
  function score(it: Item, words: string[]): number {
    const name = plain(it.label);
    const rest = plain(`${it.note ?? ''} ${it.words ?? ''} ${it.group}`);
    let n = 0;
    for (const w of words) {
      const i = name.indexOf(w);
      if (i === 0) n += name.length === w.length ? 12 : 8;
      else if (i > 0) n += /[^a-z0-9]/.test(name[i - 1]) ? 6 : 4;
      else if (rest.includes(w)) n += 1;
      else {
        // Letters in order: `clped` finds `clientes_pedidos`.
        let p = -1;
        for (const ch of w) if ((p = name.indexOf(ch, p + 1)) < 0) return 0;
        n += 1.5;
      }
    }
    return n - name.length / 200;
  }
  const found = $derived.by(() => {
    const words = plain(query).split(/\s+/).filter(Boolean);
    if (!words.length) return items.filter((i) => i.group !== OBJ).slice(0, 60);
    return items
      .map((it) => ({ it, n: score(it, words) }))
      .filter((x) => x.n > 0)
      .sort((a, b) => b.n - a.n)
      .slice(0, 60)
      .map((x) => x.it);
  });
  $effect(() => {
    void query;
    at = 0;
  });

  function go(it: Item | undefined) {
    if (!it) return;
    ui.palette = false;
    void it.run();
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') ui.palette = false;
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      at = (at + (e.key === 'ArrowDown' ? 1 : -1) + found.length) % Math.max(1, found.length);
      list?.querySelectorAll('[role=option]')[at]?.scrollIntoView({ block: 'nearest' });
    } else if (e.key === 'Enter') go(found[at]);
    else return;
    e.preventDefault();
  }
</script>

<div class="modal-backdrop" role="presentation" onclick={() => (ui.palette = false)}></div>
<div class="palette" role="dialog" aria-modal="true" aria-label={tr('Ir para', 'Go to')}>
  <div class="q">
    <Icon name="search" size={16} />
    <input use:focus bind:value={query} onkeydown={key} placeholder={live ? tr('Tabela, script, conexão ou ação', 'Table, script, connection or action') : tr('Conexão, script ou ação', 'Connection, script or action')} role="combobox" aria-expanded="true" aria-controls="palettelist" aria-activedescendant={found.length ? `pi${at}` : undefined} spellcheck="false" />
  </div>
  <div class="list scroll-thin" id="palettelist" role="listbox" aria-label={tr('Resultados', 'Results')} bind:this={list}>
    {#each found as it, i (i)}
      {#if !query && it.group !== found[i - 1]?.group}<h3>{it.group}</h3>{/if}
      <button id="pi{i}" role="option" aria-selected={i === at} class:on={i === at} onpointermove={() => (at = i)} onclick={() => go(it)}>
        <Icon name={it.icon} size={15} /><span class="l">{it.label}</span>
        {#if it.note}<span class="n">{it.note}</span>{/if}
        {#if it.keys}<kbd>{it.keys}</kbd>{/if}
      </button>
    {:else}
      <p>{tr('Nada com esse nome.', 'Nothing with that name.')}{#if !live} {tr('Conecte num banco para achar tabelas.', 'Connect to a database to find tables.')}{/if}</p>
    {/each}
  </div>
</div>

<style>
  .palette {
    position: fixed;
    z-index: 42;
    left: 50%;
    top: 12vh;
    transform: translateX(-50%);
    width: min(620px, calc(100vw - 24px));
    background: var(--panel);
    border: 1px solid var(--line);
    border-radius: 12px;
    box-shadow: var(--shadow);
    overflow: hidden;
  }
  .q {
    display: flex;
    align-items: center;
    gap: 11px;
    padding: 0 16px;
    color: var(--muted);
    border-bottom: 1px solid var(--line);
  }
  .q input {
    all: unset;
    flex: 1;
    height: 48px;
    font-size: 15px;
    color: var(--ink);
  }
  .q input::placeholder {
    color: var(--faint);
  }
  .list {
    max-height: 56vh;
    overflow: auto;
    padding: 6px;
  }
  h3 {
    margin: 9px 10px 4px;
    font: 600 11.5px var(--font);
    color: var(--muted);
  }
  button {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 10px;
    border-radius: 7px;
    font-size: 13.5px;
    cursor: pointer;
    color: var(--ink-2);
  }
  button.on {
    background: var(--accent-soft);
    color: var(--ink);
  }
  .l {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .n {
    font-size: 12px;
    color: var(--muted);
    white-space: nowrap;
  }
  p {
    margin: 0;
    padding: 18px 12px;
    font-size: 13px;
    color: var(--muted);
  }
</style>
