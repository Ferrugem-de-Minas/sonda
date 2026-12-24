/** The theme and the sizes of the texts, as chosen in the settings. Called once, by the app. */
import { added, applyTheme } from '../../lib/themes.svelte';
import { prefs } from '../../state/prefs.svelte';
import { ui } from '../../state/ui.svelte';

export function followLook() {
  // "Automático" follows the system as it changes.
  let systemDark = $state(window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? true);
  $effect(() => {
    const mq = window.matchMedia?.('(prefers-color-scheme: dark)');
    const on = (e: MediaQueryListEvent) => (systemDark = e.matches);
    mq?.addEventListener('change', on);
    return () => mq?.removeEventListener('change', on);
  });
  $effect(() => {
    void added.list;
    if (ui.dialog?.kind !== 'settings') applyTheme(prefs.settings.theme, systemDark);
  });
  $effect(() => {
    const root = document.documentElement.style;
    root.setProperty('--editor-font', `${prefs.settings.editorFont}px`);
    root.setProperty('--grid-font', `${prefs.settings.gridFont}px`);
  });
}
