/** A foreign key drawn or removed in the diagram, waiting for the person's yes with its SQL. */
import { rpc } from '../../api';
import type { ErLink } from '../../api/generated/ErLink';
import type { ForeignKeyDesign } from '../../api/generated/ForeignKeyDesign';
import type { TableDesign } from '../../api/generated/TableDesign';
import { tr } from '../../lib/i18n';
import { loader } from '../../state/loader.svelte';
import type { ErTab } from '../../state/types';
import { ui } from '../../state/ui.svelte';

interface Draft {
  mode: 'add' | 'drop';
  table: string;
  fk: ForeignKeyDesign;
  design: TableDesign;
  statements: string[] | null;
  note: string | null;
  error: string | null;
  busy: boolean;
}
const message = (e: unknown) => String((e as Error).message ?? e);
const keyName = (table: string, col: string) => `fk_${table}_${col}`.replace(/[^\p{L}\p{N}_]+/gu, '_').slice(0, 60);

export class KeyDraft {
  draft = $state<Draft | null>(null);

  constructor(private readonly tab: () => ErTab) {}

  private readonly read = (table: string) => rpc('tableDesign', { id: this.tab().connId, schema: this.tab().schema, name: table });
  private readonly write = (d: Draft, dryRun: boolean) => rpc('designTable', { id: this.tab().connId, design: $state.snapshot(d.design) as TableDesign, dryRun });

  private async start(mode: Draft['mode'], table: string, change: (design: TableDesign) => ForeignKeyDesign) {
    try {
      const design = await this.read(table);
      const fk = change(design);
      this.draft = { mode, table, fk, design, statements: null, note: null, error: null, busy: false };
      await this.plan();
    } catch (e) {
      ui.notify(message(e), 'error');
    }
  }

  add(from: string, col: string, to: string, toCol: string) {
    return this.start('add', from, (design) => {
      const fk: ForeignKeyDesign = { original: null, name: keyName(from, col), columns: [col], refSchema: this.tab().schema, refTable: to, refColumns: [toCol], onDelete: null, onUpdate: null };
      design.foreignKeys.push(fk);
      return fk;
    });
  }

  drop(l: ErLink) {
    return this.start('drop', l.from, (design) => {
      const fk = design.foreignKeys.find((f) => f.original === l.name || f.name === l.name);
      if (!fk) throw new Error(tr(`Não achei a chave ${l.name} em ${l.from}.`, `Couldn't find the key ${l.name} in ${l.from}.`));
      design.foreignKeys = design.foreignKeys.filter((f) => f !== fk);
      return fk;
    });
  }

  /** The name and ON DELETE live in the design: changes them there and plans again. */
  change(patch: Partial<ForeignKeyDesign>) {
    const d = this.draft;
    if (!d || d.mode !== 'add') return;
    Object.assign(d.design.foreignKeys[d.design.foreignKeys.length - 1], patch);
    Object.assign(d.fk, patch);
    void this.plan();
  }

  cancel() {
    this.draft = null;
  }

  private async plan() {
    const d = this.draft;
    if (!d) return;
    d.busy = true;
    d.error = null;
    try {
      const r = await this.write(d, true);
      d.statements = r.statements;
      d.note = r.note ?? null;
      if (r.error) d.error = r.error.message;
    } catch (e) {
      d.error = message(e);
    } finally {
      d.busy = false;
    }
  }

  async apply() {
    const d = this.draft;
    if (!d) return;
    d.busy = true;
    d.error = null;
    try {
      const r = await this.write(d, false);
      if (r.error || !r.saved) {
        d.error = r.error?.message ?? tr('Nada foi salvo.', 'Nothing was saved.');
        return;
      }
      ui.notify(d.mode === 'add' ? tr(`Chave ${d.fk.name} criada`, `Key ${d.fk.name} created`) : tr(`Chave ${d.fk.name} excluída`, `Key ${d.fk.name} deleted`), 'ok');
      this.draft = null;
      void loader.loadDiagram(this.tab());
    } catch (e) {
      d.error = message(e);
    } finally {
      d.busy = false;
    }
  }
}
