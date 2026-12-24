<script lang="ts">
  import { SvelteSet } from 'svelte/reactivity';
  import { tr } from '../../lib/i18n';
  import { isTauri, pickFolder, rpc } from '../../api';
  import type { FoundConnection } from '../../api/generated/FoundConnection';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import Icon from '../../components/Icon.svelte';

  let folder = $state('');
  let list = $state<FoundConnection[] | null>(null);
  let error = $state('');
  let busy = $state(false);
  let passwords = $state(true);
  const chosen = new SvelteSet<string>();
  const usable = $derived((list ?? []).filter((c) => !c.problem));
  const withPassword = $derived((list ?? []).filter((c) => chosen.has(c.id) && c.hasPassword).length);

  async function look() {
    busy = true;
    error = '';
    try {
      list = await rpc('dbeaverConnections', { folder: folder.trim() || null });
      chosen.clear();
      for (const c of list) if (!c.problem && !connections.all.some((o) => o.name === c.name && (o.folder ?? '') === c.folder)) chosen.add(c.id);
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      busy = false;
    }
  }
  void look();

  async function browse() {
    const f = await pickFolder();
    if (f) {
      folder = f;
      await look();
    }
  }

  async function bring() {
    busy = true;
    error = '';
    try {
      const saved = await rpc('importDbeaver', { folder: folder.trim() || null, ids: [...chosen], passwords });
      await connections.load();
      ui.dialog = null;
      ui.notify(saved.length === 1 ? tr(`${saved[0].name} veio do DBeaver`, `${saved[0].name} came from DBeaver`) : tr(`${saved.length} conexões vieram do DBeaver`, `${saved.length} connections came from DBeaver`), 'ok');
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      busy = false;
    }
  }
  const toggle = (id: string) => (chosen.has(id) ? chosen.delete(id) : chosen.add(id));
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (ui.dialog = null)} />

<div class="modal-backdrop" role="presentation" onclick={() => (ui.dialog = null)}></div>
<div class="modal im" role="dialog" aria-modal="true" aria-labelledby="imtitle" style:--w="640px">
  <header>
    <h2 id="imtitle">{tr('Trazer conexões do DBeaver', 'Bring connections from DBeaver')}</h2>
    <button class="btn icon ghost" aria-label={tr('Fechar', 'Close')} onclick={() => (ui.dialog = null)}><Icon name="close" size={14} /></button>
  </header>
  {#if list?.length}
    <div class="all">
      <label><input type="checkbox" checked={usable.length > 0 && chosen.size === usable.length} indeterminate={chosen.size > 0 && chosen.size < usable.length} onchange={(e) => { const on = e.currentTarget.checked; chosen.clear(); if (on) usable.forEach((c) => chosen.add(c.id)); }} />{tr('Todas', 'All')}</label>
      <span>{chosen.size} / {list.length}</span>
    </div>
    <ul class="scroll-thin">
      {#each list as c (c.id)}
        <li class:off={!!c.problem}>
          <label>
            <input type="checkbox" disabled={!!c.problem} checked={chosen.has(c.id)} onchange={() => toggle(c.id)} />
            <span class="n">{#if c.project}<i>{c.project}: </i>{/if}{#if c.folder}<i>{c.folder} / </i>{/if}{c.name}<small>{c.problem ?? `${c.database} · ${c.address}`}</small></span>
            {#if c.hasPassword}<span title={tr('Tem senha salva', 'Has a saved password')}><Icon name="lock" size={13} /></span>{/if}
          </label>
        </li>
      {/each}
    </ul>
    <label class="pw"><input type="checkbox" bind:checked={passwords} /><span>{tr('Trazer também as senhas salvas', 'Bring the saved passwords too')}<small>{tr(`${withPassword} das escolhidas têm senha. Elas vão direto para o cofre do Sonda e nada sai deste computador.`, `${withPassword} of the chosen ones have a password. They go straight into Sonda's safe and nothing leaves this computer.`)}</small></span></label>
  {:else if list}
    <p class="empty">{tr('Não achei o DBeaver nos lugares de costume. Se ele guarda os dados em outra pasta, indique onde.', "Couldn't find DBeaver in the usual places. If it keeps its data in another folder, say where.")}</p>
  {/if}
  <div class="where">
    <input class="input mono" bind:value={folder} spellcheck="false" onkeydown={(e) => e.key === 'Enter' && look()} placeholder={tr('Outra pasta (workspace6 ou .dbeaver)', 'Another folder (workspace6 or .dbeaver)')} aria-label={tr('Pasta do DBeaver', 'DBeaver folder')} />
    <button class="btn" disabled={busy} onclick={isTauri && !folder ? browse : look}>{isTauri && !folder ? tr('Escolher…', 'Browse…') : tr('Procurar', 'Look')}</button>
  </div>
  {#if error}<p class="err">{error}</p>{/if}
  <footer>
    <button class="btn ghost" onclick={() => (ui.dialog = null)}>{tr('Cancelar', 'Cancel')}</button>
    <button class="btn primary" disabled={busy || !chosen.size} onclick={bring}>{chosen.size ? tr(`Trazer ${chosen.size}`, `Bring ${chosen.size}`) : tr('Trazer', 'Bring')}</button>
  </footer>
</div>

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin: 0 0 12px;
  }
  h2 {
    margin: 0;
    font: 600 18px var(--display);
  }
  .all {
    display: flex;
    justify-content: space-between;
    padding: 0 10px 7px;
    font-size: 12.5px;
    color: var(--muted);
  }
  label {
    display: flex;
    align-items: center;
    gap: 10px;
    cursor: pointer;
  }
  input[type='checkbox'] {
    accent-color: var(--accent);
    width: 15px;
    height: 15px;
    flex: none;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    overflow: auto;
    max-height: 46vh;
    border: 1px solid var(--line);
    border-radius: 9px;
  }
  li label {
    padding: 8px 10px;
  }
  li:hover {
    background: var(--panel-2);
  }
  li + li {
    border-top: 1px solid color-mix(in srgb, var(--line) 55%, transparent);
  }
  .n {
    flex: 1;
    font-size: 13px;
    font-weight: 600;
  }
  .n i {
    font-style: normal;
    font-weight: 400;
    color: var(--muted);
  }
  small {
    display: block;
    font-weight: 400;
    font-size: 11.5px;
    color: var(--muted);
    overflow-wrap: anywhere;
  }
  .off .n {
    color: var(--muted);
  }
  .pw {
    margin-top: 12px;
    align-items: flex-start;
    font-size: 13px;
  }
  .empty {
    color: var(--muted);
    margin: 0 0 4px;
    font-size: 13px;
  }
  .where {
    display: flex;
    gap: 8px;
    margin-top: 12px;
  }
  .where input {
    flex: 1;
  }
  .err {
    color: var(--red);
    font-size: 12.5px;
    margin: 10px 0 0;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }
</style>
