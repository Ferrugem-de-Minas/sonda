<script lang="ts">
  import { traits } from '../../lib/traits';
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { library } from '../../state/library.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import { runner } from '../../state/runner.svelte';
  import type { ShownResult, SqlTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import type { ResultSet } from '../../api/types';
  import { extensions } from '../../state/extensions.svelte';
  import { canAnalyze } from '../../lib/dialects.svelte';
  import { droppedName } from '../connections/together';
  import SqlEditor from './SqlEditor.svelte';
  import ContextMenu, { type MenuItem } from '../../components/ContextMenu.svelte';
  import { beautify } from './beautify';
  import HistoryPanel from './HistoryPanel.svelte';
  import { SqlNames } from './names.svelte';
  import ResultPane from './ResultPane.svelte';
  import SqlToolbar from './SqlToolbar.svelte';

  let { tab }: { tab: SqlTab } = $props();

  let editor: SqlEditor | undefined = $state();
  let split = $state(0.46);
  let box: HTMLDivElement | undefined = $state();
  let showHistory = $state(false);
  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);

  const conn = $derived(connections.get(tab.connId));
  const dialect = $derived(conn?.driver ?? 'postgres');
  const schemaName = $derived(runner.sqlSchema(tab));
  const rs = $derived<ShownResult | undefined>(tab.results[tab.activeResult]);

  const names = new SqlNames(() => tab);

  function dropTable() {
    const r = catalog.draggedTable && droppedName(catalog.draggedTable, tab.connId, schemaName);
    if (!r) return null;
    if ('text' in r) return r.text;
    if (r.problem) ui.notify(r.problem, 'info');
    return null;
  }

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
      ui.notify(tr('Escreva depois de @ai o que a consulta deve fazer.', 'After @ai, write what the query should do.'), 'info');
      return;
    }
    if (tab.aiWorking) return;
    tab.aiWorking = true;
    try {
      const { sql, message } = await assistant.sql(tab.connId, r.request, schemaName ?? null);
      if (!sql) {
        ui.notify(message ?? tr('A IA não devolveu SQL.', "The AI didn't return SQL."), 'error');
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
    assistant.about(tab.connId, sql, sql ? '' : '');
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



  function below(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    return { x: r.left, y: r.bottom + 4 };
  }

  async function format() {
    const cur = editor?.current();
    const whole = !cur || cur.from === cur.to || cur.text === tab.sql;
    const sel = editor && cur && !whole ? cur : null;
    const text = sel ? sel.text : tab.sql;
    if (!text.trim()) return;
    try {
      const out = await beautify(text, dialect);
      if (sel) editor?.replace(sel.from, sel.to, out);
      else editor?.replace(0, tab.sql.length, out + (tab.sql.endsWith('\n') ? '\n' : ''));
    } catch (e) {
      ui.notify(tr(`Não consegui formatar: ${String((e as Error).message ?? e).split('\n')[0]}`, `Couldn't format: ${String((e as Error).message ?? e).split('\n')[0]}`), 'error');
    }
  }

  function explain(analyze = false) {
    const cur = editor?.current();
    if (!cur || !cur.text.trim()) {
      ui.notify(tr('Coloque o cursor num comando para ver o plano.', 'Place the cursor on a command to see its plan.'), 'info');
      return;
    }
    const isRead = /^\s*(\(|select|with|values|table|show)\b/i.test(cur.text.replace(/^(\s|--[^\n]*\n|\/\*[\s\S]*?\*\/)*/, ''));
    if (analyze && traits(dialect).measuringWrites && !isRead) {
      ui.confirm({
        title: tr('O plano com execução roda o comando', 'The plan with execution runs the command'),
        body: tr('EXPLAIN ANALYZE executa o comando de verdade para medir o tempo. Num comando que altera dados, as alterações acontecem.', 'EXPLAIN ANALYZE really runs the command to measure the time. For a command that changes data, the changes happen.'),
        sql: cur.text.trim(),
        buttons: [{ label: tr('Executar e medir', 'Run and measure'), tone: 'danger', action: () => runner.explain(tab, cur.text, true) }],
      });
      return;
    }
    void runner.explain(tab, cur.text, analyze);
  }

  function outline() {
    const list = editor?.outline() ?? [];
    if (!list.length || !box) return;
    const r = box.getBoundingClientRect();
    menu = { x: r.left + 60, y: r.top + 12, items: list.slice(0, 200).map((s) => ({ label: s.text.length > 70 ? s.text.slice(0, 69) + '…' : s.text, hint: String(s.line), action: () => editor?.goTo(s.at) })) };
  }

  function command(c: 'save' | 'open' | 'format' | 'explain' | 'outline') {
    if (c === 'save') void library.saveFile(tab);
    else if (c === 'open') void library.openFile(tab);
    else if (c === 'outline') outline();
    else if (c === 'format') void format();
    else explain();
  }

  function moreMenu(e: MouseEvent) {
    const items: (MenuItem | '-')[] = [
      { label: tr('Abrir arquivo .sql', 'Open .sql file'), icon: 'folder', hint: prefs.keys('open'), action: () => library.openFile(tab) },
      { label: tab.filePath ? tr('Salvar', 'Save') : tr('Salvar como arquivo', 'Save as file'), icon: 'save', hint: prefs.keys('save'), action: () => library.saveFile(tab) },
    ];
    if (tab.filePath) items.push({ label: tr('Salvar como…', 'Save as…'), action: () => library.saveFile(tab, true) });
    items.push('-', { label: tr('Ir para um comando…', 'Go to a statement…'), icon: 'script', hint: prefs.keys('outline'), action: () => setTimeout(outline) });
    items.push({ label: tr('Formatar SQL', 'Format SQL'), icon: 'wand', hint: prefs.keys('format'), action: format });
    items.push({ label: tr('Plano de execução', 'Execution plan'), icon: 'plan', hint: prefs.keys('explain'), action: () => explain() });
    if (canAnalyze(dialect)) items.push({ label: !traits(dialect).transactions ? tr('Plano do pipeline', 'Pipeline plan') : tr('Plano com execução real', 'Plan with actual execution'), icon: 'activity', action: () => explain(true) });
    const extra = extensions.menu('editor', tab.connId, () => ({ schema: schemaName, sql: editor?.current()?.text ?? tab.sql }));
    if (extra.length) items.push('-', ...extra);
    menu = { ...below(e), items };
  }

</script>

<section class="sqltab">
  <SqlToolbar {tab} {editor} bind:showHistory onExplain={() => explain()} onAsk={askAbout} onMore={moreMenu} />

  <div class="body" bind:this={box}>
    <div class="edit" style:height="{split * 100}%">
      <div class="editor-host">
        <SqlEditor
          bind:this={editor}
          value={tab.sql}
          {dialect}
          completion={names.tables}
          joined={names.joined}
          hints={names.hints}
          onDropTable={dropTable}
          defaultSchema={schemaName}
          error={errorRange(rs)}
          onChange={(v) => {
            if (v !== tab.sql) tab.dirty = true;
            tab.sql = v;
            library.scriptEdited(tab);
          }}
          onCommand={command}
          onDefinition={(names) => void workspace.openDefinition(tab.connId, schemaName ?? undefined, names)}
          onRun={(mode, cursor, sel) => {
            const ai = mode !== 'all' ? aiRequest() : null;
            if (ai) void aiWrite(ai);
            else void runner.run(tab, mode, cursor, sel);
          }}
        />
      </div>
      {#if showHistory}
        <HistoryPanel connId={tab.connId} onPick={(sql) => editor?.insert(sql)} />
      {/if}
    </div>

    <div class="splitter" role="separator" aria-orientation="horizontal" onpointerdown={startDrag}><span></span></div>

    <ResultPane {tab} advice={(sql) => names.advice(sql)} />
  </div>
</section>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />
{/if}

<style>
  @keyframes pip {
    70% {
      box-shadow: 0 0 0 6px transparent;
    }
  }
  .sqltab {
    display: flex;
    flex-direction: column;
    height: 100%;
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
</style>
