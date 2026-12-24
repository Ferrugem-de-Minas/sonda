<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { app, formatMs, type SqlTab } from '../../state/app.svelte';
  import { FORMATS } from '../../api';
  import type { SelectionStats } from '../../lib/format';
  import type { ShownResult } from '../../state/app.svelte';
  import ChartView from './ChartView.svelte';
  import { guess } from './chartData';
  import { dashboards, type Dashboard } from '../../state/dashboards.svelte';
  import TextView from './TextView.svelte';
  import type { ResultSet } from '../../api/types';
  import { commands } from '../../lib/script';
  import { withComputed } from '../../lib/formula';
  import { extensions } from '../../state/extensions.svelte';
  import { canAnalyze, FORMATTER, quoteIdent } from '../../lib/dialects.svelte';
  import { droppedName, isDefaultSchema, isJoined, nameIn } from '../connections/together';
  import { linksOf } from '../table/relations';
  import { comparedTables, joinHints, tablesOf, type JoinHint, type JoinKey, type TableRef } from './joins';
  import SqlEditor from './SqlEditor.svelte';
  import Grid from '../../components/Grid.svelte';
  import Keys from '../../components/Keys.svelte';
  import Icon from '../../components/Icon.svelte';
  import { titleOf } from '../reports/given';
  import PlanView from './PlanView.svelte';
  import StatsBar from '../../components/StatsBar.svelte';
  import ContextMenu, { type MenuItem } from '../../components/ContextMenu.svelte';

  let { tab }: { tab: SqlTab } = $props();

  let editor: SqlEditor | undefined = $state();
  let grid: Grid | undefined = $state();
  $effect(() => app.pickFrom(tab.id, () => grid?.picked() ?? null));
  let split = $state(0.46);
  let box: HTMLDivElement | undefined = $state();
  let showHistory = $state(false);
  let now = $state(performance.now());

  const conn = $derived(app.conn(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const schemaName = $derived(app.sqlSchema(tab));
  const completion = $derived(schemaName ? (app.completion[`${tab.connId}|${schemaName}`] ?? {}) : {});
  const rs = $derived<ShownResult | undefined>(tab.results[tab.activeResult]);

  $effect(() => {
    const s = schemaName;
    if (s && app.servers[tab.connId] && !app.completion[`${tab.connId}|${s}`]) void app.loadCompletion(tab.connId, s);
  });

  // Databases joined together: the names of all of them, the schemas with a short name first.
  const places = $derived.by(() => {
    if (!isJoined(conn)) return null;
    const list = (app.schemas[tab.connId] ?? []).filter((s) => !s.system).map((s) => ({ name: s.name, short: isDefaultSchema(conn!, s.name) }));
    return list.sort((a, b) => Number(b.short) - Number(a.short)).slice(0, 20);
  });
  const asked = new Set<string>();
  $effect(() => {
    if (!places || !app.servers[tab.connId]) return;
    for (const p of places) {
      const key = `${tab.connId}|${p.name}`;
      if (app.completion[key] || asked.has(key)) continue;
      asked.add(key);
      void app.loadCompletion(tab.connId, p.name);
    }
  });
  const joined = $derived(
    places?.flatMap((p) =>
      Object.entries(app.completion[`${tab.connId}|${p.name}`] ?? {}).flatMap(([table, columns]) => {
        const row = { table, columns, where: p.name, schema: p.name };
        const full = nameIn(conn!, p.name, table);
        // `alias.schema.table` is offered too, for who writes it in full.
        return p.short ? [{ ...row, name: full, short: true }, { ...row, name: `${p.name}.${table}`, short: false }] : [{ ...row, name: full, short: true }];
      }),
    ) ?? null,
  );

  /** The conditions for the JOIN being written, with the keys that the database has. */
  const hints = (sql: string) => hintsFor(tablesOf(sql));
  async function hintsFor(refs: TableRef[]): Promise<JoinHint[]> {
    const same = (a: string, b: string) => a.toLowerCase() === b.toLowerCase();
    const schemas = new Set<string>();
    const find = (names: string[]) => {
      const table = names.at(-1)!;
      const at = names.slice(0, -1).join('.');
      if (joined) {
        const t = joined.find((x) => same(x.name.replace(/"/g, ''), names.join('.')));
        if (t) schemas.add(t.schema);
        return t ? { id: `${t.schema}|${t.table}`, name: t.table, columns: t.columns } : null;
      }
      const place = at || schemaName;
      const known = Object.entries(app.completion).find(([k]) => same(k, `${tab.connId}|${place}`));
      const t = known && Object.entries(known[1]).find(([k]) => same(k, table));
      const schema = known?.[0].slice(tab.connId.length + 1) ?? '';
      if (t) schemas.add(schema);
      return t ? { id: `${schema}|${t[0]}`, name: t[0], columns: t[1] } : null;
    };
    for (const r of refs) {
      const at = r.names.slice(0, -1).join('.');
      const s = at && !joined ? (app.schemas[tab.connId] ?? []).find((x) => same(x.name, at)) : undefined;
      if (s && !app.completion[`${tab.connId}|${s.name}`]) await app.loadCompletion(tab.connId, s.name);
      find(r.names);
    }
    // The names already help while the keys are read.
    const keys: JoinKey[] = [];
    const read = Promise.all(
      [...schemas].map(async (s) => {
        for (const v of app.virtualKeys) if (v.connId === tab.connId && v.schema === s) keys.push({ from: `${s}|${v.from}`, fromColumns: v.fromColumns, to: `${s}|${v.to}`, toColumns: v.toColumns });
        for (const l of await linksOf(tab.connId, s).catch(() => [])) keys.push({ from: `${s}|${l.from}`, fromColumns: l.fromColumns, to: `${s}|${l.to}`, toColumns: l.toColumns });
      }),
    );
    await Promise.race([read, new Promise((r) => setTimeout(r, 700))]);
    return joinHints(refs, find, keys, (c) => quoteIdent(c, joined ? 'postgres' : dialect));
  }

  /** What to do about an ON that compares tables, said in an example that runs. */
  async function onAdvice(sql: string): Promise<string> {
    const refs = comparedTables(sql);
    if (!refs) return '';
    const example = (await hintsFor(refs))[0]?.text;
    return tr('O ON compara colunas, não tabelas.', 'ON compares columns, not tables.') + (example ? tr(` Por exemplo: ON ${example}`, ` For example: ON ${example}`) : '');
  }

  function dropTable() {
    const r = app.draggedTable && droppedName(app.draggedTable, tab.connId, schemaName);
    if (!r) return null;
    if ('text' in r) return r.text;
    if (r.problem) app.notify(r.problem, 'info');
    return null;
  }

  // Running clock
  $effect(() => {
    if (!tab.running) return;
    now = performance.now();
    const t = setInterval(() => (now = performance.now()), 100);
    return () => clearInterval(t);
  });

  // SQL the assistant panel sent to this editor.
  $effect(() => {
    const text = tab.aiInsert;
    if (!text || !editor) return;
    editor.insert(text.endsWith('\n') ? text : text + '\n');
    tab.aiInsert = null;
  });

  /** An `@ai pedido` line in the statement under the cursor (or the selection). */
  function aiRequest(): { line: string; request: string } | null {
    const cur = editor?.current();
    if (!cur) return null;
    const m = /^[ \t]*(?:--[ \t]*)?@ai\b[ \t]*(.*)$/im.exec(cur.text);
    return m ? { line: m[0], request: m[1].trim() } : null;
  }

  async function aiWrite(r: { line: string; request: string }) {
    if (!r.request) {
      app.notify(tr('Escreva depois de @ai o que a consulta deve fazer.', 'After @ai, write what the query should do.'), 'info');
      return;
    }
    if (tab.aiWorking) return;
    tab.aiWorking = true;
    try {
      const { sql, message } = await app.aiSql(tab.connId, r.request, schemaName ?? null);
      if (!sql) {
        app.notify(message ?? tr('A IA não devolveu SQL.', "The AI didn't return SQL."), 'error');
        return;
      }
      // The line may have moved while the answer came; find it again.
      const at = tab.sql.indexOf(r.line);
      const text = `-- ${r.request}\n${sql.replace(/;?\s*$/, ';')}`;
      if (at >= 0) editor?.replace(at, at + r.line.length, text);
      else editor?.insert(text + '\n');
    } finally {
      tab.aiWorking = false;
    }
  }

  function askAbout() {
    const cur = editor?.current();
    const sql = (cur?.text ?? tab.sql).trim();
    app.aiAbout(tab.connId, sql, sql ? '' : '');
  }

  function errorText(r: ResultSet) {
    const e = r.error!;
    return [e.message, e.detail && `${tr('Detalhe', 'Detail')}: ${e.detail}`, e.hint && `${tr('Dica', 'Hint')}: ${e.hint}`].filter(Boolean).join('\n');
  }

  function errorRange(r: ResultSet | undefined) {
    if (!r?.error || (r as ShownResult).pinned) return null;
    if (r.error.position) {
      const chars = [...r.statement];
      const before = chars.slice(0, r.error.position - 1).join('');
      const from = r.start + before.length;
      const word = /^[^\s,;()]+/.exec(chars.slice(r.error.position - 1).join(''))?.[0] ?? ' ';
      return { from, to: from + word.length };
    }
    return { from: r.start, to: r.end };
  }

  function startDrag(e: PointerEvent) {
    e.preventDefault();
    const move = (ev: PointerEvent) => {
      if (!box) return;
      const r = box.getBoundingClientRect();
      split = Math.min(0.85, Math.max(0.12, (ev.clientY - r.top) / r.height));
    };
    const up = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', up);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', up);
  }

  /** What the grid, the chart and the text show. */
  const seen = $derived(rs?.isQuery ? withComputed(rs.columns, rs.rows, rs.computed) : null);
  const fresh = $derived(tab.results.filter((r) => !r.pinned));
  const said = $derived(fresh.reduce((n, r) => n + r.messages.length, 0));

  function pin(r: ShownResult) {
    if (r.pinned) {
      const i = tab.results.indexOf(r);
      r.pinned = undefined;
      // Only what the last run brought stays without a pin.
      if (r.start < 0) tab.results.splice(i, 1);
      tab.activeResult = Math.max(0, Math.min(tab.activeResult, tab.results.length - 1));
      return;
    }
    r.pinned = new Date().toLocaleTimeString(locale, { hour: '2-digit', minute: '2-digit' });
  }
  /** Puts the result, as it is shown now, on a dashboard. */
  function toBoard(e: MouseEvent, r: ShownResult) {
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const add = (d: Dashboard) => {
      const chart = r.chart ?? guess(r.columns, r.rows);
      dashboards.add(d, { title: tab.scriptPath ? tab.title : (r.columns[chart?.ys[0] ?? 0]?.name ?? tab.title), connId: tab.connId, schema: schemaName ?? null, sql: r.statement, view: r.rows.length === 1 && r.columns.length <= 2 ? 'number' : r.view === 'chart' && chart ? 'chart' : 'table', chart: r.view === 'chart' && chart ? $state.snapshot(chart) : chart, wide: false });
      app.openDashboard(d.id);
    };
    menu = {
      x: b.left,
      y: b.top - 16 - (dashboards.list.filter((x) => app.showsDashboard(x)).length + 1) * 32,
      items: [
        ...dashboards.list.filter((x) => app.showsDashboard(x)).map((d) => ({ label: d.name, icon: 'chart', action: () => add(d) })),
        { label: tr('Novo painel…', 'New dashboard…'), icon: 'plus', action: () => app.confirm({ title: tr('Novo painel', 'New dashboard'), body: '', input: { label: tr('Nome', 'Name'), value: '' }, buttons: [{ label: tr('Criar', 'Create'), tone: 'primary', action: (name) => add(dashboards.create(name)) }] }) },
      ],
    };
  }
  function toReport(r: ShownResult) {
    const at = tab.sql.indexOf(r.statement.trim());
    const title = titleOf(r.statement, at > 0 ? tab.sql.slice(0, at) : '') ?? tab.title;
    app.newReport(tab.connId, [{ name: 'q', title, connId: tab.connId, schema: schemaName ?? null, sql: r.statement.trim() }]);
  }
  const VIEWS = [['grid', 'table', tr('Grade', 'Grid')], ['chart', 'chart', tr('Gráfico', 'Chart')], ['text', 'script', tr('Texto', 'Text')]] as const;

  function resultLabel(r: ShownResult, i: number) {
    if (r.pinned) return `${r.pinned} · ${r.rows.length}${r.truncated ? '+' : ''}`;
    i = fresh.indexOf(r);
    const kw = r.statement.replace(/^(\s|--[^\n]*\n|\/\*[\s\S]*?\*\/)*/, '').split(/\s+/)[0]?.toUpperCase() ?? '';
    if (r.error) return tr(`${i + 1} · erro`, `${i + 1} · error`);
    if (r.isQuery) return `${i + 1} · ${kw} ${r.rows.length}${r.truncated ? '+' : ''}`;
    return `${i + 1} · ${kw}`;
  }

  let stats = $state<SelectionStats | null>(null);
  let recordView = $state(false);
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);
  const canTransact = $derived(dialect !== 'clickhouse' && !conn?.readOnly);

  function below(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return { x: r.left, y: r.bottom + 4 };
  }

  function exportMenu(e: MouseEvent, r: ResultSet) {
    const b = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const seen = withComputed(r.columns, r.rows, (r as ShownResult).computed);
    const extra = extensions.menu('result', tab.connId, () => ({ schema: schemaName, sql: r.statement, result: { ...seen, truncated: r.truncated } }));
    menu = {
      x: b.left,
      y: b.top - 16 - (FORMATS.length + 1 + extra.length) * 32,
      items: [
        ...FORMATS.map((f) => ({ label: f.label, hint: f.note, action: () => app.exportResult(tab.connId, r, f.id, tr('resultado', 'result'), schemaName) })),
        ...(extra.length ? ['-' as const, ...extra] : []),
        '-',
        { label: tr('Salvar como tarefa…', 'Save as task…'), icon: 'event', hint: tr('Para exportar de novo depois', 'To export again later'), action: () => app.openTasks(app.exportTask(tab.connId, r.statement, schemaName ?? null, tab.title)) },
      ],
    };
  }

  async function format() {
    const cur = editor?.current();
    const whole = !cur || cur.from === cur.to || cur.text === tab.sql;
    const sel = editor && cur && !whole ? cur : null;
    const text = sel ? sel.text : tab.sql;
    if (!text.trim()) return;
    try {
      const { format: fmt } = await import('sql-formatter');
      const language = FORMATTER[dialect];
      const pretty = (sql: string) => fmt(sql, {
        language,
        keywordCase: 'upper',
        tabWidth: 2,
        linesBetweenQueries: 2,
        paramTypes: { custom: [{ regex: String.raw`\$\{\s*[A-Za-z_][\w.]*\s*\}` }, { regex: String.raw`:[A-Za-z_]\w*` }] },
      });
      // Command lines stay as they are, and the SQL between them is formatted.
      const parts: string[] = [];
      let at = 0;
      for (const c of [...commands(text, dialect), null]) {
        const sql = text.slice(at, c?.from).trim();
        if (sql) parts.push((parts.length ? '\n' : '') + pretty(sql));
        if (c) parts.push((sql ? '\n' : '') + text.slice(c.from, c.to).trim());
        at = c?.to ?? text.length;
      }
      const out = parts.join('\n');
      if (sel) editor?.replace(sel.from, sel.to, out);
      else editor?.replace(0, tab.sql.length, out + (tab.sql.endsWith('\n') ? '\n' : ''));
    } catch (e) {
      app.notify(tr(`Não consegui formatar: ${String((e as Error).message ?? e).split('\n')[0]}`, `Couldn't format: ${String((e as Error).message ?? e).split('\n')[0]}`), 'error');
    }
  }

  function explain(analyze = false) {
    const cur = editor?.current();
    if (!cur || !cur.text.trim()) {
      app.notify(tr('Coloque o cursor num comando para ver o plano.', 'Place the cursor on a command to see its plan.'), 'info');
      return;
    }
    const isRead = /^\s*(\(|select|with|values|table|show)\b/i.test(cur.text.replace(/^(\s|--[^\n]*\n|\/\*[\s\S]*?\*\/)*/, ''));
    if (analyze && dialect === 'postgres' && !isRead) {
      app.confirm({
        title: tr('O plano com execução roda o comando', 'The plan with execution runs the command'),
        body: tr('EXPLAIN ANALYZE executa o comando de verdade para medir o tempo. Num comando que altera dados, as alterações acontecem.', 'EXPLAIN ANALYZE really runs the command to measure the time. For a command that changes data, the changes happen.'),
        sql: cur.text.trim(),
        buttons: [{ label: tr('Executar e medir', 'Run and measure'), tone: 'danger', action: () => app.explain(tab, cur.text, true) }],
      });
      return;
    }
    void app.explain(tab, cur.text, analyze);
  }

  function outline() {
    const list = editor?.outline() ?? [];
    if (!list.length || !box) return;
    const r = box.getBoundingClientRect();
    menu = { x: r.left + 60, y: r.top + 12, items: list.slice(0, 200).map((s) => ({ label: s.text.length > 70 ? s.text.slice(0, 69) + '…' : s.text, hint: String(s.line), action: () => editor?.goTo(s.at) })) };
  }

  function command(c: 'save' | 'open' | 'format' | 'explain' | 'outline') {
    if (c === 'save') void app.saveFile(tab);
    else if (c === 'open') void app.openFile(tab);
    else if (c === 'outline') outline();
    else if (c === 'format') void format();
    else explain();
  }

  function moreMenu(e: MouseEvent) {
    const items: (MenuItem | '-')[] = [
      { label: tr('Abrir arquivo .sql', 'Open .sql file'), icon: 'folder', hint: app.keys('open'), action: () => app.openFile(tab) },
      { label: tab.filePath ? tr('Salvar', 'Save') : tr('Salvar como arquivo', 'Save as file'), icon: 'save', hint: app.keys('save'), action: () => app.saveFile(tab) },
    ];
    if (tab.filePath) items.push({ label: tr('Salvar como…', 'Save as…'), action: () => app.saveFile(tab, true) });
    items.push('-', { label: tr('Ir para um comando…', 'Go to a statement…'), icon: 'script', hint: app.keys('outline'), action: () => setTimeout(outline) });
    items.push({ label: tr('Formatar SQL', 'Format SQL'), icon: 'wand', hint: app.keys('format'), action: format });
    items.push({ label: tr('Plano de execução', 'Execution plan'), icon: 'plan', hint: app.keys('explain'), action: () => explain() });
    if (canAnalyze(dialect)) items.push({ label: dialect === 'clickhouse' ? tr('Plano do pipeline', 'Pipeline plan') : tr('Plano com execução real', 'Plan with actual execution'), icon: 'activity', action: () => explain(true) });
    const extra = extensions.menu('editor', tab.connId, () => ({ schema: schemaName, sql: editor?.current()?.text ?? tab.sql }));
    if (extra.length) items.push('-', ...extra);
    menu = { ...below(e), items };
  }

  const history = $derived(app.history.filter((h) => h.connId === tab.connId).slice(0, 60));
  function ago(t: number) {
    const s = Math.round((Date.now() - t) / 1000);
    if (s < 60) return tr('agora', 'now');
    if (s < 3600) return `${Math.floor(s / 60)} min`;
    if (s < 86400) return `${Math.floor(s / 3600)} h`;
    return new Date(t).toLocaleDateString(locale);
  }
</script>

<section class="sqltab">
  <div class="toolbar">
    <div class="left">
      {#if tab.running}
        <button class="btn run going" onclick={() => app.cancel(tab)} disabled={dialect === 'sqlite'} title={dialect === 'sqlite' ? tr('O SQLite não permite cancelar', "SQLite can't cancel") : tr('Cancelar o comando em andamento', 'Cancel the running command')}>
          <Icon name="stop" size={13} />{dialect === 'sqlite' ? tr('Executando', 'Running') : tr('Cancelar', 'Cancel')}<span class="clock">{formatMs(Math.max(0, now - tab.startedAt))}</span>
        </button>
      {:else}
        <button class="btn primary run" onclick={() => editor?.runCurrent()} title={tr('Executar o comando sob o cursor', 'Run the command under the cursor') + app.hint('run')}>
          <Icon name="play" size={14} />{tr('Executar', 'Run')}
          {#if app.keys('run')}<kbd>{app.keys('run')}</kbd>{/if}
        </button>
      {/if}
      <button class="btn ghost" disabled={tab.running} onclick={() => editor?.runAll()} title={tr('Executar o script inteiro', 'Run the whole script') + app.hint('run_script')}>
        <Icon name="playall" size={14} />Script
      </button>
      <button class="btn ghost" disabled={tab.running} onclick={() => explain()} title={tr('Plano de execução do comando sob o cursor', 'Execution plan of the command under the cursor') + app.hint('explain')}>
        <Icon name="plan" size={14} />{tr('Plano', 'Plan')}
      </button>
      <button class="btn ghost ai" onclick={askAbout} title={tr('Perguntar ao assistente sobre o comando sob o cursor', 'Ask the assistant about the command under the cursor')} disabled={tab.aiWorking}>
        {#if tab.aiWorking}<span class="spin"></span>{tr('Escrevendo…', 'Writing…')}{:else}<Icon name="sparkle" size={14} />{tr('IA', 'AI')}{/if}
      </button>
      <button class="btn icon ghost" onclick={moreMenu} title={tr('Arquivo e mais opções', 'File and more options')} aria-label={tr('Mais opções', 'More options')}><Icon name="dots" size={15} /></button>
    </div>
    <div class="right">
      {#if canTransact}
        <div class="commit" class:manual={tab.manualCommit} role="group" aria-label={tr('Modo de confirmação', 'Commit mode')}>
          <button class:on={!tab.manualCommit} onclick={() => app.setManualCommit(tab, false)} title={tr('Cada comando é salvo na hora', 'Each command is saved immediately')}>Auto</button>
          <button class:on={tab.manualCommit} onclick={() => app.setManualCommit(tab, true)} title={tr('As alterações esperam você confirmar ou desfazer', 'Changes wait for you to commit or roll back')}>Manual</button>
        </div>
        {#if tab.inTransaction}
          <span class="txn" title={tr('Há alterações que só valem depois de confirmar', 'There are changes that only take effect after you commit')}><span class="pip"></span>{tr('Transação aberta', 'Open transaction')}</span>
          <button class="btn sm" onclick={() => app.endTransaction(tab, true)} disabled={tab.running}><Icon name="check" size={13} />{tr('Confirmar', 'Commit')}</button>
          <button class="btn sm" onclick={() => app.endTransaction(tab, false)} disabled={tab.running}><Icon name="undo" size={13} />{tr('Desfazer', 'Roll back')}</button>
        {/if}
      {/if}
      <label class="target" title={tr('Conexão deste editor', "This editor's connection")}>
        <span class="dot" style:background={conn?.color ?? 'var(--faint)'}></span>
        <select bind:value={tab.connId} aria-label={tr('Conexão', 'Connection')} disabled={tab.inTransaction} onchange={() => { const info = app.scripts.find((x) => x.path === tab.scriptPath); if (info) void app.setScriptMeta(info, { connId: tab.connId }); }}>
          {#each app.choices(tab.connId) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
        </select>
      </label>
      {#if (app.schemas[tab.connId] ?? []).length > 1}
        <label class="target" title={tr('Esquema usado no autocompletar', 'Schema used for autocompletion')}>
          <Icon name="schema" size={13} />
          <select value={schemaName} onchange={(e) => (tab.schema = (e.target as HTMLSelectElement).value)} aria-label={tr('Esquema', 'Schema')}>
            {#each (app.schemas[tab.connId] ?? []).filter((s) => !s.system || s.name === schemaName) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
          </select>
        </label>
      {/if}
      <button class="btn icon ghost" class:on={showHistory} title={tr('Histórico', 'History')} aria-label={tr('Histórico', 'History')} onclick={() => (showHistory = !showHistory)}><Icon name="history" /></button>
    </div>
  </div>

  <div class="body" bind:this={box}>
    <div class="edit" style:height="{split * 100}%">
      <div class="editor-host">
        <SqlEditor
          bind:this={editor}
          value={tab.sql}
          {dialect}
          {completion}
          {joined}
          {hints}
          onDropTable={dropTable}
          defaultSchema={schemaName}
          error={errorRange(rs)}
          onChange={(v) => {
            if (v !== tab.sql) tab.dirty = true;
            tab.sql = v;
            app.scriptEdited(tab);
          }}
          onCommand={command}
          onDefinition={(names) => void app.openDefinition(tab.connId, schemaName ?? undefined, names)}
          onRun={(mode, cursor, sel) => {
            const ai = mode !== 'all' ? aiRequest() : null;
            if (ai) void aiWrite(ai);
            else void app.run(tab, mode, cursor, sel);
          }}
        />
      </div>
      {#if showHistory}
        <aside class="history scroll-thin">
          <header>{tr('Histórico', 'History')} <span>{history.length}</span></header>
          {#if history.length === 0}<p class="none">{tr('As consultas executadas aparecem aqui.', 'The queries you run appear here.')}</p>{/if}
          {#each history as h, i (i)}
            <button class="hitem" class:bad={!h.ok} onclick={() => editor?.insert(h.sql + (h.sql.trim().endsWith(';') ? '\n' : ';\n'))} title={tr('Inserir no editor', 'Insert in editor')}>
              <code>{h.sql}</code>
              <span>{ago(h.at)} · {formatMs(h.ms)}</span>
            </button>
          {/each}
        </aside>
      {/if}
    </div>

    <div class="splitter" role="separator" aria-orientation="horizontal" onpointerdown={startDrag}><span></span></div>

    <div class="results">
      {#if tab.results.length > 1 || said || tab.activeResult < 0}
        <div class="rtabs scroll-thin">
          {#each tab.results as r, i (i)}
            <button class="rtab" class:active={i === tab.activeResult} class:err={!!r.error} title={r.statement.slice(0, 400)} onclick={() => (tab.activeResult = i)}>{#if r.pinned}<Icon name="pin" size={11} />{/if}{resultLabel(r, i)}</button>
          {/each}
          {#if fresh.length}<button class="rtab" class:active={tab.activeResult < 0} onclick={() => (tab.activeResult = -1)}>{tr('Saída', 'Output')}{#if said}<em>{said}</em>{/if}</button>{/if}
        </div>
      {/if}

      <div class="rbody">
        {#if tab.plan}
          <PlanView plan={tab.plan} onClose={() => (tab.plan = null)} />
        {:else if tab.activeResult < 0 && fresh.length}
          <div class="output scroll-thin">
            {#each fresh as r, i (i)}
              <div class="oline" class:bad={!!r.error}>
                <button onclick={() => (tab.activeResult = tab.results.indexOf(r))}><code>{r.statement.replace(/\s+/g, ' ').slice(0, 160)}</code></button>
                <span>{r.error ? r.error.message : r.isQuery ? `${r.rows.length.toLocaleString(locale)}${r.truncated ? '+' : ''} ${tr('linhas', 'rows')}` : r.rowsAffected === null ? 'ok' : `${r.rowsAffected.toLocaleString(locale)} ${tr('afetadas', 'affected')}`} · {formatMs(r.durationMs)}</span>
                {#each r.messages as m, k (k)}<pre>{m}</pre>{/each}
              </div>
            {/each}
          </div>
        {:else if tab.running && !rs}
          <div class="state"><span class="pulse"></span>{tr('Executando…', 'Running…')} {formatMs(now - tab.startedAt)}</div>
        {:else if !rs}
          <div class="state idle">
            <div class="keys">
              <span><Keys id="run" /> {tr('executa o comando sob o cursor', 'runs the command under the cursor')}</span>
              <span><Keys id="run_script" /> {tr('executa o script', 'runs the script')}</span>
              <span><kbd>Ctrl</kbd> <kbd>{tr('Espaço', 'Space')}</kbd> {tr('sugere tabelas e colunas', 'suggests tables and columns')}</span>
            </div>
          </div>
        {:else if rs.error}
          <div class="error">
            <div class="etitle"><Icon name="warn" size={16} />{rs.error.message}</div>
            {#if rs.error.detail}<p><b>{tr('Detalhe', 'Detail')}</b> {rs.error.detail}</p>{/if}
            {#await onAdvice(rs.statement) then advice}{#if advice}<p><b>{tr('Dica', 'Hint')}</b> {advice}</p>{/if}{/await}
            {#if rs.error.hint}<p><b>{tr('Dica', 'Hint')}</b> {rs.error.hint}</p>{/if}
            <p class="emeta">{#if rs.error.code}{tr('Código', 'Code')} {rs.error.code} · {/if}{formatMs(rs.durationMs)}</p>
            <button class="btn sm explain" onclick={() => app.explainError(tab.connId, rs.statement, errorText(rs))}><Icon name="sparkle" size={13} />{tr('Explicar com a IA', 'Explain with AI')}</button>
            <pre>{rs.statement}</pre>
          </div>
        {:else if rs.isQuery && rs.view === 'chart'}
          {#key rs.statement}<ChartView columns={seen!.columns} rows={seen!.rows} truncated={rs.truncated} bind:spec={() => rs.chart ?? null, (v) => (rs.chart = v)} />{/key}
        {:else if rs.isQuery && rs.view === 'text'}
          <TextView columns={seen!.columns} rows={seen!.rows} />
        {:else if rs.isQuery}
          <Grid bind:this={grid} onInspect={() => app.showPanel('details')} columns={rs.columns} rows={rs.rows} computed={rs.computed} onComputed={(list) => (rs.computed = list)} truncated={rs.truncated} loading={tab.running} onLoadMore={() => app.loadMore(tab)} emptyText={tr('A consulta não retornou linhas', 'The query returned no rows')} {dialect} bind:stats bind:recordView />
        {:else}
          <div class="state done">
            <Icon name="info" size={16} />
            {rs.rowsAffected === null ? tr('Comando executado', 'Command executed') : `${rs.rowsAffected.toLocaleString(locale)} ${rs.rowsAffected === 1 ? tr('linha afetada', 'row affected') : tr('linhas afetadas', 'rows affected')}`}
            <span class="muted">· {formatMs(rs.durationMs)}</span>
            {#if rs.messages.length}<pre class="msgs scroll-thin">{rs.messages.join('\n')}</pre>{/if}
          </div>
        {/if}
        {#if tab.running && rs}<div class="busy"></div>{/if}
      </div>

      {#if rs && rs.isQuery && !rs.error && !tab.plan}
        <footer class="rfoot">
          <span><b>{rs.rows.length.toLocaleString(locale)}</b> {rs.rows.length === 1 ? tr('linha', 'row') : tr('linhas', 'rows')}{rs.truncated ? tr(', há mais', ', there are more') : ''}</span>
          <span class="muted">{formatMs(rs.durationMs)}</span>
          {#if rs.truncated}<button class="btn sm ghost" disabled={tab.running} onclick={() => app.loadMore(tab)}>{tr('Carregar mais', 'Load more')} {app.rowLimit.toLocaleString(locale)}</button>{/if}
          <span class="grow"></span>
          {#if stats}<StatsBar {stats} />{/if}
          <span class="rviews" role="group" aria-label={tr('Como ver', 'View as')}>
            {#each VIEWS as [v, icon, label] (v)}<button class:on={(rs.view ?? 'grid') === v} title={label} aria-label={label} aria-pressed={(rs.view ?? 'grid') === v} onclick={() => (rs.view = v)}><Icon name={icon} size={14} /></button>{/each}
          </span>
          <button class="btn sm ghost" onclick={(e) => toBoard(e, rs)} title={tr('Mostra este resultado num painel que se atualiza sozinho', 'Shows this result on a dashboard that refreshes by itself')}><Icon name="chart" size={13} />{tr('Pôr no painel', 'Add to dashboard')}</button>
          <button class="btn sm ghost" onclick={() => toReport(rs)} title={tr('Uma página para apresentar, com esta e outras consultas suas', 'A page to present, with this and other queries of yours')}><Icon name="report" size={13} />{tr('Criar relatório', 'Create report')}</button>
          <button class="btn sm ghost" class:on={!!rs.pinned} onclick={() => pin(rs)} title={tr('Guarda este resultado quando você rodar outra consulta', 'Keeps this result when you run another query')}><Icon name="pin" size={13} /><span class="lb">{rs.pinned ? tr('Soltar', 'Unpin') : tr('Fixar', 'Pin')}</span></button>
          <button class="btn sm ghost" class:on={recordView} onclick={() => (recordView = !recordView)} title={tr('Ver uma linha por vez', 'View one row at a time')}><Icon name="record" size={13} /><span class="lb">{tr('Registro', 'Record')}</span></button>
          <button class="btn sm" onclick={(e) => exportMenu(e, rs)} title={tr('Exporta o resultado completo, não só as linhas carregadas', 'Exports the complete result, not just the loaded rows')}><Icon name="download" size={14} />{tr('Exportar', 'Export')}</button>
        </footer>
      {/if}
    </div>
  </div>
</section>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  .run {
    min-width: 150px;
    justify-content: center;
  }
  .clock {
    margin-left: 4px;
    font-variant-numeric: tabular-nums;
    color: var(--muted);
  }
  .commit {
    display: inline-flex;
    height: 30px;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 7px;
    background: var(--panel-2);
  }
  .commit button {
    all: unset;
    padding: 0 10px;
    border-radius: 5px;
    font-size: 12.5px;
    color: var(--muted);
    cursor: pointer;
    line-height: 24px;
  }
  .commit button:hover {
    color: var(--ink);
  }
  .commit button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .commit button.on {
    background: var(--panel-3);
    color: var(--ink);
    font-weight: 600;
  }
  .commit.manual button.on {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .txn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--yellow);
    font-weight: 600;
  }
  .pip {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--yellow);
    box-shadow: 0 0 0 0 color-mix(in srgb, var(--yellow) 60%, transparent);
    animation: pip 1.8s ease-out infinite;
  }
  @keyframes pip {
    70% {
      box-shadow: 0 0 0 6px transparent;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .pip {
      animation: none;
    }
  }
  .btn.on {
    color: var(--accent);
    border-color: var(--accent);
  }
  .sqltab {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .toolbar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
    background: var(--panel);
    flex-wrap: wrap;
  }
  .left,
  .right {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .run kbd {
    background: rgba(255, 255, 255, 0.16);
    border-color: rgba(255, 255, 255, 0.25);
    color: inherit;
    margin-left: 2px;
  }
  .target {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 4px 0 10px;
    border: 1px solid var(--line);
    border-radius: 6px;
    background: var(--panel-2);
    color: var(--muted);
  }
  .target select {
    background-color: transparent;
    border: none;
    color: var(--ink);
    height: 28px;
    outline: none;
    max-width: 180px;
    cursor: pointer;
  }
  .target select option {
    background: var(--panel-2);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .btn.on {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .body {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .edit {
    display: flex;
    min-height: 60px;
  }
  .editor-host {
    flex: 1;
    min-width: 0;
  }
  .rtab em {
    margin-left: 6px;
    font-style: normal;
    color: var(--teal);
  }
  .rviews {
    display: flex;
    border: 1px solid var(--line);
    border-radius: 6px;
    overflow: hidden;
  }
  .rviews button {
    all: unset;
    display: grid;
    place-items: center;
    width: 29px;
    height: 24px;
    cursor: pointer;
    color: var(--muted);
  }
  .rviews .on {
    background: var(--accent-soft);
    color: var(--ink);
  }
  .rviews button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .output {
    height: 100%;
    overflow: auto;
    padding: 8px 14px;
    font-size: 12.5px;
  }
  .oline {
    padding: 5px 0;
    border-bottom: 1px solid var(--line-soft);
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 2px 16px;
  }
  .oline button {
    all: unset;
    cursor: pointer;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .oline button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .oline > span {
    color: var(--muted);
  }
  .oline.bad > span {
    color: var(--red);
  }
  .oline pre,
  .msgs {
    grid-column: 1 / -1;
    margin: 2px 0;
    font: 12.5px/1.5 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
  }
  .msgs {
    flex-basis: 100%;
    max-height: 60%;
    overflow: auto;
    text-align: left;
  }
  .history {
    width: 300px;
    border-left: 1px solid var(--line);
    background: var(--panel-2);
    overflow: auto;
  }
  .history header {
    position: sticky;
    top: 0;
    padding: 9px 12px;
    font-weight: 600;
    font-size: 12.5px;
    background: var(--panel-2);
    border-bottom: 1px solid var(--line);
  }
  .history header span {
    color: var(--faint);
    font-weight: 400;
    margin-left: 4px;
  }
  .none {
    padding: 12px;
    margin: 0;
    color: var(--muted);
    font-size: 13px;
  }
  .hitem {
    all: unset;
    box-sizing: border-box;
    display: block;
    width: 100%;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-soft);
    cursor: pointer;
  }
  .hitem:hover {
    background: var(--panel-3);
  }
  .hitem code {
    display: -webkit-box;
    -webkit-line-clamp: 3;
    line-clamp: 3;
    -webkit-box-orient: vertical;
    overflow: hidden;
    font: 12px/1.45 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
    word-break: break-word;
  }
  .hitem.bad code {
    color: var(--red);
  }
  .hitem span {
    font-size: 11px;
    color: var(--faint);
  }
  .splitter {
    height: 7px;
    cursor: row-resize;
    display: grid;
    place-items: center;
    background: var(--panel);
    border-top: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    touch-action: none;
  }
  .splitter span {
    width: 36px;
    height: 3px;
    border-radius: 2px;
    background: var(--line);
  }
  .splitter:hover span {
    background: var(--accent);
  }
  .results {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    background: var(--panel);
  }
  .rtabs {
    display: flex;
    gap: 2px;
    padding: 6px 8px 0;
    border-bottom: 1px solid var(--line);
    overflow-x: auto;
    background: var(--panel-2);
  }
  .rtab {
    all: unset;
    padding: 5px 11px 6px;
    font: 12px var(--mono);
    color: var(--muted);
    border-radius: 6px 6px 0 0;
    cursor: pointer;
    white-space: nowrap;
  }
  .rtab:hover {
    color: var(--ink);
  }
  .rtab.active {
    background: var(--panel);
    color: var(--ink);
    box-shadow: inset 0 2px 0 var(--teal);
  }
  .rtab.err {
    color: var(--red);
  }
  .rtab.active.err {
    box-shadow: inset 0 2px 0 var(--red);
  }
  .rbody {
    position: relative;
    flex: 1;
    min-height: 0;
  }
  .state {
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    color: var(--muted);
  }
  .state.done {
    flex-wrap: wrap;
    align-content: center;
    color: var(--ink);
  }
  .keys {
    display: grid;
    gap: 9px;
    font-size: 13px;
  }
  .muted {
    color: var(--muted);
  }
  .pulse {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    background: var(--teal);
    animation: pulse 1s ease-in-out infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.3;
      transform: scale(0.7);
    }
  }
  .busy {
    position: absolute;
    left: 0;
    right: 0;
    top: 0;
    height: 2px;
    background: linear-gradient(90deg, transparent, var(--teal), transparent);
    background-size: 40% 100%;
    background-repeat: no-repeat;
    animation: slide 1s linear infinite;
  }
  @keyframes slide {
    from {
      background-position: -40% 0;
    }
    to {
      background-position: 140% 0;
    }
  }
  .error {
    padding: 16px 18px;
    overflow: auto;
    height: 100%;
  }
  .explain {
    margin-top: 10px;
    color: var(--accent);
  }
  .ai {
    color: var(--accent);
  }
  .etitle {
    display: flex;
    gap: 9px;
    align-items: flex-start;
    color: var(--red);
    font-weight: 600;
    font-size: 14.5px;
  }
  .etitle :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .error p {
    margin: 8px 0 0 25px;
    color: var(--ink-2);
  }
  .error p b {
    color: var(--muted);
    font-weight: 600;
    margin-right: 6px;
  }
  .error .emeta {
    color: var(--faint);
    font-size: 12px;
  }
  .error pre {
    margin: 12px 0 0 25px;
    padding: 10px 12px;
    border-radius: 6px;
    background: var(--panel-2);
    font: 12px/1.5 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
    max-height: 160px;
    overflow: auto;
  }
  .rfoot {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 36px;
    padding: 0 10px;
    border-top: 1px solid var(--line);
    font-size: 12.5px;
    background: var(--panel-2);
  }
  .results {
    container-type: inline-size;
  }
  .rfoot > * {
    flex: none;
    white-space: nowrap;
  }
  .rfoot > .grow {
    flex: 1;
  }
  @container (max-width: 900px) {
    .rfoot .lb {
      display: none;
    }
  }
  .rfoot b {
    font-variant-numeric: tabular-nums;
  }
  .grow {
    flex: 1;
  }
</style>
