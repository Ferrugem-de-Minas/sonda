<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { locale, tr } from '../../lib/i18n';
  import type { ResultSet } from '../../api/types';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { closeWidget, dashboards, readWidget, type Dashboard, type Widget } from '../../state/dashboards.svelte';
  import ChartView from '../sql/ChartView.svelte';
  import { guess, type ChartKind } from '../../lib/chartData';
  import Icon from '../../components/Icon.svelte';
  import ContextMenu, { type MenuItem } from '../../components/ContextMenu.svelte';

  let { board, widget, visible, tick }: { board: Dashboard; widget: Widget; visible: boolean; tick: number } = $props();
  let rs = $state.raw<ResultSet | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let at = $state(0);
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);
  const conn = $derived(connections.get(widget.connId));

  /** What was asked for during a reading, which may already be old. */
  let again = false;
  async function load() {
    if (!conn) return;
    if (loading) return void (again = true);
    loading = true;
    try {
      // A timer must not open a password window: it waits for someone to connect.
      if (!connections.servers[conn.id] && (connections.needsPassword(conn.id) || !(await connections.connect(conn.id)))) throw new Error(tr(`Conecte em ${conn.name} para ver este gráfico.`, `Connect to ${conn.name} to see this chart.`));
      rs = await readWidget(widget, conn.driver);
      error = null;
      at = Date.now();
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      loading = false;
      if (again) {
        again = false;
        void load();
      }
    }
  }
  $effect(() => {
    void [tick, widget.connId, widget.schema, widget.sql];
    // Only those ask for a reading: following what it changes would read without end.
    if (visible) untrack(() => void load());
  });
  // Someone connected, and this one was waiting for it.
  $effect(() => {
    if (connections.servers[widget.connId] && visible) untrack(() => error && void load());
  });
  onDestroy(() => void closeWidget(widget));

  const change = (f: () => void) => () => {
    f();
    dashboards.save();
  };
  const KINDS: [ChartKind, string][] = [
    ['column', tr('Gráfico de colunas', 'Column chart')],
    ['bar', tr('Gráfico de barras', 'Bar chart')],
    ['line', tr('Gráfico de linha', 'Line chart')],
    ['area', tr('Gráfico de área', 'Area chart')],
    ['scatter', tr('Gráfico de dispersão', 'Scatter chart')],
  ];
  const drawn = $derived(widget.chart ?? (rs ? guess(rs.columns, rs.rows) : null));
  function draw(kind: ChartKind) {
    if (drawn) widget.chart = { ...drawn, kind };
    widget.view = 'chart';
  }
  function more(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const i = board.widgets.indexOf(widget);
    const go = (by: number) => change(() => board.widgets.splice(i + by, 0, ...board.widgets.splice(i, 1)));
    menu = {
      x: r.left,
      y: r.bottom + 4,
      items: [
        ...(drawn ? KINDS : []).map(([kind, label]) => ({ label, icon: widget.view === 'chart' && drawn?.kind === kind ? 'check' : 'chart', action: change(() => draw(kind)) })),
        { label: tr('Número grande', 'Big number'), icon: 'type', action: change(() => (widget.view = 'number')) },
        { label: tr('Tabela', 'Table'), icon: 'table', action: change(() => (widget.view = 'table')) },
        '-',
        { label: widget.wide ? tr('Meia largura', 'Half width') : tr('Largura inteira', 'Full width'), icon: 'fit', action: change(() => (widget.wide = !widget.wide)) },
        ...(i > 0 ? [{ label: tr('Mover para antes', 'Move before'), action: go(-1) }] : []),
        ...(i < board.widgets.length - 1 ? [{ label: tr('Mover para depois', 'Move after'), action: go(1) }] : []),
        '-',
        { label: tr('Renomear…', 'Rename…'), icon: 'edit', action: () => ui.confirm({ title: tr('Renomear', 'Rename'), body: '', input: { label: tr('Título', 'Title'), value: widget.title }, buttons: [{ label: tr('Renomear', 'Rename'), tone: 'primary', action: (t) => change(() => (widget.title = t))() }] }) },
        { label: tr('Abrir o SQL', 'Open the SQL'), icon: 'sql', action: () => workspace.newSqlTab(widget.connId, widget.sql, widget.schema) },
        { label: tr('Tirar do painel', 'Remove from the dashboard'), icon: 'trash', danger: true, action: change(() => board.widgets.splice(i, 1)) },
      ],
    };
  }
  const big = $derived.by(() => {
    const v = rs?.rows[0]?.[Math.max(0, rs.columns.findIndex((c) => c.kind === 'number'))];
    if (v === undefined || v === null) return '—';
    const n = Number(v);
    return typeof v === 'boolean' || Number.isNaN(n) ? String(v) : n.toLocaleString(locale, { maximumFractionDigits: 2 });
  });
</script>

<section class:wide={widget.wide}>
  <header>
    <b>{widget.title}</b>
    <span class="muted">{conn?.name ?? tr('conexão excluída', 'deleted connection')}{at ? ` · ${new Date(at).toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' })}` : ''}</span>
    {#if loading}<span class="spin"></span>{/if}
    <button class="btn sm icon ghost" aria-label={tr('Opções', 'Options')} onclick={more}><Icon name="dots" size={14} /></button>
  </header>
  <div class="body">
    {#if error}<p class="bad">{error}</p>
    {:else if !rs}<p>{conn ? tr('Carregando…', 'Loading…') : ''}</p>
    {:else if widget.view === 'number'}<div class="big">{big}</div>
    {:else if widget.view === 'table'}
      <div class="tbl scroll-thin"><table><thead><tr>{#each rs.columns as c, i (i)}<th class:num={c.kind === 'number'}>{c.name}</th>{/each}</tr></thead><tbody>{#each rs.rows.slice(0, 200) as r, i (i)}<tr>{#each r as v, k (k)}<td class:num={rs.columns[k].kind === 'number'}>{v === null ? 'NULL' : String(v)}</td>{/each}</tr>{/each}</tbody></table></div>
    {:else}<ChartView columns={rs.columns} rows={rs.rows} spec={widget.chart} title={widget.title} bare />{/if}
  </div>
</section>
{#if menu}<ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />{/if}

<style>
  section {
    display: flex;
    flex-direction: column;
    height: 300px;
    border: 1px solid var(--line);
    border-radius: 12px;
    background: var(--panel);
    overflow: hidden;
  }
  .wide {
    grid-column: 1 / -1;
  }
  header {
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 9px 8px 5px 14px;
    font-size: 13px;
  }
  .muted {
    flex: 1;
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .body {
    flex: 1;
    min-height: 0;
  }
  .big {
    height: 85%;
    display: grid;
    place-items: center;
    font: 600 clamp(34px, 5vw, 60px) var(--display);
  }
  p {
    margin: 14px;
    font-size: 13px;
    color: var(--muted);
  }
  .bad {
    color: var(--red);
  }
  .tbl {
    height: 100%;
    overflow: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font: 12px var(--mono);
  }
  th {
    position: sticky;
    top: 0;
    background: var(--panel);
    color: var(--muted);
  }
  th,
  td {
    padding: 4px 14px;
    text-align: left;
    white-space: nowrap;
    max-width: 320px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .num {
    text-align: right;
  }
</style>
