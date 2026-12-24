/** Saved tasks. */
import { rpc } from '../api';
import type { Task } from '../api/generated/Task';
import type { TaskRun } from '../api/generated/TaskRun';
import { tr } from '../lib/i18n';
import { connections } from './connections.svelte';
import { ui } from './ui.svelte';

class Tasks {
  all = $state<Task[]>([]);

  /** Tasks running now, by id. */
  running = $state<Record<string, boolean>>({});
  private startedAt = Date.now();

  async load() {
    try {
      this.all = await rpc('listTasks');
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  /** A new export task for a query, ready to be named and saved. */
  exportTask(connId: string, sql: string, schema: string | null, name: string): Task {
    const safe = name.replace(/[\\/:*?"<>|]+/g, '-').trim() || tr('resultado', 'result');
    return {
      id: '',
      name: name === 'resultado' ? '' : name,
      job: { export: { id: connId, sql, schema, format: 'csv', table: null }, backup: null, copy: null },
      folder: '',
      fileName: `${safe}-{data}_{hora}.csv`,
      everyMinutes: null,
      runs: [],
    };
  }

  async save(t: Task) {
    const saved = await rpc('saveTask', t);
    const i = this.all.findIndex((x) => x.id === saved.id);
    if (i >= 0) this.all[i] = saved;
    else this.all.push(saved);
    return saved;
  }

  async remove(id: string) {
    try {
      await rpc('deleteTask', { id });
      this.all = this.all.filter((t) => t.id !== id);
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    }
  }

  async run(id: string, scheduled = false): Promise<TaskRun | null> {
    if (this.running[id]) return null;
    const task = this.all.find((t) => t.id === id);
    this.running[id] = true;
    try {
      // Every connection the task uses has to be open first.
      const job = task?.job;
      const conns = [job?.export?.id, job?.backup?.id, job?.copy?.sourceId, job?.copy?.targetId].filter((x): x is string => !!x);
      for (const c of conns) {
        if (scheduled && !connections.servers[c] && connections.needsPassword(c)) throw new Error(tr(`${connections.get(c)?.name ?? 'Uma conexão'} pede a senha; conecte e a tarefa roda na próxima vez`, `${connections.get(c)?.name ?? 'A connection'} asks for a password; connect and the task runs next time`));
        if (!(await connections.ensureConnected(c))) throw new Error(tr(`Não deu para conectar em ${connections.get(c)?.name ?? 'uma conexão'}`, `Couldn't connect to ${connections.get(c)?.name ?? 'a connection'}`));
      }
      const d = new Date();
      const pad = (n: number) => String(n).padStart(2, '0');
      const stamp = `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}-${pad(d.getMinutes())}`;
      const run = await rpc('runTask', { id, stamp, scheduled });
      const t = this.all.find((x) => x.id === id);
      if (t) t.runs = [run, ...t.runs].slice(0, 20);
      if (!scheduled || !run.ok) ui.notify(`${task?.name ?? tr('Tarefa', 'Task')}: ${run.message}`, run.ok ? 'ok' : 'error');
      return run;
    } catch (e) {
      ui.notify(`${task?.name ?? tr('Tarefa', 'Task')}: ${String((e as Error).message ?? e)}`, 'error');
      return null;
    } finally {
      this.running[id] = false;
    }
  }

  /** Runs the tasks whose interval has passed; called every half minute. */
  async tick() {
    const now = Date.now();
    for (const t of this.all) {
      if (!t.everyMinutes || this.running[t.id]) continue;
      const last = Math.max(t.runs[0]?.at ?? 0, this.startedAt);
      if (now - last >= t.everyMinutes * 60_000) await this.run(t.id, true);
    }
  }
}

export const tasks = new Tasks();
