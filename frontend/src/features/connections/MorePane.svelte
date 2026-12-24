<script lang="ts">
  /** Where the connection is kept and how careful it is. */
  import type { ConnectionConfig } from '../../api/types';
  import Icon from '../../components/Icon.svelte';
  import { tr } from '../../lib/i18n';
  import { traits } from '../../lib/traits';
  import { connections } from '../../state/connections.svelte';
  import { projects } from '../../state/projects.svelte';

  let { form = $bindable(), joined }: { form: ConnectionConfig; joined: boolean } = $props();

  const COLORS = ['#6273f2', '#4fc1c6', '#f7e463', '#ef5a3c', '#5ccf8e', '#c084fc', '#f59e0b', null];
  const folders = $derived([...new Set(connections.all.map((c) => c.folder ?? '').filter(Boolean))].sort());
</script>

<div class="grid">
  <label>
    <span>{tr('Projeto', 'Project')}</span>
    <input class="input" list="cdprojects" bind:value={form.project} placeholder={tr('nenhum', 'none')} />
    <datalist id="cdprojects">{#each projects.all as p (p)}<option value={p}></option>{/each}</datalist>
  </label>
  <label>
    <span>{tr('Pasta', 'Folder')}</span>
    <input class="input" list="cdfolders" bind:value={form.folder} placeholder={tr('Cliente/Projeto', 'Client/Project')} />
    <datalist id="cdfolders">{#each folders as f (f)}<option value={f}></option>{/each}</datalist>
  </label>
  <div class="full colors">
    <span>{tr('Cor', 'Color')}</span>
    <div class="swatches">
      {#each COLORS as c (c)}
        <button type="button" class="sw" class:on={form.color === c} style:--c={c ?? 'transparent'} aria-label={c ?? tr('Sem cor', 'No color')} onclick={() => (form.color = c)}>{#if !c}<Icon name="close" size={11} />{/if}</button>
      {/each}
    </div>
  </div>
  <label class="check full">
    <input type="checkbox" bind:checked={form.readOnly} />
    <span>{tr('Somente leitura', 'Read-only')}<small>{tr('Bloqueia INSERT, UPDATE, DELETE e alterações de estrutura. Bom para produção.', 'Blocks INSERT, UPDATE, DELETE and structure changes. Good for production.')}</small></span>
  </label>

  {#if traits(form.driver).transactions}
    <label>
      <span>{tr('Alterações em editores novos', 'Changes in new editors')}</span>
      <select class="input" value={form.manualCommit === null ? '' : String(form.manualCommit)} onchange={(e) => (form.manualCommit = e.currentTarget.value === '' ? null : e.currentTarget.value === 'true')}>
        <option value="">{tr('Como nas preferências', 'As in the preferences')}</option>
        <option value="false">{tr('Valem na hora', 'Take effect at once')}</option>
        <option value="true">{tr('Esperam eu confirmar', 'Wait for me to commit')}</option>
      </select>
    </label>
  {/if}
  {#if traits(form.driver).longSessions}
    <label class="check full">
      <input type="checkbox" bind:checked={form.keepAlive} />
      <span>{tr('Manter as sessões ativas', 'Keep the sessions alive')}<small>{tr('Fala com o servidor a cada minuto. Para redes e VPNs que derrubam conexões paradas.', 'Speaks to the server every minute. For networks and VPNs that drop quiet connections.')}</small></span>
    </label>
  {/if}
  {#if !joined}
    <label class="full">
      <span>{tr('SQL ao conectar', 'SQL when connecting')}</span>
      <textarea class="input mono" rows="3" bind:value={form.initSql} spellcheck="false" placeholder={traits(form.driver).mainSchema === 'public' ? "SET search_path TO vendas;" : ''}></textarea>
      <small class="hint">{tr('Roda no começo de cada sessão que o Sonda abre neste banco.', 'Runs at the start of every session Sonda opens in this database.')}</small>
    </label>
  {/if}
</div>

<style>
  @keyframes open {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
  }
  .full {
    grid-column: 1 / -1;
  }
  .grid > label:not(.check),
  .colors {
    display: grid;
    gap: 5px;
  }
  .grid > label > span:first-child,
  .colors > span {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
  }
  .check {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    cursor: pointer;
    font-size: 13px;
  }
  .check input {
    margin-top: 3px;
    accent-color: var(--accent);
    width: 15px;
    height: 15px;
  }
  .check small {
    display: block;
    color: var(--muted);
    font-size: 11.5px;
    margin-top: 1px;
  }
  .swatches {
    display: flex;
    gap: 8px;
  }
  .sw {
    all: unset;
    width: 22px;
    height: 22px;
    border-radius: 50%;
    background: var(--c);
    border: 1px solid var(--line);
    cursor: pointer;
    display: grid;
    place-items: center;
    color: var(--faint);
    transition: transform 0.1s;
  }
  .sw:hover {
    transform: scale(1.1);
  }
  .sw:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .sw.on {
    box-shadow:
      0 0 0 2px var(--panel),
      0 0 0 4px var(--ink-2);
  }
  .mono {
    font-family: var(--mono);
  }
  .hint {
    color: var(--muted);
    font-size: 11.5px;
  }
  textarea.input {
    height: auto;
    padding: 8px 10px;
    resize: vertical;
  }
  @media (max-width: 620px) {
    .grid {
      grid-template-columns: 1fr;
    }
  }
</style>
