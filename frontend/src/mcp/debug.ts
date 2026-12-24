import { traits } from '../lib/traits';
import { rpc } from '../api';
import { tr } from '../lib/i18n';
import type { DebugState } from '../api/generated/DebugState';
import { find, hide, hideText, type Handler } from './bridge';
import { label, open, rowsText, writable } from './common';

/** The function being debugged from the terminal; one at a time. */
let current: string | null = null;

function running(): string {
  if (!current) throw new Error('no function is being debugged; use debug_function');
  return current;
}

function stateText(s: DebugState): string {
  if (s.finished) {
    current = null;
    return s.error ? `the function ended with an error: ${s.error}` : `the function ended.${s.columns.length ? `\n${rowsText(s.columns, s.rows)}` : ''}`;
  }
  const lines = s.source.split('\n');
  const around = lines.map((l, i) => `${i + 1 === s.line ? '→' : s.breakpoints.includes(i + 1) ? '●' : ' '} ${i + 1}  ${l}`).slice(Math.max(0, s.line - 8), s.line + 8);
  return hideText(
    [
      `stopped at line ${s.line} of ${s.stack[0]?.name ?? '?'}`,
      ...around,
      'variables:',
      ...s.variables.map((v) => `  ${v.name} ${v.dataType} = ${v.value == null ? 'NULL' : hide(v.value, v.name)}`),
      ...(s.stack.length > 1 ? ['called by:', ...s.stack.slice(1).map((f) => `  ${f.name} line ${f.line}`)] : []),
      ...(s.breakpoints.length ? [`breakpoints: ${s.breakpoints.join(', ')}`] : []),
    ].join('\n'),
  );
}

export const debug: Record<string, Handler> = {
  debug_function: async (a, call) => {
    if (current) throw new Error('another function is being debugged; use debug_stop first');
    const c = await open(a.connection, call);
    if (!traits(c.driver).debugger) throw new Error('the debugger only works in PostgreSQL');
    writable(c);
    const support = await rpc('debugSupport', { id: c.id });
    if (!support.ok) throw new Error(`this server can't debug: ${support.missing.join(' ')}`);
    const targets = await rpc('debugTargets', { id: c.id, schema: a.schema, name: a.name });
    const t = targets.length === 1 && !a.signature ? targets[0] : find(targets, a.signature ?? a.name, (x) => [x.signature, x.name], 'function');
    const inputs = t.args.filter((x) => x.mode !== 'out');
    const values: string[] = a.arguments ?? [];
    const signature = `${a.schema}.${t.signature}`;
    if (values.length !== inputs.length) throw new Error(`${signature} needs ${inputs.length} argument(s): ${inputs.map((x) => `${x.name || '?'} ${x.dataType}`).join(', ') || 'none'}`);
    await call.confirm(
      tr(`Depurar ${t.name}?`, `Debug ${t.name}?`),
      [label(c), signature, ...inputs.map((x, i) => `${x.name || i + 1} = ${values[i]}`), a.keep ? tr('A função roda de verdade, e o que ela gravar fica.', 'The function really runs, and what it writes stays.') : tr('A função roda de verdade, e o que ela gravar é desfeito no fim.', 'The function really runs, and what it writes is undone at the end.')],
      tr('Depurar', 'Debug'),
    );
    const s = await rpc('debugStart', { id: c.id, schema: a.schema, name: a.name, oid: t.oid, values, keep: !!a.keep });
    if (!s.finished) current = s.debugId;
    call.done(tr(`Depuração de ${signature}`, `Debugging of ${signature}`));
    return stateText(s);
  },

  debug_step: async (a) => stateText(await rpc('debugStep', { debugId: running(), step: a.step })),

  debug_breakpoint: async (a) => {
    const lines = await rpc('debugBreakpoint', { debugId: running(), line: a.line, on: a.on });
    return `breakpoints: ${lines.join(', ') || 'none'}`;
  },

  debug_set_variable: async (a) => stateText(await rpc('debugSetValue', { debugId: running(), name: a.name, value: a.value })),

  debug_stop: async () => {
    await rpc('debugStop', { debugId: running() });
    current = null;
    return 'stopped';
  },
};
