/** What the person has marked, picked, opened or is dragging in the tree. */
import { rpc } from '../../api';
import type { DbUser } from '../../api/generated/DbUser';
import type { ObjectInfo, SavedConnection } from '../../api/types';
import type { MenuItem } from '../../components/ContextMenu.svelte';
import { isJoined } from '../../lib/dialects.svelte';
import { tr } from '../../lib/i18n';
import { catalog } from '../../state/catalog.svelte';
import { connections } from '../../state/connections.svelte';
import { library } from '../../state/library.svelte';
import { projects } from '../../state/projects.svelte';
import { ui } from '../../state/ui.svelte';
import { queryTogether } from '../connections/together';
import { hasColumns, idOf } from './objects';

type Items = (MenuItem | '-')[];

class Tree {
  menu = $state<{ x: number; y: number; items: Items } | null>(null);
  /** The object marked in the tree: the last one clicked, or the one of the open tab. */
  picked = $state('');
  /** Connections picked with Ctrl, to be queried together. */
  chosen = $state<string[]>([]);
  /** The connection waiting for a yes to be deleted. */
  confirming = $state<string | null>(null);
  /** Accounts of each server, read when their node opens. */
  accounts = $state<Record<string, DbUser[] | 'loading' | { error: string }>>({});
  // Dragging a connection onto a folder, or onto the empty space, moves it.
  dragged = $state<SavedConnection | null>(null);
  over = $state<string | null>(null);

  readonly filter = $derived(catalog.filter.trim().toLowerCase());
  readonly chosenOnes = $derived(this.chosen.flatMap((id) => connections.get(id) ?? []));

  matches(name: string) {
    return !this.filter || name.toLowerCase().includes(this.filter);
  }
  open(at: { x: number; y: number }, items: Items) {
    this.menu = { ...at, items };
  }
  toggle(key: string, open?: boolean) {
    catalog.expanded[key] = open ?? !catalog.expanded[key];
    return catalog.expanded[key];
  }

  choose(c: SavedConnection) {
    if (isJoined(c)) return ui.notify(tr(`${c.name} já junta bancos; escolha as conexões de cada um.`, `${c.name} already joins databases; pick the connection of each one.`), 'info');
    // As in a file manager, the one that was already selected counts.
    const active = projects.mine.find((x) => x.id === connections.activeId);
    if (!this.chosen.length && active && active.id !== c.id && !isJoined(active)) this.chosen = [active.id];
    this.chosen = this.chosen.includes(c.id) ? this.chosen.filter((x) => x !== c.id) : [...this.chosen, c.id];
  }
  together() {
    const list = this.chosenOnes;
    this.chosen = [];
    void queryTogether(list);
  }

  async click(c: SavedConnection, e?: MouseEvent) {
    if (e?.ctrlKey || e?.metaKey) return this.choose(c);
    this.chosen = [];
    connections.activeId = c.id;
    if (connections.servers[c.id]) this.toggle(`c:${c.id}`);
    else if (connections.needsPassword(c.id)) ui.dialog = { kind: 'password', connId: c.id };
    else await connections.connect(c.id);
  }
  clickSchema(connId: string, schema: string) {
    if (this.toggle(`s:${connId}|${schema}`)) void catalog.loadObjects(connId, schema);
  }
  clickObject(connId: string, schema: string, o: ObjectInfo) {
    this.picked = idOf(connId, schema, o.kind, o.name);
    if (this.toggle(`o:${connId}|${schema}|${o.kind}|${o.name}`) && hasColumns(o.kind)) void catalog.tableDetails(connId, schema, o.name).catch(() => {});
  }
  clickAccounts(connId: string) {
    if (this.toggle(`a:${connId}`)) void this.loadAccounts(connId);
  }

  async loadAccounts(connId: string, force = false) {
    if (!force && Array.isArray(this.accounts[connId])) return;
    this.accounts[connId] = 'loading';
    try {
      this.accounts[connId] = (await rpc('users', { id: connId })).users;
    } catch (e) {
      this.accounts[connId] = { error: String((e as Error).message ?? e) };
    }
  }

  objects(connId: string, schema: string) {
    const v = catalog.objects[`${connId}|${schema}`];
    return Array.isArray(v) ? v : null;
  }

  dragTable(e: DragEvent, connId: string, schema: string, name: string) {
    catalog.draggedTable = { connId, schema, name };
    e.dataTransfer?.setData('text/plain', name);
    if (e.dataTransfer) e.dataTransfer.effectAllowed = 'copy';
  }
  dropIn(e: DragEvent, folder: string) {
    e.preventDefault();
    e.stopPropagation();
    if (this.dragged && (this.dragged.folder ?? '') !== folder) void library.setFolder(this.dragged, folder);
    this.dragged = this.over = null;
  }
}

export const tree = new Tree();
