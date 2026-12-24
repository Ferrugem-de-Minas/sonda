<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { isTauri, pickFolder } from '../../api';
  import { prefs } from '../../state/prefs.svelte';
  import { brings, extensions } from '../../state/extensions.svelte';
  import type { Extension } from '../../api/generated/Extension';
  import Icon from '../../components/Icon.svelte';

  let source = $state('');
  let busy = $state('');
  let error = $state('');
  /** Waiting for a yes: what it brings is on the screen. */
  let asking = $state<string | null>(null);
  let removing = $state<string | null>(null);

  async function doing(id: string, f: () => Promise<unknown>) {
    if (busy) return;
    busy = id;
    error = '';
    try {
      await f();
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      busy = '';
    }
  }
  $effect(() => void extensions.load().catch((e) => (error = e.message)));

  const install = (from: string) =>
    doing('new', async () => {
      const e = await extensions.install(from);
      source = '';
      asking = e.problem ? null : e.id;
    });
  async function browse() {
    const f = await pickFolder();
    if (f) await install(f);
  }
  const canUpdate = (e: Extension) => !!e.source;
</script>

<p class="how">{tr('Extensões são feitas por outras pessoas e trazem comandos, temas, modelos de SQL e drivers.', 'Extensions are made by other people and bring commands, themes, SQL templates and drivers.')}</p>
<form onsubmit={(e) => (e.preventDefault(), void install(source))}>
  <input class="input mono" bind:value={source} placeholder={tr('Pasta ou endereço de um repositório Git', 'Folder or address of a Git repository')} aria-label={tr('De onde instalar', 'Where to install from')} spellcheck="false" />
  {#if isTauri && !source}<button type="button" class="btn" disabled={!!busy} onclick={browse}>{tr('Escolher pasta…', 'Choose folder…')}</button>{/if}
  <button class="btn primary" disabled={!!busy || !source.trim()}>{#if busy === 'new'}<span class="spin sm"></span>{/if}{tr('Instalar', 'Install')}</button>
</form>
{#if error}<p class="bad" role="alert"><Icon name="warn" size={14} />{error}</p>{/if}

<ul>
  {#each extensions.list as e (e.id)}
    {@const m = e.manifest}
    <li>
      <div class="line">
        <div class="t"><b>{m?.name ?? e.id}</b>{#if m} <small>{m.version}{m.author ? ` · ${m.author}` : ''}</small>{/if}
          {#if m?.description}<p>{m.description}</p>{/if}
          {#if e.problem}<p class="bad">{e.problem}</p>{/if}
        </div>
        {#if canUpdate(e)}<button class="btn sm icon ghost" disabled={!!busy} title={tr(`Instalar de novo de ${e.source}`, `Install again from ${e.source}`)} aria-label={tr(`Atualizar ${m?.name ?? e.id}`, `Update ${m?.name ?? e.id}`)} onclick={() => install(e.source)}><Icon name="refresh" size={13} /></button>{/if}
        <button class="btn sm icon ghost" disabled={!!busy} title={tr('Remover', 'Remove')} aria-label={tr(`Remover ${m?.name ?? e.id}`, `Remove ${m?.name ?? e.id}`)} onclick={() => (removing = removing === e.id ? null : e.id)}><Icon name="trash" size={13} /></button>
        <button class="switch" role="switch" aria-checked={e.enabled} aria-label={tr(`Ligar ${m?.name ?? e.id}`, `Turn on ${m?.name ?? e.id}`)} disabled={!m || !!busy} onclick={() => (e.enabled ? doing(e.id, () => extensions.turn(e.id, false)) : (asking = asking === e.id ? null : e.id))}><i></i></button>
      </div>
      {#if asking === e.id && !e.enabled && m}
        <div class="ask">
          <b>{tr(`Ligar ${m.name}?`, `Turn ${m.name} on?`)}</b>
          <ul>{#each brings(e) as b, i (i)}<li>{b}</li>{/each}</ul>
          <button class="btn primary sm" disabled={!!busy} onclick={() => doing(e.id, async () => (await extensions.turn(e.id, true), (asking = null)))}>{tr('Ligar', 'Turn on')}</button>
          <button class="btn sm ghost" onclick={() => (asking = null)}>{tr('Agora não', 'Not now')}</button>
        </div>
      {/if}
      {#if removing === e.id}
        <div class="ask">
          <b>{tr(`Remover ${m?.name ?? e.id}?`, `Remove ${m?.name ?? e.id}?`)}</b>
          <button class="btn danger sm" onclick={() => ((removing = null), void doing(e.id, async () => { await extensions.remove(e.id); if (prefs.settings.theme.startsWith(`${e.id}.`)) prefs.setSettings({ theme: 'auto' }); }))}>{tr('Remover', 'Remove')}</button>
          <button class="btn sm ghost" onclick={() => (removing = null)}>{tr('Cancelar', 'Cancel')}</button>
        </div>
      {/if}
    </li>
  {:else}{#if extensions.loaded}<li class="none">{tr('Nenhuma extensão instalada.', 'No extensions installed.')}</li>{/if}{/each}
</ul>
<p class="how">{tr('Quer fazer uma?', 'Want to make one?')} <a href="https://github.com/Ferrugem-de-Minas/sonda/blob/main/docs/extensions.md" target="_blank" rel="noreferrer">{tr('Veja como', 'See how')}</a>.</p>

<style>
  .how {
    margin: 16px 0 10px;
    color: var(--muted);
    font-size: 12.5px;
  }
  form {
    display: flex;
    gap: 8px;
  }
  form input {
    flex: 1;
  }
  ul {
    margin: 14px 0 0;
    padding: 0;
    list-style: none;
  }
  ul > li {
    padding: 11px 0;
    border-top: 1px solid var(--line);
    font-size: 13px;
  }
  .none {
    color: var(--muted);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .t {
    flex: 1;
    min-width: 0;
  }
  .t p {
    margin: 2px 0 0;
    color: var(--muted);
    font-size: 12.5px;
  }
  small {
    margin-left: 6px;
    color: var(--muted);
  }
  .bad,
  .t p.bad {
    display: flex;
    gap: 6px;
    color: var(--red);
    font-size: 12.5px;
  }
  .switch {
    flex: none;
    width: 34px;
    height: 20px;
    margin-left: 6px;
    padding: 2px;
    border: 0;
    border-radius: 10px;
    background: var(--faint);
    cursor: pointer;
  }
  .switch i {
    display: block;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    background: #fff;
    transition: transform 0.15s;
  }
  .switch[aria-checked='true'] {
    background: var(--accent);
  }
  .switch[aria-checked='true'] i {
    transform: translateX(14px);
  }
  .switch:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .switch:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .ask {
    margin-top: 9px;
    padding: 11px 13px;
    border-radius: 9px;
    background: var(--panel-2);
  }
  .ask ul {
    margin: 6px 0 11px;
  }
  .ask ul li {
    padding: 2px 0;
    border: 0;
    color: var(--ink-2);
  }
  .ask b {
    margin-right: 8px;
  }
  @media (prefers-reduced-motion: reduce) {
    .switch i {
      transition: none;
    }
  }
</style>
