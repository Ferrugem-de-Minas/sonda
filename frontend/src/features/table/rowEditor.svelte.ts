/** The changes waiting in the grid of a table: what may change, what changed and the way to save it. */
import { rpc } from '../../api';
import type { RowChange } from '../../api/generated/RowChange';
import type { Cell } from '../../api/types';
import { tr } from '../../lib/i18n';
import { traits } from '../../lib/traits';
import { connections } from '../../state/connections.svelte';
import { loader } from '../../state/loader.svelte';
import { editCount, noEdits, type TableTab } from '../../state/types';
import { ui } from '../../state/ui.svelte';
import { changesOf, edit, isAuto, marksOf, rowKey, toggleDeleted, withEdits } from './rowEdits';

export class RowEditor {
  constructor(private readonly at: () => TableTab) {}

  private readonly tab = $derived.by(() => this.at());
  private readonly conn = $derived(connections.get(this.tab.connId));
  private readonly dialect = $derived(this.conn?.driver ?? 'postgres');

  /** The rows as they are in the database. */
  readonly base = $derived(this.tab.data && !this.tab.data.error ? this.tab.data.rows : []);
  readonly cols = $derived(this.tab.data?.columns ?? []);
  readonly key = $derived(rowKey(this.cols, this.tab.details, this.dialect));
  readonly count = $derived(editCount(this.tab.edits));
  readonly rows = $derived(withEdits(this.tab.edits, this.base));
  readonly marks = $derived(marksOf(this.tab.edits, this.base, this.cols.length));
  saving = $state(false);

  /** Why the grid is read-only, or null when it can be edited. */
  readonly readOnlyReason = $derived.by(() => {
    if (this.conn?.readOnly) return tr('A conexão é somente leitura.', 'The connection is read-only.');
    if (!traits(this.dialect).editsRows) return tr('O ClickHouse não altera linhas uma a uma; use o editor SQL.', "ClickHouse doesn't change rows one by one; use the SQL editor.");
    if (!['table', 'partitioned', 'foreign'].includes(this.tab.objKind)) return tr('Views e tabelas do sistema não são editáveis aqui.', "Views and system tables can't be edited here.");
    return null;
  });
  readonly editable = $derived(!this.readOnlyReason && !!this.tab.data && !this.tab.data.error && this.key.cols.length > 0);
  /** Where typing starts in a new row: the first column the database doesn't fill in. */
  readonly firstCol = $derived(Math.max(0, this.cols.findIndex((c) => !isAuto(this.tab.details, c.name))));

  readonly edit = (row: number, col: number, value: Cell) => edit(this.tab.edits, this.base, row, col, value);
  readonly remove = (rows: number[]) => toggleDeleted(this.tab.edits, this.base, rows);
  readonly changes = (only?: number): RowChange[] => changesOf(this.tab.edits, this.base, this.cols, this.key, only);

  /** Adds empty rows and says where the first one is. */
  readonly append = (n: number) => {
    const first = this.rows.length;
    for (let i = 0; i < n; i++) this.tab.edits.added.push({ values: this.cols.map(() => null), set: [] });
    return first;
  };
  duplicate(rows: number[]) {
    const set = this.cols.map((_, i) => i).filter((i) => !isAuto(this.tab.details, this.cols[i].name));
    for (const src of rows.map((r) => this.rows[r])) if (src) this.tab.edits.added.push({ values: src.map((v, i) => (set.includes(i) ? v : null)), set: [...set] });
  }
  discard() {
    this.tab.edits = noEdits();
  }

  /** Loading other rows would lose what is waiting here. */
  blocks() {
    if (!this.count) return false;
    ui.notify(tr('Salve ou descarte as alterações antes de filtrar ou ordenar.', 'Save or discard the changes before filtering or sorting.'), 'error');
    return true;
  }

  private send(changes: RowChange[], dryRun: boolean) {
    const { connId, schema, name } = this.tab;
    return rpc('saveChanges', { id: connId, schema, table: name, columns: this.cols, changes, dryRun });
  }
  /** The SQL that saves one row; null when nothing changed in it. */
  async sqlOf(changes: RowChange[]): Promise<string | null> {
    const r = await this.send(changes, true).catch(() => null);
    return r?.statements.length ? r.statements.join(';\n') + ';' : null;
  }

  async save(dryRun = false, sure = dryRun): Promise<void> {
    const n = this.count;
    if (!n || this.saving) return;
    // In production the SQL is always shown first.
    if (!sure && connections.isProduction(this.tab.connId)) return this.save(true);
    this.saving = true;
    try {
      const { name } = this.tab;
      const r = await this.send(this.changes(), dryRun);
      if (dryRun) {
        ui.confirm({
          title: tr(`SQL de ${n} ${n === 1 ? 'alteração' : 'alterações'}`, `SQL for ${n} ${n === 1 ? 'change' : 'changes'}`),
          body: this.key.weak
            ? tr(`${name} não tem chave primária, então cada linha é achada por todas as colunas. Se houver linhas iguais, o salvamento para sem mudar nada.`, `${name} has no primary key, so each row is matched by all its columns. If there are identical rows, saving stops without changing anything.`)
            : tr('Tudo roda numa transação: se um comando falhar ou mudar mais de uma linha, nada é salvo.', 'Everything runs in one transaction: if a command fails or changes more than one row, nothing is saved.'),
          sql: r.statements.join(';\n') + ';',
          buttons: [{ label: tr('Salvar', 'Save'), tone: 'primary', action: () => this.save(false, true) }],
        });
      } else if (r.saved) {
        ui.notify(`${n} ${n === 1 ? tr('alteração salva', 'change saved') : tr('alterações salvas', 'changes saved')} ${tr('em', 'in')} ${name}`, 'ok');
        await loader.reloadTableData(this.tab);
      } else if (r.error) ui.notify(r.error.message, 'error');
    } catch (e) {
      ui.notify(String((e as Error).message ?? e), 'error');
    } finally {
      this.saving = false;
    }
  }
}
