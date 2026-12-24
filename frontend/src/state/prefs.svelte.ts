/** The preferences: theme, fonts, density, row limit and shortcuts. */
import { keyNames, keysOf } from '../lib/shortcuts';
import { DEFAULT_THEME } from '../lib/themes.svelte';
import { persist, store } from './storage';
import type { Settings } from './types';

export const ROW_HEIGHT = { compact: 22, normal: 26, comfortable: 32 } as const;
function loadSettings(): Settings {
  const s = store<Partial<Settings>>('sonda.settings', {});
  const old = store<string | null>('sonda.theme', null);
  return {
    theme: s.theme ?? (old === 'light' ? 'dia' : DEFAULT_THEME),
    editorFont: s.editorFont ?? 13.5,
    gridFont: s.gridFont ?? 12.5,
    density: s.density ?? 'normal',
    rowLimit: s.rowLimit ?? store('sonda.rowLimit', 1000),
    manualCommit: s.manualCommit ?? false,
    toolsFolder: s.toolsFolder ?? '',
    shortcuts: s.shortcuts ?? {},
  };
}
class Prefs {
  settings = $state<Settings>(loadSettings());
  get rowLimit() {
    return this.settings.rowLimit;
  }
  get rowH() {
    return ROW_HEIGHT[this.settings.density] ?? 26;
  }

  setSettings(patch: Partial<Settings>) {
    Object.assign(this.settings, patch);
    persist('sonda.settings', $state.snapshot(this.settings));
  }

  /** The keys of a shortcut, for a menu: `Ctrl+T`. */
  keys = (id: string) => keyNames(keysOf(id, this.settings.shortcuts)).join('+');

  /** The same after the name of a button: ` (Ctrl+T)`; nothing when it is off. */
  hint = (id: string) => (this.keys(id) ? ` (${this.keys(id)})` : '');
}

export const prefs = new Prefs();
