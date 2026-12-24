/** The keys that work anywhere in the app. */
import { match, pressed } from '../../lib/shortcuts';
import { assistant } from '../../state/assistant.svelte';
import { connections } from '../../state/connections.svelte';
import { prefs } from '../../state/prefs.svelte';
import { projects } from '../../state/projects.svelte';
import { ui } from '../../state/ui.svelte';
import { workspace } from '../../state/workspace.svelte';

const actions: Record<string, () => unknown> = {
  history: () => workspace.openHistory(),
  search: () => {
    const id = connections.activeId ?? projects.mine.find((c) => connections.servers[c.id])?.id ?? projects.mine[0]?.id;
    if (id) workspace.openSearch(id);
  },
  new_editor: () => workspace.newSqlTab(),
  close_tab: () => workspace.activeTabId && workspace.requestClose(workspace.activeTabId),
  details: () => ui.toggleDetails(),
  assistant: () => ui.toggleAi(),
  settings: () => (ui.dialog = { kind: 'settings' }),
  next_tab: () => turn(1),
  previous_tab: () => turn(-1),
};
function turn(by: 1 | -1) {
  const tabs = projects.shownTabs;
  if (tabs.length < 2) return;
  const i = tabs.findIndex((t) => t.id === workspace.activeTabId);
  workspace.activeTabId = tabs[(i + by + tabs.length) % tabs.length].id;
}
/** Before anyone else hears the keys, so the editor doesn't keep the ones chosen for the app. */
export function shortcuts(e: KeyboardEvent) {
  if (ui.dialog || e.isComposing) return;
  const keys = pressed(e);
  const custom = prefs.settings.shortcuts;
  const id = match('app', keys, custom);
  // The same keys can mean something else in the editor, like formatting the script.
  if (!id || ((e.target as HTMLElement | null)?.closest?.('.cm-editor') && match('editor', keys, custom))) return;
  if (ui.palette && id !== 'palette') return;
  e.preventDefault();
  e.stopPropagation();
  if (id === 'palette') ui.palette = !ui.palette;
  else actions[id]?.();
}
