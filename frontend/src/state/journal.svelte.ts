/** The history of commands. */
import { persist, store } from './storage';
import type { HistoryItem } from './types';

class Journal {
  all = $state<HistoryItem[]>(store('sonda.history', []));

  clear() {
    this.all = [];
    persist('sonda.history', []);
  }

  remember(item: HistoryItem) {
    if (this.all[0]?.sql === item.sql && this.all[0]?.connId === item.connId) this.all.shift();
    this.all.unshift(item);
    if (this.all.length > 2000) this.all.length = 2000;
    persist('sonda.history', this.all);
  }
}

export const journal = new Journal();
