<script lang="ts">
  /** The settings a JDBC driver accepts. */
  import { rpc } from '../../api';
  import type { DriverProperty } from '../../api/generated/DriverProperty';
  import type { JdbcConfig } from '../../api/generated/JdbcConfig';
  import Icon from '../../components/Icon.svelte';
  import { tr } from '../../lib/i18n';
  import { drivers, megabytes } from '../../state/drivers.svelte';

  let { jdbc = $bindable(), settings = $bindable() }: { jdbc: JdbcConfig; /** What the driver answered, kept while the window is open. */ settings: DriverProperty[] | null } = $props();

  const download = $derived(drivers.downloads[jdbc.driver]);
  let propsBusy = $state(false);
  let propsError = $state('');
  let propFilter = $state('');
  let onlySet = $state(false);
  async function loadProperties() {
    if (!jdbc) return;
    const id = jdbc.driver;
    propsBusy = true;
    propsError = '';
    try {
      const list = await drivers.following(id, () => rpc('driverProperties', { id }));
      if (jdbc?.driver === id) settings = list;
    } catch (e) {
      propsError = String((e as Error).message ?? e);
    } finally {
      propsBusy = false;
    }
  }
  const shownProps = $derived.by(() => {
    if (!jdbc) return [];
    // Some drivers, such as Oracle's, say the same setting twice.
    const list = (settings ?? []).filter((p, i, a) => a.findIndex((x) => x.name === p.name) === i);
    for (const name of Object.keys(jdbc.properties)) if (!list.some((p) => p.name === name)) list.unshift({ name, required: false });
    const q = propFilter.trim().toLowerCase();
    return list.filter((p) => (!q || `${p.name} ${p.description ?? ''}`.toLowerCase().includes(q)) && (!onlySet || jdbc!.properties[p.name] != null));
  });
  let newProp = $state('');
  function setProp(name: string, value: string, standard?: string | null) {
    if (!jdbc) return;
    if (value === '' || value === standard) delete jdbc.properties[name];
    else jdbc.properties[name] = value;
  }
  function addProp() {
    const name = newProp.trim();
    if (!name || !jdbc) return;
    jdbc.properties[name] ??= '';
    newProp = '';
  }
  const secretName = (n: string) => /pass|secret|token|pwd|private.?key|credential/i.test(n);


  // svelte-ignore state_referenced_locally
  if (!settings) void loadProperties();
</script>

<div class="pbar">
  <input class="input" placeholder={tr('Procurar ajuste', 'Search settings')} aria-label={tr('Procurar ajuste', 'Search settings')} bind:value={propFilter} />
  <label class="mini"><input type="checkbox" bind:checked={onlySet} />{tr('Só os alterados', 'Only the changed ones')}</label>
  <span class="grow"></span>
  <input class="input mono np" placeholder={tr('outro ajuste', 'another setting')} aria-label={tr('Nome de outro ajuste', 'Name of another setting')} bind:value={newProp} onkeydown={(e) => e.key === 'Enter' && (e.preventDefault(), addProp())} />
  <button type="button" class="btn icon" aria-label={tr('Adicionar ajuste', 'Add setting')} disabled={!newProp.trim()} onclick={addProp}><Icon name="plus" size={14} /></button>
</div>
{#if propsBusy}<p class="none">{tr('Perguntando ao driver quais ajustes ele aceita…', 'Asking the driver which settings it accepts…')}{#if download?.total} {megabytes(download.done)} / {megabytes(download.total)}{/if}</p>
{:else if propsError}<div class="test"><Icon name="warn" size={15} />{propsError}<button type="button" class="btn sm" onclick={loadProperties}>{tr('Tentar de novo', 'Try again')}</button></div>
{:else if !shownProps.length}<p class="none">{propFilter || onlySet ? tr('Nenhum ajuste assim.', 'No setting like that.') : tr('Este driver não informa os ajustes que aceita; escreva o nome acima.', "This driver doesn't say which settings it accepts; write the name above.")}</p>{/if}
<div class="props">
  {#each shownProps as p (p.name)}
    {@const v = jdbc.properties[p.name]}
    <label class:set={v != null}>
      <span class="mono">{p.name}{#if p.required}<em>{tr('obrigatório', 'required')}</em>{/if}</span>
      {#if p.choices?.length && !secretName(p.name)}
        <select class="input mono" value={v ?? p.value ?? ''} onchange={(e) => setProp(p.name, e.currentTarget.value, p.value)}>
          {#if !p.value}<option value=""></option>{/if}
          {#each [...new Set(p.choices)] as o (o)}<option value={o}>{o}</option>{/each}
        </select>
      {:else}
        <input class="input mono" type={secretName(p.name) ? 'password' : 'text'} autocomplete="off" spellcheck="false" value={v ?? ''} placeholder={p.value ?? ''} oninput={(e) => setProp(p.name, e.currentTarget.value, null)} />
      {/if}
      {#if p.description}<small title={p.description}>{p.description}</small>{/if}
    </label>
  {/each}
</div>

<style>
  @keyframes open {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
  .test {
    margin-top: 14px;
    padding: 9px 12px;
    border-radius: 8px;
    display: flex;
    gap: 8px;
    align-items: flex-start;
    font-size: 12.5px;
    color: var(--red);
    background: color-mix(in srgb, var(--red) 9%, transparent);
    word-break: break-word;
  }
  .test :global(svg) {
    flex: none;
    margin-top: 1px;
  }
  .grow {
    flex: 1;
  }
  .mono {
    font-family: var(--mono);
  }
  .none {
    color: var(--muted);
    font-size: 13px;
    margin: 6px 0 12px;
  }
  .pbar {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 12px;
  }
  .pbar .mini {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
    color: var(--muted);
    white-space: nowrap;
  }
  .np {
    width: 170px;
  }
  .props {
    display: grid;
  }
  .props label {
    display: grid;
    grid-template-columns: minmax(150px, 2fr) 3fr;
    gap: 3px 14px;
    align-items: center;
    padding: 7px 0;
    border-top: 1px solid color-mix(in srgb, var(--line) 60%, transparent);
    font-size: 12.5px;
  }
  .props label > span {
    overflow-wrap: anywhere;
  }
  .props label.set > span {
    color: var(--accent);
  }
  .props em {
    margin-left: 8px;
    font: 11px var(--font);
    color: var(--red);
  }
  .props small {
    grid-column: 1 / -1;
    color: var(--muted);
    font-size: 11.5px;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }
</style>
