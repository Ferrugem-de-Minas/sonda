<script lang="ts">
  /** The folders and notes that teach the assistant about a database. What is typed stays while the person looks at the conversation. */
  import { tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import { isTauri, pickFolder } from '../../api';
  import Icon from '../../components/Icon.svelte';

  let { connId, open, onClose }: { connId: string; open: boolean; onClose: () => void } = $props();

  const conn = $derived(connections.get(connId));
  /** The databases that this connection joins. */
  const joined = $derived((conn?.jdbc?.sources ?? []).map((s) => connections.get(s.connectionId)?.name).filter((n) => !!n) as string[]);

  let folders = $state<string[]>([]);
  let notes = $state('');
  let typedFolder = $state('');
  let savedKnow = $state('');
  let saving = $state(false);
  let knowError = $state<string | null>(null);
  const knowDirty = $derived(JSON.stringify({ folders, notes }) !== savedKnow);

  $effect(() => {
    const id = connId;
    void assistant.loadKnowledge(id).then((k) => {
      if (id !== connId) return;
      folders = [...k.folders];
      notes = k.notes;
      savedKnow = JSON.stringify({ folders, notes });
    });
  });

  async function addFolder() {
    if (isTauri) {
      const p = await pickFolder();
      if (p && !folders.includes(p)) folders = [...folders, p];
    } else if (typedFolder.trim()) {
      if (!folders.includes(typedFolder.trim())) folders = [...folders, typedFolder.trim()];
      typedFolder = '';
    }
  }

  async function saveKnowledge() {
    saving = true;
    knowError = null;
    try {
      await assistant.saveKnowledge(connId, { folders, notes });
      const k = assistant.knowledge[connId];
      folders = [...k.folders];
      notes = k.notes;
      savedKnow = JSON.stringify({ folders, notes });
      ui.notify(tr('Conhecimento guardado. Vale para as próximas conversas.', 'Knowledge saved. It applies to the next conversations.'), 'ok');
    } catch (e) {
      knowError = String((e as Error).message ?? e);
    } finally {
      saving = false;
    }
  }
</script>

{#if open}
  <div class="pane scroll-thin">
    <h3>{tr('Conhecimento de', 'Knowledge about')} {conn?.name}</h3>
    <p class="muted">{tr('A IA lê estas pastas para entender de onde os dados vêm e o que significam, por exemplo o código que carrega o banco. Ela só lê: não altera arquivos nem o banco.', "The AI reads these folders to understand where the data comes from and what it means, for example the code that loads the database. It only reads: it doesn't change files or the database.")}</p>
    {#if joined.length}<p class="muted">{tr(`Esta conexão junta ${joined.join(', ')}. O conhecimento de cada um já vale aqui; escreva só o que é da junção, como a coluna que liga um ao outro.`, `This connection joins ${joined.join(', ')}. What you wrote about each one already applies here; write only what is about joining them, such as the column that links one to the other.`)}</p>{/if}
    <div class="folders">
      {#each folders as f (f)}
        <div class="folder">
          <Icon name="folder" size={14} />
          <span class="path" title={f}><span dir="ltr">{f}</span></span>
          <button class="btn icon sm ghost" aria-label={tr(`Tirar a pasta ${f}`, `Remove the folder ${f}`)} onclick={() => (folders = folders.filter((x) => x !== f))}><Icon name="close" size={12} /></button>
        </div>
      {:else}
        <p class="empty">{tr('Nenhuma pasta ainda.', 'No folders yet.')}</p>
      {/each}
    </div>
    {#if isTauri}
      <button class="btn sm" onclick={addFolder}><Icon name="plus" size={13} />{tr('Adicionar pasta', 'Add folder')}</button>
    {:else}
      <form class="addrow" onsubmit={(e) => (e.preventDefault(), addFolder())}>
        <input class="input sm mono" bind:value={typedFolder} placeholder={tr('/caminho/da/pasta no servidor do Sonda', '/path/to/folder on the Sonda server')} spellcheck="false" />
        <button class="btn sm" disabled={!typedFolder.trim()}>{tr('Adicionar', 'Add')}</button>
      </form>
    {/if}
    <label class="notes">
      <span>{tr('Notas sobre este banco', 'Notes about this database')}</span>
      <textarea class="input" rows="6" bind:value={notes} placeholder={tr('Ex.: as tabelas fato_* são recarregadas toda noite pelo job em etl/carga.py; valores em centavos; datas em UTC.', 'E.g. the fact_* tables are reloaded every night by the job in etl/load.py; amounts in cents; dates in UTC.')}></textarea>
    </label>
    {#if knowError}<p class="err">{knowError}</p>{/if}
    <div class="row end">
      <button class="btn sm ghost" onclick={onClose}>{tr('Voltar', 'Back')}</button>
      <button class="btn sm primary" onclick={saveKnowledge} disabled={!knowDirty || saving}>{saving ? tr('Guardando…', 'Saving…') : tr('Guardar', 'Save')}</button>
    </div>
  </div>
{/if}

<style>
  .row {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .row.end {
    justify-content: flex-end;
    margin-top: 12px;
  }
  .pane {
    flex: 1;
    overflow: auto;
    padding: 14px 14px 18px;
    font-size: 12.5px;
  }
  .pane h3 {
    margin: 0 0 6px;
    font-size: 13.5px;
  }
  .muted {
    color: var(--muted);
    line-height: 1.5;
    margin: 0 0 10px;
  }
  .mono {
    font-family: var(--mono);
  }
  .err {
    color: var(--red);
    margin: 6px 0;
  }
  .folders {
    display: grid;
    gap: 4px;
    margin-bottom: 8px;
  }
  .folder {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 4px 4px 4px 9px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--panel-2);
    color: var(--muted);
  }
  .path {
    flex: 1;
    min-width: 0;
    font: 12px var(--mono);
    color: var(--ink);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    direction: rtl;
    text-align: left;
  }
  .empty {
    color: var(--faint);
    margin: 0 0 4px;
  }
  .addrow {
    display: flex;
    gap: 6px;
  }
  .addrow .input {
    flex: 1;
  }
  .notes {
    display: grid;
    gap: 5px;
    margin-top: 14px;
    color: var(--muted);
  }
  .notes textarea {
    resize: vertical;
    min-height: 110px;
    height: auto;
    padding: 8px 10px;
    font: 12.5px/1.5 var(--font);
  }
</style>
