<script lang="ts">
  /** Saves what changed in the rows, or says how many are loaded. */
  import { locale, tr } from '../../lib/i18n';
  import { formatCount } from '../../lib/units';
  import { type TableTab } from '../../state/types';
  import { type SelectionStats } from '../../lib/format';
  import Icon from '../../components/Icon.svelte';
  import StatsBar from '../../components/StatsBar.svelte';
  import type { ResultSet } from '../../api/types';
  import { clearFilter } from './clearFilter';
  import type { RowEditor } from './rowEditor.svelte';

  let { tab, data, rows, stats, recordView = $bindable(), onMore, onAdd, onExport }: { tab: TableTab; data: ResultSet; rows: RowEditor; stats: SelectionStats | null; recordView: boolean; onMore: () => void; onAdd: () => void; onExport: (e: MouseEvent) => void } = $props();

  const d = $derived(tab.details);
  const pending = $derived(rows.count);
</script>

<footer class="foot">
  {#if pending}
    <span class="pending"><b>{pending}</b> {pending === 1 ? tr('alteração pendente', 'pending change') : tr('alterações pendentes', 'pending changes')}</span>
    <button class="btn sm primary" onclick={() => rows.save()} disabled={rows.saving}><Icon name="save" size={13} />{tr('Salvar', 'Save')}</button>
    <button class="btn sm" onclick={() => rows.save(true)} disabled={rows.saving}><Icon name="sql" size={13} />{tr('Ver SQL', 'View SQL')}</button>
    <button class="btn sm ghost" onclick={() => rows.discard()} disabled={rows.saving}><Icon name="undo" size={13} />{tr('Descartar', 'Discard')}</button>
  {:else}
    <span><b>{data.rows.length.toLocaleString(locale)}</b> {data.rows.length === 1 ? tr('carregada', 'loaded') : tr('carregadas', 'loaded')}{d?.rowEstimate != null ? ` ${tr('de', 'of')} ~${formatCount(d.rowEstimate)}` : ''}</span>
    <span class="muted">{data.durationMs < 1 ? '<1 ms' : `${Math.round(data.durationMs)} ms`}</span>
    {#if data.truncated}<button class="btn sm ghost" onclick={onMore} disabled={tab.loading}>{tr('Carregar mais', 'Load more')}</button>{/if}
    {#if tab.where || tab.sort.length}<button class="btn sm ghost" onclick={() => clearFilter(tab, rows)}><Icon name="close" size={12} />{tab.where ? (tab.sort.length ? tr('Limpar filtro e ordem', 'Clear filter and order') : tr('Limpar filtro', 'Clear filter')) : tr('Limpar ordem', 'Clear order')}</button>{/if}
  {/if}
  <span class="grow"></span>
  <StatsBar {stats} />
  {#if rows.editable}
    <button class="btn sm ghost" onclick={onAdd} title={tr('Nova linha', 'New row')}><Icon name="plus" size={13} />{tr('Linha', 'Row')}</button>
  {:else if rows.readOnlyReason}
    <span class="muted ro" title={rows.readOnlyReason}><Icon name="lock" size={12} />{tr('somente leitura', 'read-only')}</span>
  {/if}
  {#if rows.editable && rows.key.weak && pending}
    <span class="weak" title={tr('Sem chave primária, cada linha é achada por todas as colunas.', 'Without a primary key, each row is matched by all its columns.')}><Icon name="warn" size={12} />{tr('sem chave', 'no key')}</span>
  {/if}
  <button class="btn sm ghost" class:on={recordView} onclick={() => (recordView = !recordView)} title={tr('Ver uma linha por vez', 'View one row at a time')}><Icon name="record" size={13} />{tr('Registro', 'Record')}</button>
  <button class="btn sm" onclick={onExport}><Icon name="download" size={14} />{tr('Exportar', 'Export')}</button>
</footer>

<style>
  .pending {
    color: var(--yellow);
  }
  .pending b {
    color: var(--ink);
  }
  .ro,
  .weak {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
  }
  .weak {
    color: var(--yellow);
  }
  .btn.on {
    color: var(--accent);
    border-color: var(--accent);
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 36px;
    padding: 0 10px;
    border-top: 1px solid var(--line);
    font-size: 12.5px;
    background: var(--panel-2);
  }
  .grow {
    flex: 1;
  }
  .muted {
    color: var(--muted);
  }
</style>
