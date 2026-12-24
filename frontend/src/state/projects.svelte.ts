/** Projects: which one is open and what belongs to it. */
import { locale, tr } from '../lib/i18n';
import { connections } from './connections.svelte';
import { library } from './library.svelte';
import { persist, store } from './storage';
import { tasks } from './tasks.svelte';
import { workspace } from './workspace.svelte';

/** The folder of a project's scripts: the same rule as `safe_name` in the backend. */
export const projectFolder = (name: string) => [...name.replace(/[\\/:*?"<>|\p{Cc}]/gu, '-').trim().replace(/^\.+/, '').trim()].slice(0, 80).join('') || 'Scripts';
class Projects {
  /** The project on screen; '' shows everything. */
  current = $state<string>(store('sonda.project', ''));

  /** Projects created, also the ones with nothing inside yet. */
  private created = $state<string[]>(store('sonda.projects', []));
  readonly all = $derived([...new Set([...this.created, ...connections.all.map((c) => c.project ?? '').filter(Boolean)])].sort((a, b) => a.localeCompare(b, locale)));

  /** The connections of the project on screen. */
  readonly mine = $derived(this.current ? connections.all.filter((c) => c.project === this.current) : connections.all);
  readonly shownTabs = $derived(workspace.tabs.filter((t) => this.inProject(t.connId)));
  get shownTasks() {
    return this.current ? tasks.all.filter((t) => [t.job.export?.id, t.job.backup?.id, t.job.copy?.sourceId, t.job.copy?.targetId].some((id) => id && this.inProject(id))) : tasks.all;
  }
  readonly shownScripts = $derived(this.current ? library.scripts.filter((s) => (s.connId ? this.inProject(s.connId) : s.path.startsWith(`${projectFolder(this.current)}/`))) : library.scripts);
  private lastTab: Record<string, string | null> = {};

  /** What has no connection, like the list of tasks, belongs to every project. */
  inProject(connId: string | null | undefined, project = this.current) {
    return !project || !connId || connections.get(connId)?.project === project;
  }

  /** A dashboard shows up in the projects of the connections it reads. */
  showsDashboard(d: { widgets: { connId: string }[] }) {
    return !d.widgets.length || d.widgets.some((w) => this.inProject(w.connId));
  }

  showsReport(r: { queries: { connId: string }[] }) {
    return !r.queries.length || r.queries.some((q) => this.inProject(q.connId));
  }

  /** The connections to choose from in a list, always with the one already chosen. */
  choices(id?: string | null) {
    return connections.all.filter((c) => c.id === id || this.inProject(c.id));
  }

  open(name: string) {
    if (name === this.current) return;
    this.lastTab[this.current] = workspace.activeTabId;
    this.current = name;
    persist('sonda.project', name);
    const back = this.shownTabs.find((t) => t.id === this.lastTab[name]) ?? this.shownTabs.find((t) => t.id === workspace.activeTabId) ?? this.shownTabs.at(-1);
    workspace.activeTabId = back?.id ?? null;
    if (!this.inProject(connections.activeId)) connections.activeId = back?.connId || (this.mine.find((c) => connections.servers[c.id])?.id ?? null);
  }

  create(name: string) {
    const clean = this.projectName(name);
    this.created = [...this.created, clean];
    persist('sonda.projects', $state.snapshot(this.created));
    return clean;
  }

  private projectName(name: string, old?: string) {
    const clean = name.trim();
    if (!clean) throw new Error(tr('Dê um nome ao projeto.', 'Give the project a name.'));
    // Their folders of scripts would be the same.
    if (this.all.some((p) => p !== old && projectFolder(p).toLowerCase() === projectFolder(clean).toLowerCase())) throw new Error(tr(`Já existe o projeto ${clean}.`, `The project ${clean} already exists.`));
    return clean;
  }

  /** The connections go along; an empty name leaves them without a project. */
  async rename(from: string, to: string) {
    const name = to && this.projectName(to, from);
    if (name === from) return;
    for (const c of connections.all.filter((c) => c.project === from)) await connections.patch(c, { project: name });
    this.created = [...this.created.filter((p) => p !== from), ...(name ? [name] : [])];
    persist('sonda.projects', $state.snapshot(this.created));
    if (this.current === from) {
      this.current = name;
      persist('sonda.project', name);
    }
  }
}

export const projects = new Projects();
