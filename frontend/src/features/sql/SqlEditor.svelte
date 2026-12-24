<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { onMount, onDestroy } from 'svelte';
  import { EditorState, Compartment, StateEffect, StateField, Prec, RangeSetBuilder } from '@codemirror/state';
  import { EditorView, keymap, lineNumbers, highlightActiveLineGutter, drawSelection, Decoration, ViewPlugin, placeholder, hoverTooltip, type DecorationSet, type ViewUpdate } from '@codemirror/view';
  import { defaultKeymap, history, historyKeymap, indentWithTab, toggleComment } from '@codemirror/commands';
  import { sql, PostgreSQL, MySQL, SQLite, MSSQL, PLSQL, StandardSQL, SQLDialect } from '@codemirror/lang-sql';
  import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap, snippetCompletion, type CompletionContext } from '@codemirror/autocomplete';
  import { searchKeymap, highlightSelectionMatches } from '@codemirror/search';
  import { syntaxHighlighting, HighlightStyle, bracketMatching, indentOnInput, codeFolding, foldGutter, foldKeymap, foldService } from '@codemirror/language';
  import { tags as t } from '@lezer/highlight';
  import { catalog } from '../../state/catalog.svelte';
  import { prefs } from '../../state/prefs.svelte';
  import { extensions } from '../../state/extensions.svelte';
  import { keysOf } from '../../lib/shortcuts';
  import { rpc, isDemo } from '../../api';
  import { blankCommands, commands } from '../../lib/script';
  import { joinSpot, type JoinHint } from '../../lib/sql/joins';
  import type { Dialect, Statement } from '../../api/types';

  let {
    value,
    dialect,
    completion = {},
    joined = null,
    hints = null,
    onDropTable = undefined,
    defaultSchema = undefined,
    error = null,
    onChange,
    onRun,
    onCommand,
    onDefinition,
  }: {
    value: string;
    dialect: Dialect;
    completion?: Record<string, string[]>;
    /** The tables of databases joined together, by how they are written: `alias.table`. */
    joined?: { name: string; where: string; table: string; columns: string[]; short: boolean }[] | null;
    /** Conditions for the JOIN being written. */
    hints?: ((sql: string) => Promise<JoinHint[]>) | null;
    /** The text for the table dropped here; null when it doesn't fit. */
    onDropTable?: () => string | null;
    defaultSchema?: string;
    error?: { from: number; to: number } | null;
    onChange: (v: string) => void;
    onRun: (mode: 'current' | 'all' | 'selection', cursor: number, selection?: { from: number; to: number; text: string }) => void;
    /** Ctrl+click or F12 on a name: its parts, `schema.table`. */
    onDefinition?: (names: string[]) => void;
    /** Shortcuts handled by the tab. */
    onCommand?: (c: 'save' | 'open' | 'format' | 'explain' | 'outline') => void;
  } = $props();

  // Code templates, offered with the table and column names.
  const SNIPPETS = [
    ['sel', tr('SELECT com filtro', 'SELECT with a filter'), tr('SELECT ${*}\nFROM ${tabela}\nWHERE ${condição};', "SELECT ${*}\nFROM ${table}\nWHERE ${condition};")],
    ['cnt', tr('contar linhas', 'count rows'), tr('SELECT count(*) FROM ${tabela};', 'SELECT count(*) FROM ${table};')],
    ['grp', tr('agrupar e contar', 'group and count'), tr('SELECT ${coluna}, count(*) AS n\nFROM ${tabela}\nGROUP BY ${coluna}\nORDER BY n DESC;', 'SELECT ${column}, count(*) AS n\nFROM ${table}\nGROUP BY ${column}\nORDER BY n DESC;')],
    ['dup', tr('achar duplicados', 'find duplicates'), tr('SELECT ${coluna}, count(*) AS n\nFROM ${tabela}\nGROUP BY ${coluna}\nHAVING count(*) > 1;', 'SELECT ${column}, count(*) AS n\nFROM ${table}\nGROUP BY ${column}\nHAVING count(*) > 1;')],
    ['join', tr('juntar duas tabelas', 'join two tables'), tr('SELECT *\nFROM ${tabela_a} a\nJOIN ${tabela_b} b ON b.${id} = a.${chave};', 'SELECT *\nFROM ${table_a} a\nJOIN ${table_b} b ON b.${id} = a.${key};')],
    ['ins', tr('inserir uma linha', 'insert a row'), tr('INSERT INTO ${tabela} (${colunas})\nVALUES (${valores});', 'INSERT INTO ${table} (${columns})\nVALUES (${values});')],
    ['upd', tr('atualizar com filtro', 'update with a filter'), tr('UPDATE ${tabela}\nSET ${coluna} = ${valor}\nWHERE ${condição};', "UPDATE ${table}\nSET ${column} = ${value}\nWHERE ${condition};")],
    ['del', tr('excluir com filtro', 'delete with a filter'), tr('DELETE FROM ${tabela}\nWHERE ${condição};', "DELETE FROM ${table}\nWHERE ${condition};")],
    ['cte', tr('consulta com WITH', 'query with WITH'), tr('WITH ${nome} AS (\n  ${consulta}\n)\nSELECT * FROM ${nome};', 'WITH ${name} AS (\n  ${query}\n)\nSELECT * FROM ${name};')],
    ['ctab', tr('criar tabela', 'create table'), tr('CREATE TABLE ${nome} (\n  id ${bigint} PRIMARY KEY,\n  ${coluna} ${text} NOT NULL\n);', 'CREATE TABLE ${name} (\n  id ${bigint} PRIMARY KEY,\n  ${column} ${text} NOT NULL\n);')],
  ].map(([label, detail, body]) => snippetCompletion(body, { label, detail, type: 'text', boost: -1 }));

  function snippetSource(ctx: CompletionContext) {
    const w = ctx.matchBefore(/\w+/);
    if (!w || (w.from === w.to && !ctx.explicit)) return null;
    // Only at the start of a statement, where a template makes sense.
    const before = ctx.state.sliceDoc(Math.max(0, w.from - 200), w.from);
    if (!/(^|;)\s*$/.test(before)) return null;
    return { from: w.from, options: [...SNIPPETS, ...extensions.snippets.map((s) => snippetCompletion(s.body, { label: s.prefix, detail: s.label, type: 'text', boost: -1 }))], validFor: /^\w*$/ };
  }

  /** After FROM and JOIN, a table of any of the joined databases, without knowing which one it is in. */
  function joinedSource(ctx: CompletionContext) {
    if (!joined?.length) return null;
    const w = ctx.matchBefore(/\b(?:from|join|into|update)\s+(\w*)$/i);
    if (!w) return null;
    const typed = /\w*$/.exec(w.text)![0];
    return { from: ctx.pos - typed.length, options: joined.filter((t) => t.short).map((t) => ({ label: t.table, displayLabel: t.name, detail: t.where, type: 'class', apply: t.name, boost: 2 })), validFor: /^\w*$/ };
  }
  async function hintSource(ctx: CompletionContext) {
    const spot = hints && joinSpot(ctx.state.sliceDoc(Math.max(0, ctx.pos - 20000), ctx.pos));
    if (!hints || !spot) return null;
    const list = await hints(spot.sql);
    if (!list.length || ctx.aborted) return null;
    return {
      from: ctx.pos - spot.typed.length,
      options: list.map((h, i) => ({ label: spot.on ? h.text : `ON ${h.text}`, detail: h.sure ? tr('chave do banco', 'key of the database') : tr('pelo nome da coluna', 'by the column name'), type: 'property', boost: 99 - i })),
      validFor: /^[\w.]*$/,
    };
  }

  let host: HTMLDivElement;
  let view: EditorView | null = null;
  const lang = new Compartment();

  // ---- current statement band
  const setStatements = StateEffect.define<Statement[]>();
  const statementsField = StateField.define<Statement[]>({
    create: () => [],
    update(v, tr) {
      for (const e of tr.effects) if (e.is(setStatements)) return e.value;
      if (!tr.docChanged) return v;
      return v.map((s) => ({ ...s, start: tr.changes.mapPos(s.start, -1), end: tr.changes.mapPos(s.end, 1) }));
    },
  });

  function currentStatement(state: EditorState): Statement | null {
    const list = state.field(statementsField);
    const pos = state.selection.main.head;
    return list.find((s) => pos >= s.start && pos <= s.end) ?? [...list].reverse().find((s) => s.start <= pos) ?? list[0] ?? null;
  }

  const band = ViewPlugin.fromClass(
    class {
      decorations: DecorationSet;
      constructor(v: EditorView) {
        this.decorations = this.build(v);
      }
      update(u: ViewUpdate) {
        if (u.docChanged || u.selectionSet || u.viewportChanged || u.transactions.some((tr) => tr.effects.some((e) => e.is(setStatements)))) this.decorations = this.build(u.view);
      }
      build(v: EditorView) {
        const b = new RangeSetBuilder<Decoration>();
        const s = currentStatement(v.state);
        const docLen = v.state.doc.length;
        if (!s || s.start > docLen) return b.finish();
        const first = v.state.doc.lineAt(Math.min(s.start, docLen)).number;
        const last = v.state.doc.lineAt(Math.min(s.end, docLen)).number;
        if (last - first > 400) return b.finish();
        for (let n = first; n <= last; n++) {
          const line = v.state.doc.line(n);
          const cls = 'cm-stmt' + (n === first ? ' cm-stmt-first' : '') + (n === last ? ' cm-stmt-last' : '');
          b.add(line.from, line.from, Decoration.line({ class: cls }));
        }
        return b.finish();
      }
    },
    { decorations: (p) => p.decorations },
  );

  // ---- lines read by Sonda: @set, @include, @export
  const COMMANDS = [
    ['@set', tr('dá valor a uma variável', 'gives a variable a value'), '@set ${nome} = ${valor}'],
    ['@unset', tr('esquece uma variável', 'forgets a variable'), '@unset ${nome}'],
    ['@include', tr('roda outro script aqui', 'runs another script here'), '@include ${outro.sql}'],
    ['@export', tr('salva a próxima consulta num arquivo', 'saves the next query to a file'), '@export ${arquivo.csv}'],
    ['@echo', tr('escreve na saída', 'writes to the output'), '@echo ${texto}'],
    ['@ai', tr('a IA escreve a consulta', 'the AI writes the query'), '@ai ${pedido}'],
  ].map(([label, detail, body]) => snippetCompletion(body, { label, detail, type: 'keyword' }));
  function commandSource(ctx: CompletionContext) {
    const w = ctx.matchBefore(/^[ \t]*@\w*/);
    return w ? { from: w.from + w.text.indexOf('@'), options: COMMANDS, validFor: /^@\w*$/ } : null;
  }
  const commandLines = StateField.define<DecorationSet>({
    create: (state) => markCommands(state),
    update: (deco, tr) => (tr.docChanged ? markCommands(tr.state) : deco),
    provide: (f) => EditorView.decorations.from(f),
  });
  function markCommands(state: EditorState): DecorationSet {
    const word = Decoration.mark({ class: 'cm-command' });
    return Decoration.set(commands(state.doc.toString(), dialect).map((c) => word.range(c.from, c.from + c.name.length + 1)));
  }

  // ---- what a name is: hover shows the columns, Ctrl+click and F12 open it
  const NAME = /(?:"(?:[^"]|"")+"|`[^`]+`|\[[^\]]+\]|[\p{L}_][\p{L}\p{N}_$#]*)(?:\s*\.\s*(?:"(?:[^"]|"")+"|`[^`]+`|\[[^\]]+\]|[\p{L}_][\p{L}\p{N}_$#]*))*/gu;
  function nameAt(state: EditorState, pos: number): { from: number; to: number; names: string[] } | null {
    const line = state.doc.lineAt(pos);
    for (const m of line.text.matchAll(NAME)) {
      const from = line.from + m.index;
      if (pos < from || pos > from + m[0].length) continue;
      const names = [...m[0].matchAll(/"((?:[^"]|"")+)"|`([^`]+)`|\[([^\]]+)\]|[^.\s]+/g)].map((x) => x[1]?.replace(/""/g, '"') ?? x[2] ?? x[3] ?? x[0]);
      return { from, to: from + m[0].length, names };
    }
    return null;
  }
  const hover = hoverTooltip((v, pos) => {
    const n = nameAt(v.state, pos);
    if (!n) return null;
    const wanted = n.names[n.names.length - 1].toLowerCase();
    const other = joined?.find((t) => t.table.toLowerCase() === wanted && (n.names.length < 2 || t.name.replace(/"/g, '').toLowerCase() === n.names.join('.').toLowerCase()));
    const table = other?.name ?? (joined ? undefined : Object.keys(completion).find((k) => k.toLowerCase() === wanted));
    if (!table) return null;
    return {
      pos: n.from,
      end: n.to,
      above: true,
      create: () => {
        const dom = document.createElement('div');
        dom.className = 'cm-table-tip';
        const title = document.createElement('b');
        title.textContent = table;
        const cols = document.createElement('div');
        const list = other?.columns ?? completion[table];
        cols.textContent = list.slice(0, 40).join(', ') + (list.length > 40 ? ` … +${list.length - 40}` : '');
        const how = document.createElement('small');
        how.textContent = tr('Ctrl+clique abre', 'Ctrl+click opens it');
        dom.append(title, cols, how);
        return { dom };
      },
    };
  });
  function define(pos: number) {
    const n = view && nameAt(view.state, pos);
    if (n) onDefinition?.(n.names);
    return !!n;
  }
  // A statement of several lines folds down to its first one.
  const folds = foldService.of((state, from, to) => {
    const s = state.field(statementsField, false)?.find((x) => x.start >= from && x.start <= to);
    const end = s && Math.min(s.end, state.doc.length);
    return s && end! > to ? { from: to, to: end! } : null;
  });

  // ---- error underline
  const setError = StateEffect.define<{ from: number; to: number } | null>();
  const errorField = StateField.define<DecorationSet>({
    create: () => Decoration.none,
    update(deco, tr) {
      for (const e of tr.effects)
        if (e.is(setError)) {
          if (!e.value) return Decoration.none;
          const len = tr.state.doc.length;
          const from = Math.min(e.value.from, len);
          const to = Math.min(Math.max(e.value.to, from + 1), len);
          return from < to ? Decoration.set([Decoration.mark({ class: 'cm-sql-error' }).range(from, to)]) : Decoration.none;
        }
      return tr.docChanged ? Decoration.none : deco;
    },
    provide: (f) => EditorView.decorations.from(f),
  });

  // ---- splitting (debounced, done by the backend so it matches execution)
  let splitTimer: ReturnType<typeof setTimeout> | undefined;
  let splitSeq = 0;
  function scheduleSplit() {
    clearTimeout(splitTimer);
    splitTimer = setTimeout(async () => {
      if (!view) return;
      const text = view.state.doc.toString();
      const my = ++splitSeq;
      try {
        const list = await rpc('split', { sql: blankCommands(text, dialect), dialect });
        if (my === splitSeq && view && view.state.doc.toString() === text) view.dispatch({ effects: setStatements.of(list) });
      } catch {
        /* keep previous */
      }
    }, isDemo ? 60 : 120);
  }

  function run(mode: 'current' | 'all') {
    if (!view) return true;
    const sel = view.state.selection.main;
    if (mode === 'current' && !sel.empty) {
      onRun('selection', sel.head, { from: sel.from, to: sel.to, text: view.state.sliceDoc(sel.from, sel.to) });
    } else onRun(mode, sel.head);
    return true;
  }

  /** The selection, or else the statement under the cursor. */
  export function current(): { text: string; from: number; to: number } | null {
    if (!view) return null;
    const sel = view.state.selection.main;
    if (!sel.empty) return { text: view.state.sliceDoc(sel.from, sel.to), from: sel.from, to: sel.to };
    const s = currentStatement(view.state);
    if (!s) return null;
    return { text: view.state.sliceDoc(s.start, s.end), from: s.start, to: s.end };
  }

  /** Replaces a range as one undoable change. */
  export function replace(from: number, to: number, text: string) {
    if (!view) return;
    view.dispatch({ changes: { from, to, insert: text }, selection: { anchor: from + text.length } });
    view.focus();
  }

  /** The statements of the script, for the list that goes to each one. */
  export function outline(): { line: number; at: number; text: string }[] {
    const v = view;
    if (!v) return [];
    return v.state.field(statementsField).map((s) => ({ line: v.state.doc.lineAt(Math.min(s.start, v.state.doc.length)).number, at: s.start, text: s.text.replace(/--[^\n]*|\/\*[\s\S]*?\*\//g, ' ').replace(/\s+/g, ' ').trim() }));
  }
  export function goTo(at: number) {
    if (!view) return;
    view.dispatch({ selection: { anchor: Math.min(at, view.state.doc.length) }, effects: EditorView.scrollIntoView(Math.min(at, view.state.doc.length), { y: 'start', yMargin: 40 }) });
    view.focus();
  }

  export function runCurrent() {
    run('current');
  }
  export function runAll() {
    run('all');
  }
  export function focus() {
    view?.focus();
  }
  export function insert(text: string) {
    if (!view) return;
    const sel = view.state.selection.main;
    view.dispatch({ changes: { from: sel.from, to: sel.to, insert: text }, selection: { anchor: sel.from + text.length } });
    view.focus();
  }

  const highlight = HighlightStyle.define([
    { tag: t.keyword, color: 'var(--cm-kw)', fontWeight: '500' },
    { tag: [t.string, t.special(t.string)], color: 'var(--cm-str)' },
    { tag: [t.number, t.bool, t.null], color: 'var(--cm-num)' },
    { tag: [t.lineComment, t.blockComment], color: 'var(--cm-comment)', fontStyle: 'italic' },
    { tag: [t.typeName, t.standard(t.name)], color: 'var(--cm-type)' },
    { tag: [t.operator, t.punctuation], color: 'var(--cm-punct)' },
    { tag: t.special(t.name), color: 'var(--cm-var)' },
    { tag: t.quote, color: 'var(--cm-ident)' },
  ]);

  const theme = EditorView.theme({
    '&': { height: '100%', fontSize: 'var(--editor-font, 13.5px)', backgroundColor: 'var(--panel)' },
    '.cm-scroller': { fontFamily: 'var(--mono)', lineHeight: '1.65' },
    '.cm-content': { caretColor: 'var(--teal)', padding: '10px 0' },
    '.cm-cursor': { borderLeftColor: 'var(--teal)', borderLeftWidth: '2px' },
    '.cm-gutters': { backgroundColor: 'var(--panel)', color: 'var(--faint)', border: 'none', paddingLeft: '6px' },
    '.cm-activeLineGutter': { backgroundColor: 'transparent', color: 'var(--ink)' },
    '.cm-line': { paddingLeft: '14px' },
    '.cm-stmt': { backgroundColor: 'var(--cm-stmt-bg)', boxShadow: 'inset 3px 0 0 var(--cm-stmt-edge)' },
    '.cm-command, .cm-command *': { color: 'var(--accent) !important', fontWeight: '600' },
    '.cm-sql-error': { textDecoration: 'underline wavy var(--red)', textUnderlineOffset: '3px', backgroundColor: 'color-mix(in srgb, var(--red) 14%, transparent)' },
    '&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection': { backgroundColor: 'var(--cm-selection) !important' },
    '.cm-selectionMatch': { backgroundColor: 'var(--accent-soft)' },
    '.cm-matchingBracket': { backgroundColor: 'var(--accent-soft)', outline: '1px solid var(--accent)' },
    '.cm-tooltip': { border: '1px solid var(--line)', backgroundColor: 'var(--panel-2)', borderRadius: '8px', boxShadow: 'var(--shadow)', overflow: 'hidden' },
    '.cm-tooltip-autocomplete > ul': { fontFamily: 'var(--mono)', fontSize: '12.5px', maxHeight: '260px' },
    '.cm-tooltip-autocomplete > ul > li': { padding: '3px 10px !important' },
    '.cm-tooltip-autocomplete > ul > li[aria-selected]': { backgroundColor: 'var(--accent)', color: 'var(--accent-ink)' },
    '.cm-tooltip-autocomplete > ul > li[aria-selected] .cm-completionDetail': { color: 'inherit', opacity: '0.85' },
    '.cm-completionDetail': { color: 'var(--muted)', fontStyle: 'normal', marginLeft: '8px' },
    '.cm-foldGutter .cm-gutterElement': { color: 'var(--faint)', cursor: 'pointer', width: '14px', textAlign: 'center' },
    '.cm-foldPlaceholder': { backgroundColor: 'var(--accent-soft)', border: 'none', color: 'var(--muted)', padding: '0 6px' },
    '.cm-table-tip': { maxWidth: '420px', padding: '9px 12px', font: '12.5px/1.5 var(--mono)', color: 'var(--ink-2)' },
    '.cm-table-tip b': { display: 'block', color: 'var(--ink)' },
    '.cm-table-tip small': { color: 'var(--muted)', fontFamily: 'var(--font)' },
    '.cm-placeholder': { color: 'var(--faint)' },
    '.cm-panels': { backgroundColor: 'var(--panel-2)', color: 'var(--ink)', borderColor: 'var(--line)' },
    '.cm-panel input, .cm-panel button': { fontFamily: 'var(--font)' },
  });

  // ClickHouse: backtick and double-quote names with backslash escapes, `#` comments.
  const ClickHouse = SQLDialect.define({
    keywords:
      'select from where prewhere group by having order limit offset settings format with as and or not in is null like ilike ' +
      'between case when then else end distinct union all except intersect join inner left right full cross outer any asof array ' +
      'semi anti global on using insert into values create table database view materialized dictionary function if exists ' +
      'engine partition primary key ttl alter drop truncate rename exchange optimize final deduplicate show describe explain ' +
      'use set system kill query sample by interval to source layout lifetime index granularity type comment codec default alias ' +
      'ephemeral modify column add delete update attach detach cluster populate refresh window qualify fill step nulls first last asc desc',
    types:
      'uint8 uint16 uint32 uint64 uint128 uint256 int8 int16 int32 int64 int128 int256 float32 float64 bfloat16 decimal decimal32 ' +
      'decimal64 decimal128 decimal256 bool boolean string fixedstring uuid date date32 datetime datetime64 enum8 enum16 array ' +
      'tuple map nested nullable lowcardinality ipv4 ipv6 json object dynamic variant point ring polygon multipolygon',
    builtin: 'count sum avg min max uniq uniqexact quantile tostring todate todatetime now today argmax argmin grouparray if multiif',
    identifierQuotes: '`"',
    backslashEscapes: true,
    hashComments: true,
    unquotedBitLiterals: false,
  });

  // Hive, Spark, BigQuery and others with names between backticks.
  const Hive = SQLDialect.define({ ...StandardSQL.spec, identifierQuotes: '`', doubleQuotedStrings: true });

  function langExt() {
    const d = { mysql: MySQL, sqlite: SQLite, clickhouse: ClickHouse, postgres: PostgreSQL, oracle: PLSQL, sqlserver: MSSQL, ansi: StandardSQL, hive: Hive }[dialect];
    if (joined) {
      const plain = (s: string) => s.replace(/\./g, '\\.');
      const schema: Record<string, any> = {};
      for (const t of joined) {
        let at = schema;
        for (const p of t.name.split('.').slice(0, -1).map((x) => plain(x.replace(/^"|"$/g, '')))) at = at[p] ??= {};
        at[plain(t.table)] = t.columns;
      }
      return sql({ dialect: d, schema, upperCaseKeywords: true });
    }
    return sql({ dialect: d, schema: completion, defaultSchema, upperCaseKeywords: true });
  }

  const keys = new Compartment();
  function editorKeys() {
    const does: Record<string, (v: EditorView) => boolean> = {
      run: () => run('current'),
      run_script: () => run('all'),
      comment: toggleComment,
      definition: (v) => define(v.state.selection.main.head),
      ...Object.fromEntries((['outline', 'save', 'open', 'format', 'explain'] as const).map((c) => [c, () => (onCommand?.(c), true)])),
    };
    const custom = prefs.settings.shortcuts;
    return keymap.of(Object.entries(does).flatMap(([id, f]) => (keysOf(id, custom) ? [{ key: keysOf(id, custom), run: f }] : [])));
  }
  $effect(() => {
    void prefs.settings.shortcuts;
    view?.dispatch({ effects: keys.reconfigure(Prec.highest(editorKeys())) });
  });

  onMount(() => {
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: value,
        extensions: [
          keys.of(Prec.highest(editorKeys())),
          lineNumbers(),
          highlightActiveLineGutter(),
          history(),
          drawSelection(),
          indentOnInput(),
          bracketMatching(),
          closeBrackets(),
          autocompletion({ activateOnTyping: true, icons: false }),
          highlightSelectionMatches(),
          syntaxHighlighting(highlight),
          lang.of(langExt()),
          EditorState.languageData.of(() => [{ autocomplete: snippetSource }, { autocomplete: joinedSource }, { autocomplete: hintSource }, { autocomplete: commandSource }]),
          commandLines,
          statementsField,
          band,
          folds,
          codeFolding({ placeholderText: '…' }),
          foldGutter({ openText: '⌄', closedText: '›' }),
          hover,
          EditorView.domEventHandlers({
            dragover: (e) => {
              if (!catalog.draggedTable) return false;
              e.preventDefault();
              return true;
            },
            drop: (e, v) => {
              if (!catalog.draggedTable) return false;
              e.preventDefault();
              const text = onDropTable?.();
              catalog.draggedTable = null;
              if (!text) return true;
              const at = v.posAtCoords({ x: e.clientX, y: e.clientY }) ?? v.state.doc.length;
              const before = v.state.sliceDoc(Math.max(0, at - 1), at);
              const after = v.state.sliceDoc(at, at + 1);
              const insert = (before && !/[\s(,.]/.test(before) ? ' ' : '') + text + (after && !/[\s),;.]/.test(after) ? ' ' : '');
              v.dispatch({ changes: { from: at, insert }, selection: { anchor: at + insert.length }, userEvent: 'input.drop' });
              v.focus();
              return true;
            },
            mousedown: (e, v) => {
              if (!(e.ctrlKey || e.metaKey) || e.button !== 0) return false;
              const pos = v.posAtCoords({ x: e.clientX, y: e.clientY });
              if (pos === null || !define(pos)) return false;
              e.preventDefault();
              return true;
            },
          }),
          errorField,
          placeholder(prefs.keys('run') ? tr(`Escreva SQL aqui. ${prefs.keys('run')} executa o comando sob o cursor.`, `Write SQL here. ${prefs.keys('run')} runs the command under the cursor.`) : tr('Escreva SQL aqui.', 'Write SQL here.')),
          keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...foldKeymap, ...historyKeymap, ...completionKeymap, indentWithTab]),
          EditorView.updateListener.of((u) => {
            if (u.docChanged) {
              onChange(u.state.doc.toString());
              scheduleSplit();
            }
          }),
          theme,
        ],
      }),
    });
    scheduleSplit();
  });

  onDestroy(() => {
    clearTimeout(splitTimer);
    view?.destroy();
  });

  // Keep the editor in sync when the text is replaced from outside.
  $effect(() => {
    const v = value;
    if (view && v !== view.state.doc.toString()) {
      view.dispatch({ changes: { from: 0, to: view.state.doc.length, insert: v } });
    }
  });

  $effect(() => {
    void completion;
    void joined;
    void dialect;
    void defaultSchema;
    view?.dispatch({ effects: lang.reconfigure(langExt()) });
  });

  $effect(() => {
    const e = error;
    view?.dispatch({ effects: setError.of(e) });
  });
</script>

<div class="editor" bind:this={host}></div>

<style>
  .editor {
    height: 100%;
    overflow: hidden;
  }
</style>
