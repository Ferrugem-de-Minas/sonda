// Colour themes. Each one sets the CSS variables of app.css on <html>; the
// two built-in ones ("noite" and "dia") are app.css itself.

import { tr } from './i18n';
export interface Theme {
  id: string;
  name: string;
  /** Short line under the name in the settings screen. */
  note: string;
  scheme: 'dark' | 'light';
  vars: Record<string, string>;
}

export type Base = {
  bg: string;
  panel: string;
  panel2: string;
  panel3: string;
  line: string;
  lineSoft: string;
  ink: string;
  ink2: string;
  muted: string;
  faint: string;
  accent: string;
  accentInk: string;
  teal: string;
  yellow: string;
  red: string;
  green: string;
  violet: string;
  orange: string;
};

function hexA(hex: string, a: number) {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${a})`;
}

export function make(b: Base, scheme: 'dark' | 'light'): Record<string, string> {
  const dark = scheme === 'dark';
  return {
    '--bg': b.bg,
    '--panel': b.panel,
    '--panel-2': b.panel2,
    '--panel-3': b.panel3,
    '--line': b.line,
    '--line-soft': b.lineSoft,
    '--ink': b.ink,
    '--ink-2': b.ink2,
    '--muted': b.muted,
    '--faint': b.faint,
    '--accent': b.accent,
    '--accent-ink': b.accentInk,
    '--accent-soft': hexA(b.accent, dark ? 0.2 : 0.12),
    '--teal': b.teal,
    '--yellow': b.yellow,
    '--red': b.red,
    '--green': b.green,
    '--sel': hexA(b.teal, dark ? 0.17 : 0.13),
    '--sel-line': b.teal,
    '--row-alt': dark ? 'rgba(255, 255, 255, 0.02)' : hexA(b.ink, 0.024),
    '--row-hover': dark ? 'rgba(255, 255, 255, 0.04)' : hexA(b.ink, 0.04),
    '--shadow': dark ? '0 18px 50px rgba(0, 0, 0, 0.55)' : `0 18px 50px ${hexA(b.ink, 0.16)}`,
    '--cm-kw': b.accent,
    '--cm-str': b.yellow,
    '--cm-num': b.orange,
    '--cm-comment': b.faint,
    '--cm-type': b.teal,
    '--cm-punct': b.muted,
    '--cm-var': b.violet,
    '--cm-ident': b.ink,
    '--cm-stmt-bg': hexA(b.accent, dark ? 0.08 : 0.05),
    '--cm-stmt-edge': hexA(b.accent, 0.7),
    '--cm-selection': hexA(b.accent, dark ? 0.35 : 0.2),
    '--edit': hexA(b.yellow, dark ? 0.16 : 0.18),
    '--edit-line': b.yellow,
  };
}

export const THEMES: Theme[] = [
  { id: 'noite', name: tr('Noite', 'Night'), note: tr('Azul profundo, o padrão', 'Deep blue, the default'), scheme: 'dark', vars: {} },
  { id: 'dia', name: tr('Dia', 'Day'), note: tr('Claro e frio', 'Light and cool'), scheme: 'light', vars: {} },
  {
    id: 'grafite',
    name: tr('Grafite', 'Graphite'),
    note: tr('Cinza neutro com laranja', 'Neutral gray with orange'),
    scheme: 'dark',
    vars: make(
      { bg: '#141517', panel: '#1a1b1e', panel2: '#212226', panel3: '#2a2c31', line: '#2f3137', lineSoft: '#25272b', ink: '#ececec', ink2: '#c3c4c7', muted: '#8d8f96', faint: '#62646b', accent: '#f08a3c', accentInk: '#1a1003', teal: '#6cc6b4', yellow: '#e8c86a', red: '#ef6a5a', green: '#7fcf87', violet: '#c9a2f2', orange: '#f5a874' },
      'dark',
    ),
  },
  {
    id: 'floresta',
    name: tr('Floresta', 'Forest'),
    note: tr('Verde-escuro com menta', 'Dark green with mint'),
    scheme: 'dark',
    vars: make(
      { bg: '#0b1712', panel: '#0f1d17', panel2: '#14261e', panel3: '#1b3227', line: '#21392d', lineSoft: '#192e24', ink: '#e3efe8', ink2: '#b7cbbf', muted: '#7f9a8b', faint: '#58705f', accent: '#3fc58f', accentInk: '#04170f', teal: '#7dd3e0', yellow: '#e4d77a', red: '#ee7a63', green: '#8fdc78', violet: '#c4a7f0', orange: '#f0a879' },
      'dark',
    ),
  },
  {
    id: 'ameixa',
    name: tr('Ameixa', 'Plum'),
    note: tr('Roxo escuro com rosa', 'Dark purple with pink'),
    scheme: 'dark',
    vars: make(
      { bg: '#160f1e', panel: '#1b1325', panel2: '#23192f', panel3: '#2d213c', line: '#352745', lineSoft: '#2a1f37', ink: '#f1e9f7', ink2: '#cdbfd9', muted: '#9a88ab', faint: '#6c5b7d', accent: '#e9629e', accentInk: '#ffffff', teal: '#78d0d6', yellow: '#f2d479', red: '#ff7a6b', green: '#86d9a0', violet: '#b9a0ff', orange: '#ffa27a' },
      'dark',
    ),
  },
  {
    id: 'papel',
    name: tr('Papel', 'Paper'),
    note: tr('Creme quente, tinta sépia', 'Warm cream, sepia ink'),
    scheme: 'light',
    vars: make(
      { bg: '#f1ebe0', panel: '#fbf8f2', panel2: '#f5efe4', panel3: '#ebe3d4', line: '#ddd2bf', lineSoft: '#e9e1d2', ink: '#2b2118', ink2: '#4a3d30', muted: '#7a6a58', faint: '#a8977f', accent: '#b4432c', accentInk: '#ffffff', teal: '#2f7f74', yellow: '#946c00', red: '#b8321e', green: '#3d7d34', violet: '#8c3d8f', orange: '#b85a12' },
      'light',
    ),
  },
  {
    id: 'areia',
    name: tr('Areia', 'Sand'),
    note: tr('Claro e quente com petróleo', 'Light and warm with teal'),
    scheme: 'light',
    vars: make(
      { bg: '#ece7dc', panel: '#ffffff', panel2: '#f7f4ee', panel3: '#ede8dd', line: '#dcd5c6', lineSoft: '#ebe6db', ink: '#1d2a2e', ink2: '#38494f', muted: '#66767b', faint: '#9aa5a7', accent: '#0f7c86', accentInk: '#ffffff', teal: '#1a7f5a', yellow: '#8a6a00', red: '#c0412b', green: '#2f8540', violet: '#7a45b0', orange: '#b8540f' },
      'light',
    ),
  },
  {
    id: 'contraste',
    name: tr('Alto contraste', 'High contrast'),
    note: tr('Preto e branco, foco amarelo', 'Black and white, yellow focus'),
    scheme: 'dark',
    vars: make(
      { bg: '#000000', panel: '#000000', panel2: '#0d0d0d', panel3: '#1f1f1f', line: '#6b6b6b', lineSoft: '#3a3a3a', ink: '#ffffff', ink2: '#ffffff', muted: '#d0d0d0', faint: '#a8a8a8', accent: '#ffe14d', accentInk: '#000000', teal: '#5ef2ff', yellow: '#ffe14d', red: '#ff6b5e', green: '#6cff8f', violet: '#e0a8ff', orange: '#ffb066' },
      'dark',
    ),
  },
];

/** Themes that extensions bring. */
export const added = $state<{ list: Theme[] }>({ list: [] });
export const allThemes = () => [...THEMES, ...added.list];

export const DEFAULT_THEME = 'noite';

export function themeById(id: string): Theme {
  return allThemes().find((t) => t.id === id) ?? THEMES[0];
}

/** The colours shown in a theme's sample card. */
export function swatch(t: Theme) {
  if (t.id === 'noite') return { bg: '#0b1433', panel: '#131f47', ink: '#e7ebf8', accent: '#6273f2', teal: '#4fc1c6', yellow: '#f7e463', line: '#22305f' };
  if (t.id === 'dia') return { bg: '#eef0f7', panel: '#ffffff', ink: '#0b1433', accent: '#3b4fd8', teal: '#1b8f95', yellow: '#9a7f00', line: '#d9ddeb' };
  const v = t.vars;
  return { bg: v['--bg'], panel: v['--panel-2'], ink: v['--ink'], accent: v['--accent'], teal: v['--teal'], yellow: v['--yellow'], line: v['--line'] };
}

let applied: string[] = [];

/** Puts a theme on <html>. `auto` follows the system's light or dark choice. */
export function applyTheme(id: string, systemDark: boolean) {
  const t = id === 'auto' ? themeById(systemDark ? 'noite' : 'dia') : themeById(id);
  const root = document.documentElement;
  for (const k of applied) root.style.removeProperty(k);
  applied = Object.keys(t.vars);
  for (const [k, v] of Object.entries(t.vars)) root.style.setProperty(k, v);
  root.dataset.theme = t.scheme;
  return t;
}
