<script lang="ts">
  /** Shows the SQL of a foreign key drawn or removed, and runs it. */
  import Icon from '../../components/Icon.svelte';
  import { tr } from '../../lib/i18n';
  import type { KeyDraft } from './keyDraft.svelte';

  let { keys }: { keys: KeyDraft } = $props();
</script>

{#if keys.draft}
{@const d = keys.draft}
<div class="fkpanel" onpointerdown={(e) => e.stopPropagation()} role="dialog" aria-label={d.mode === 'add' ? tr('Nova chave estrangeira', 'New foreign key') : tr('Excluir chave estrangeira', 'Delete foreign key')} tabindex="-1">
  <header>
    <span class="fkic" class:drop={d.mode === 'drop'}><Icon name={d.mode === 'add' ? 'link' : 'trash'} size={15} /></span>
    <div>
      <strong>{d.mode === 'add' ? tr('Nova chave estrangeira', 'New foreign key') : tr('Excluir chave estrangeira', 'Delete foreign key')}</strong>
      <span class="mono path">{d.table}.{d.fk.columns.join(', ')} → {d.fk.refTable}.{d.fk.refColumns.join(', ')}</span>
    </div>
  </header>
  {#if d.mode === 'add'}
    <div class="fkrow">
      <label>{tr('Nome', 'Name')}<input class="input sm mono" value={d.fk.name} onchange={(e) => keys.change({ name: (e.target as HTMLInputElement).value })} /></label>
      <label>{tr('Ao excluir a linha referenciada', 'When the referenced row is deleted')}
        <select class="input sm" value={d.fk.onDelete ?? ''} onchange={(e) => keys.change({ onDelete: (e.target as HTMLSelectElement).value || null })}>
          <option value="">{tr('Impedir (padrão)', 'Prevent it (default)')}</option>
          <option value="CASCADE">{tr('Excluir junto (CASCADE)', 'Delete together (CASCADE)')}</option>
          <option value="SET NULL">{tr('Deixar vazio (SET NULL)', 'Set to empty (SET NULL)')}</option>
          <option value="RESTRICT">{tr('Recusar (RESTRICT)', 'Refuse (RESTRICT)')}</option>
        </select>
      </label>
    </div>
  {/if}
  {#if d.statements}
    <pre class="fksql scroll-thin">{d.statements.join(';\n\n')};</pre>
  {:else if d.busy}
    <p class="fkwait"><span class="spin"></span>{tr('Montando o SQL…', 'Building the SQL…')}</p>
  {/if}
  {#if d.note}<p class="fknote"><Icon name="info" size={12} />{d.note}</p>{/if}
  {#if d.error}<p class="fkerr"><Icon name="warn" size={13} />{d.error}</p>{/if}
  <footer>
    <button class="btn sm ghost" onclick={() => keys.cancel()} disabled={d.busy}>{tr('Cancelar', 'Cancel')}</button>
    <button class="btn sm {d.mode === 'add' ? 'primary' : 'danger'}" onclick={() => keys.apply()} disabled={d.busy || !d.statements?.length}>
      {#if d.busy}<span class="spin"></span>{/if}{d.mode === 'add' ? tr('Criar chave', 'Create key') : tr('Excluir chave', 'Delete key')}
    </button>
  </footer>
</div>
{/if}

<style>

  .fkpanel {
    position: absolute;
    left: 50%;
    bottom: 14px;
    transform: translateX(-50%);
    width: min(560px, calc(100% - 28px));
    padding: 14px 16px 12px;
    border-radius: 12px;
    background: var(--panel);
    border: 1px solid var(--line);
    box-shadow: var(--shadow);
    font-size: 13px;
    color: var(--ink);
    cursor: default;
    animation: rise 0.16s ease-out;
  }
  @keyframes rise {
    from {
      opacity: 0;
      transform: translate(-50%, 8px);
    }
  }
  .fkpanel header {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-bottom: 12px;
  }
  .fkpanel header div {
    display: grid;
    gap: 2px;
    min-width: 0;
  }
  .fkic {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent);
    flex: none;
  }
  .fkic.drop {
    background: color-mix(in srgb, var(--red) 14%, transparent);
    color: var(--red);
  }
  .path {
    font-size: 12px;
    color: var(--muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .fkrow {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    margin-bottom: 10px;
  }
  .fkrow label {
    display: grid;
    gap: 5px;
    font-size: 12px;
    color: var(--muted);
  }
  .fksql {
    margin: 0;
    max-height: 140px;
    overflow: auto;
    padding: 9px 11px;
    border-radius: 8px;
    background: var(--bg);
    border: 1px solid var(--line-soft);
    font: 12px/1.5 var(--mono);
    color: var(--ink-2);
    white-space: pre-wrap;
  }
  .fkwait,
  .fknote,
  .fkerr {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    margin: 8px 0 0;
    font-size: 12px;
    color: var(--muted);
  }
  .fkerr {
    color: var(--red);
  }
  .fkpanel footer {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    margin-top: 12px;
  }
  @media (prefers-reduced-motion: reduce) {
    .fkpanel {
      animation: none;
    }
  }
  .spin {
    width: 14px;
    height: 14px;
    border: 2px solid currentColor;
    border-right-color: transparent;
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .spin {
      animation-duration: 2s;
    }
  }
</style>
