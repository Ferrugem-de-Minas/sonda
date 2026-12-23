/** The keyboard shortcuts of the app, and how they are written, read and changed. */
import { tr } from './i18n';

export interface Shortcut {
  id: string;
  label: string;
  /** Where it works. The same keys can be used in two places. */
  place: 'app' | 'editor' | 'debug';
  /** `Mod` is Ctrl, or Cmd on a Mac. */
  keys: string;
}

export const PLACES: Record<Shortcut['place'], string> = {
  app: tr('Em qualquer lugar', 'Anywhere'),
  editor: tr('No editor SQL', 'In the SQL editor'),
  debug: tr('No depurador', 'In the debugger'),
};

export const SHORTCUTS: Shortcut[] = [
  { id: 'palette', place: 'app', keys: 'Mod-k', label: tr('Ir para tabela, script ou ação', 'Go to a table, script or action') },
  { id: 'new_editor', place: 'app', keys: 'Mod-t', label: tr('Novo editor SQL', 'New SQL editor') },
  { id: 'close_tab', place: 'app', keys: 'Mod-w', label: tr('Fechar aba', 'Close tab') },
  { id: 'next_tab', place: 'app', keys: 'Ctrl-Tab', label: tr('Próxima aba', 'Next tab') },
  { id: 'previous_tab', place: 'app', keys: 'Ctrl-Shift-Tab', label: tr('Aba anterior', 'Previous tab') },
  { id: 'search', place: 'app', keys: 'Mod-Shift-f', label: tr('Buscar no banco', 'Search the database') },
  { id: 'history', place: 'app', keys: 'Mod-h', label: tr('Histórico de comandos', 'Command history') },
  { id: 'details', place: 'app', keys: 'Mod-Shift-d', label: tr('Detalhes da linha ou da tabela', 'Details of the row or table') },
  { id: 'assistant', place: 'app', keys: 'Mod-j', label: tr('Assistente', 'Assistant') },
  { id: 'settings', place: 'app', keys: 'Mod-,', label: tr('Aparência e preferências', 'Appearance and preferences') },
  { id: 'run', place: 'editor', keys: 'Mod-Enter', label: tr('Executar o comando sob o cursor', 'Run the command under the cursor') },
  { id: 'run_script', place: 'editor', keys: 'Mod-Shift-Enter', label: tr('Executar o script inteiro', 'Run the whole script') },
  { id: 'explain', place: 'editor', keys: 'Mod-e', label: tr('Plano de execução', 'Execution plan') },
  { id: 'format', place: 'editor', keys: 'Mod-Shift-f', label: tr('Formatar SQL', 'Format SQL') },
  { id: 'comment', place: 'editor', keys: 'Mod-/', label: tr('Comentar linhas', 'Comment lines') },
  { id: 'definition', place: 'editor', keys: 'F12', label: tr('Abrir a tabela sob o cursor', 'Open the table under the cursor') },
  { id: 'outline', place: 'editor', keys: 'Mod-Shift-o', label: tr('Ir para um comando', 'Go to a statement') },
  { id: 'save', place: 'editor', keys: 'Mod-s', label: tr('Salvar', 'Save') },
  { id: 'open', place: 'editor', keys: 'Mod-o', label: tr('Abrir arquivo .sql', 'Open .sql file') },
  { id: 'step_over', place: 'debug', keys: 'F10', label: tr('Passar por cima', 'Step over') },
  { id: 'step_into', place: 'debug', keys: 'F11', label: tr('Entrar na chamada', 'Step into the call') },
  { id: 'continue', place: 'debug', keys: 'F5', label: tr('Continuar até a próxima parada', 'Continue to the next breakpoint') },
  { id: 'stop', place: 'debug', keys: 'Shift-F5', label: tr('Parar e desfazer', 'Stop and undo') },
];

export type Custom = Record<string, string>;
const mac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform ?? '');

/** The keys of a shortcut; '' when it was turned off. */
export const keysOf = (id: string, custom: Custom = {}) => custom[id] ?? SHORTCUTS.find((s) => s.id === id)?.keys ?? '';

/** Writes keys in one way: `shift+CTRL+f` is `Mod-Shift-f`. Null when it isn't a shortcut. */
export function normal(keys: string): string | null {
  const m = /^((?:(?:mod|ctrl|control|cmd|meta|alt|shift)\s*[-+]\s*)*)(\S+)$/i.exec(keys.trim());
  if (!m) return null;
  const has = (...n: string[]) => m[1].toLowerCase().split(/[-+\s]+/).some((x) => n.includes(x));
  let key = m[2];
  if (key.length === 1) key = key.toLowerCase();
  else {
    const known = ['Enter', 'Tab', 'Space', 'Escape', 'Backspace', 'Delete', 'Insert', 'Home', 'End', 'PageUp', 'PageDown', 'ArrowUp', 'ArrowDown', 'ArrowLeft', 'ArrowRight', ...Array.from({ length: 12 }, (_, i) => `F${i + 1}`)].find((k) => k.toLowerCase() === key.toLowerCase());
    if (!known) return null;
    key = known;
  }
  const mod = has('mod') || has(...(mac ? ['cmd', 'meta'] : ['ctrl', 'control']));
  const other = mac ? has('ctrl', 'control') : has('cmd', 'meta');
  // On other systems Ctrl and Mod are the same key.
  return `${mod ? 'Mod-' : ''}${other ? (mac ? 'Ctrl-' : 'Meta-') : ''}${has('alt') ? 'Alt-' : ''}${has('shift') ? 'Shift-' : ''}${key}`;
}

/** The keys that were pressed, in the same way; null while only Ctrl, Alt or Shift are down. */
export function pressed(e: Pick<KeyboardEvent, 'key' | 'ctrlKey' | 'metaKey' | 'altKey' | 'shiftKey'>): string | null {
  if (['Control', 'Shift', 'Alt', 'Meta', 'AltGraph', 'CapsLock', 'Dead', 'Unidentified', 'Process'].includes(e.key)) return null;
  const key = e.key === ' ' ? 'Space' : e.key.length === 1 ? e.key.toLowerCase() : e.key;
  const mod = mac ? e.metaKey : e.ctrlKey;
  const other = mac ? e.ctrlKey : e.metaKey;
  // With symbols and numbers, Shift already chose the character.
  const shift = e.shiftKey && (e.key.length > 1 || /\p{L}/u.test(e.key));
  return `${mod ? 'Mod-' : ''}${other ? (mac ? 'Ctrl-' : 'Meta-') : ''}${e.altKey ? 'Alt-' : ''}${shift ? 'Shift-' : ''}${key}`;
}

/** The shortcut of a place that these keys start. */
export function match(place: Shortcut['place'], keys: string | null, custom: Custom = {}): string | null {
  return keys ? (SHORTCUTS.find((s) => s.place === place && normal(keysOf(s.id, custom)) === keys)?.id ?? null) : null;
}

/** Each key, as people read them. */
export function keyNames(keys: string): string[] {
  if (!keys) return [];
  const parts = keys.replace(/-(?=.)/g, '\u0000').split('\u0000');
  const names: Record<string, string> = { Mod: mac ? '⌘' : 'Ctrl', Ctrl: mac ? '⌃' : 'Ctrl', Meta: 'Win', Alt: mac ? '⌥' : 'Alt', Enter: '↵', Space: tr('Espaço', 'Space'), ArrowUp: '↑', ArrowDown: '↓', ArrowLeft: '←', ArrowRight: '→' };
  return parts.map((k) => names[k] ?? (k.length === 1 ? k.toUpperCase() : k));
}

/** Why these keys can't be used for this shortcut; null when they can. */
export function problem(id: string, keys: string, custom: Custom = {}): { text: string; clash?: string } | null {
  if (!keys) return null;
  const n = normal(keys);
  if (!n) return { text: tr('Não conheço essas teclas.', 'Unknown keys.') };
  const alone = !/^(Mod|Ctrl|Alt|Meta)-/.test(n);
  if (alone && !/F\d+$/.test(n)) return { text: tr('Use junto com Ctrl ou Alt, ou uma tecla F1 a F12.', 'Use it with Ctrl or Alt, or a key from F1 to F12.') };
  if (/^Mod-[cvxaz]$/.test(n)) return { text: tr('Essas são de copiar, colar, selecionar e desfazer.', 'Those are for copy, paste, select and undo.') };
  const me = SHORTCUTS.find((s) => s.id === id);
  const other = SHORTCUTS.find((s) => s.id !== id && s.place === me?.place && normal(keysOf(s.id, custom)) === n);
  return other ? { text: tr(`Já é o atalho de “${other.label}”.`, `It is already the shortcut of “${other.label}”.`), clash: other.id } : null;
}
