/** What is on the screen around the tabs: panels, windows and messages. */
import { SvelteMap } from 'svelte/reactivity';
import type { SavedConnection } from '../api/types';
import { tr } from '../lib/i18n';
import type { CellPick } from '../lib/pick';
import { assistant } from './assistant.svelte';
import { connections } from './connections.svelte';
import { library } from './library.svelte';
import type { ReportQuery } from './reports.svelte';
import { persist, store } from './storage';
import type { ConfirmDialog, RightPanel } from './types';
import { workspace } from './workspace.svelte';

class Ui {
  /** What the side panel shows. */
  sideView = $state<'tree' | 'scripts'>(store('sonda.sideView', 'tree'));

  /** What the panel on the right shows; null when it is closed. */
  rightPanel = $state<RightPanel>(store<RightPanel>('sonda.rightPanel', store('sonda.aiOpen', false) ? 'assistant' : (globalThis.innerWidth ?? 0) >= 1280 ? 'details' : null));

  /** How to read what is selected in the grid of each tab. */
  picks = new SvelteMap<string, () => CellPick | null>();
  toast = $state<{ text: string; tone: 'ok' | 'error' | 'info'; id: number } | null>(null);
  dialog = $state<
    | { kind: 'connection'; config: Partial<SavedConnection> | null }
    | { kind: 'password'; connId: string }
    | { kind: 'settings'; pane?: string }
    | { kind: 'drivers'; add?: boolean; name?: string }
    | { kind: 'importConnections' }
    | { kind: 'report'; connId: string; picks: ReportQuery[] }
    | { kind: 'reportQueries'; report: string }
    | { kind: 'mock'; connId: string; schema: string; table: string }
    | { kind: 'newObject'; connId: string; schema: string; what?: string; values?: Record<string, string | boolean | string[]>; done?: () => void }
    | { kind: 'rowSecurity'; connId: string; schema: string; table: string }
    | { kind: 'maintenance'; connId: string; schema: string; tables: string[] }
    | { kind: 'import'; connId: string; schema: string; table: string | null }
    | { kind: 'sheet'; file?: File }
    | { kind: 'cross'; table: string }
    | { kind: 'copy'; connId: string; schema: string; tables: string[] }
    | ConfirmDialog
    | { kind: 'variables'; names: string[]; values: Record<string, string>; resolve: (v: Record<string, string> | null) => void }
    | null
  >(null);

  /** The window that goes to anything by its name is open. */
  palette = $state(false);

  notify(text: string, tone: 'ok' | 'error' | 'info' = 'info') {
    const id = Date.now();
    this.toast = { text, tone, id };
    setTimeout(() => {
      if (this.toast?.id === id) this.toast = null;
    }, tone === 'error' ? 7000 : 3500);
  }

  confirm(d: Omit<ConfirmDialog, 'kind'>) {
    this.dialog = { kind: 'confirm', ...d };
  }

  setSideView(v: 'tree' | 'scripts') {
    this.sideView = v;
    persist('sonda.sideView', v);
    if (v === 'scripts') void library.loadScripts();
  }

  /**
   * In production, what reaches a whole table is only confirmed by typing its
   * name; with several, the name of the connection. Undefined asks nothing.
   */
  typeToConfirm(connId: string, wiped: string[]): ConfirmDialog['input'] {
    if (!wiped.length || !connections.isProduction(connId)) return undefined;
    const match = wiped.length === 1 ? wiped[0] : (connections.get(connId)?.name ?? wiped[0]);
    return { label: tr(`Isto atinge tudo em ${wiped.join(', ')}. Digite ${match} para confirmar`, `This reaches everything in ${wiped.join(', ')}. Type ${match} to confirm`), value: '', match };
  }

  /** Tells the details panel how to read the selection of a tab, while the tab is open. */
  pickFrom(tabId: string, read: () => CellPick | null) {
    this.picks.set(tabId, read);
    return () => void this.picks.delete(tabId);
  }

  /** The panel on the right that fits the open tab. Details follow only what has rows or columns. */
  get shownPanel(): RightPanel {
    if (this.rightPanel === 'details' && !['sql', 'table'].includes(workspace.activeTab?.kind ?? '')) return null;
    return this.rightPanel;
  }

  toggleDetails() {
    this.showPanel(this.shownPanel === 'details' ? null : 'details');
  }
  get aiOpen() {
    return this.rightPanel === 'assistant';
  }

  showPanel(panel: RightPanel) {
    if (panel === 'assistant') return this.toggleAi(true);
    this.rightPanel = panel;
    persist('sonda.rightPanel', panel);
  }

  toggleAi(open = !this.aiOpen) {
    this.rightPanel = open ? 'assistant' : null;
    persist('sonda.rightPanel', this.rightPanel);
    if (open) {
      if (!assistant.status) void assistant.loadStatus();
      assistant.focus++;
    }
  }
}

export const ui = new Ui();
