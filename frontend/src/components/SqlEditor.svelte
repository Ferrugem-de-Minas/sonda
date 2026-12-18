<script lang="ts">
  import { onMount, onDestroy } from 'svelte';
  import { EditorState, Compartment, StateEffect, StateField, Prec, RangeSetBuilder } from '@codemirror/state';
  import { EditorView, keymap, lineNumbers, highlightActiveLineGutter, drawSelection, Decoration, ViewPlugin, placeholder, type DecorationSet, type ViewUpdate } from '@codemirror/view';
  import { defaultKeymap, history, historyKeymap, indentWithTab, toggleComment } from '@codemirror/commands';
  import { sql, PostgreSQL, MySQL, SQLite, SQLDialect } from '@codemirror/lang-sql';
  import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap } from '@codemirror/autocomplete';
  import { searchKeymap, highlightSelectionMatches } from '@codemirror/search';
  import { syntaxHighlighting, HighlightStyle, bracketMatching, indentOnInput } from '@codemirror/language';
  import { tags as t } from '@lezer/highlight';
  import { rpc, isDemo } from '../lib/api';
  import type { Dialect, Statement } from '../lib/types';

  let {
    value,
    dialect,
    completion = {},
    defaultSchema = undefined,
    error = null,
    onChange,
    onRun,
  }: {
    value: string;
    dialect: Dialect;
    completion?: Record<string, string[]>;
    defaultSchema?: string;
    error?: { from: number; to: number } | null;
    onChange: (v: string) => void;
    onRun: (mode: 'current' | 'all' | 'selection', cursor: number, selection?: { from: number; to: number; text: string }) => void;
  } = $props();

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
        const list = await rpc<Statement[]>('split', { sql: text, dialect });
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
    '&': { height: '100%', fontSize: '13.5px', backgroundColor: 'var(--panel)' },
    '.cm-scroller': { fontFamily: 'var(--mono)', lineHeight: '1.65' },
    '.cm-content': { caretColor: 'var(--teal)', padding: '10px 0' },
    '.cm-cursor': { borderLeftColor: 'var(--teal)', borderLeftWidth: '2px' },
    '.cm-gutters': { backgroundColor: 'var(--panel)', color: 'var(--faint)', border: 'none', paddingLeft: '6px' },
    '.cm-activeLineGutter': { backgroundColor: 'transparent', color: 'var(--ink)' },
    '.cm-line': { paddingLeft: '14px' },
    '.cm-stmt': { backgroundColor: 'var(--cm-stmt-bg)', boxShadow: 'inset 3px 0 0 var(--cm-stmt-edge)' },
    '.cm-sql-error': { textDecoration: 'underline wavy var(--red)', textUnderlineOffset: '3px', backgroundColor: 'color-mix(in srgb, var(--red) 14%, transparent)' },
    '&.cm-focused .cm-selectionBackground, .cm-selectionBackground, ::selection': { backgroundColor: 'var(--cm-selection) !important' },
    '.cm-selectionMatch': { backgroundColor: 'var(--accent-soft)' },
    '.cm-matchingBracket': { backgroundColor: 'var(--accent-soft)', outline: '1px solid var(--accent)' },
    '.cm-tooltip': { border: '1px solid var(--line)', backgroundColor: 'var(--panel-2)', borderRadius: '8px', boxShadow: 'var(--shadow)', overflow: 'hidden' },
    '.cm-tooltip-autocomplete > ul': { fontFamily: 'var(--mono)', fontSize: '12.5px', maxHeight: '260px' },
    '.cm-tooltip-autocomplete > ul > li': { padding: '3px 10px !important' },
    '.cm-tooltip-autocomplete > ul > li[aria-selected]': { backgroundColor: 'var(--accent)', color: 'var(--accent-ink)' },
    '.cm-completionDetail': { color: 'var(--muted)', fontStyle: 'normal', marginLeft: '8px' },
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

  function langExt() {
    const d = dialect === 'mysql' ? MySQL : dialect === 'sqlite' ? SQLite : dialect === 'clickhouse' ? ClickHouse : PostgreSQL;
    return sql({ dialect: d, schema: completion, defaultSchema, upperCaseKeywords: true });
  }

  onMount(() => {
    view = new EditorView({
      parent: host,
      state: EditorState.create({
        doc: value,
        extensions: [
          Prec.highest(
            keymap.of([
              { key: 'Mod-Enter', run: () => run('current') },
              { key: 'Mod-Shift-Enter', run: () => run('all') },
              { key: 'Alt-x', run: () => run('all') },
              { key: 'Mod-/', run: toggleComment },
            ]),
          ),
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
          statementsField,
          band,
          errorField,
          placeholder('Escreva SQL aqui. Ctrl+Enter executa o comando sob o cursor.'),
          keymap.of([...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...completionKeymap, indentWithTab]),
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
    --cm-kw: #8f9cff;
    --cm-str: #f7e463;
    --cm-num: #ff9b7d;
    --cm-comment: #6b77a6;
    --cm-type: #4fc1c6;
    --cm-punct: #9aa3c9;
    --cm-var: #e7a6ff;
    --cm-ident: #e7ebf8;
    --cm-stmt-bg: rgba(98, 115, 242, 0.07);
    --cm-stmt-edge: rgba(98, 115, 242, 0.75);
    --cm-selection: rgba(98, 115, 242, 0.35);
  }
  :global([data-theme='light']) .editor {
    --cm-kw: #3b4fd8;
    --cm-str: #8a6d00;
    --cm-num: #c2410c;
    --cm-comment: #8e97bb;
    --cm-type: #13797e;
    --cm-punct: #5b6590;
    --cm-var: #9b2bbf;
    --cm-ident: #0b1433;
    --cm-stmt-bg: rgba(59, 79, 216, 0.05);
    --cm-stmt-edge: rgba(59, 79, 216, 0.6);
    --cm-selection: rgba(59, 79, 216, 0.2);
  }
</style>
