<script lang="ts">
  import { untrack } from 'svelte';
  import { openPage, saveMadeFile, isTauri } from '../../api';
  import { locale, tr } from '../../lib/i18n';
  import { assistant } from '../../state/assistant.svelte';
  import type { ReportTab } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import { reports, sourceOf } from '../../state/reports.svelte';
  import Icon from '../../components/Icon.svelte';
  import ContextMenu, { type MenuItem } from '../../components/ContextMenu.svelte';
  import { compose, contents, MAX_ROWS, personal } from '../../lib/reportPage';
  import ReportFrame from './ReportFrame.svelte';

  let { tab }: { tab: ReportTab } = $props();
  const report = $derived(reports.get(tab.report));
  const live = $derived(reports.live[tab.report]);
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  let saved = $state<string | null>(null);

  // Another page or other queries: only they ask for a reading.
  const asked = $derived(report && sourceOf(report));
  $effect(() => {
    untrack(() => {
      if (asked && (live?.of !== asked || live.error)) void reports.refresh(tab.report);
    });
    void asked;
  });
  $effect(() => {
    if (report) tab.title = report.name;
  });

  function save() {
    if (!report || !live?.data) return;
    const { name, html } = report;
    const data = $state.snapshot(live.data);
    const who = personal(data);
    ui.confirm({
      title: tr('Salvar o relatório num arquivo?', 'Save the report to a file?'),
      body:
        tr('Quem receber o arquivo consegue ler tudo o que está nele, mesmo o que não aparece na página. Vão estes dados:', 'Whoever gets the file can read everything in it, even what the page does not show. This data goes along:') +
        (who.length ? tr(` Atenção: ${who.join(', ')} ${who.length === 1 ? 'parece ter dado pessoal ou segredo' : 'parecem ter dados pessoais ou segredos'}.`, ` Careful: ${who.join(', ')} may hold personal data or secrets.`) : ''),
      sql: contents(data).join('\n'),
      buttons: [
        {
          label: tr('Salvar HTML', 'Save HTML'),
          tone: 'primary',
          action: async () => {
            try {
              const file = `${name.replace(/[\\/:*?"<>|]+/g, ' ').trim() || tr('relatório', 'report')}.html`;
              saved = await saveMadeFile({ text: compose(html, name, data, true) }, file, 'HTML');
            } catch (e) {
              ui.notify(String((e as Error).message ?? e), 'error');
            }
          },
        },
      ],
    });
  }
  function more(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    menu = { x: r.left, y: r.bottom + 4, items: [{ label: tr('Consultas…', 'Queries…'), icon: 'sql', action: () => (ui.dialog = { kind: 'reportQueries', report: tab.report }) }, { label: tr('Renomear…', 'Rename…'), icon: 'edit', action: rename }, { label: tr('Excluir…', 'Delete…'), icon: 'trash', danger: true, action: remove }] };
  }
  function rename() {
    if (!report) return;
    const { id, name } = report;
    ui.confirm({ title: tr('Renomear relatório', 'Rename report'), body: '', input: { label: tr('Nome', 'Name'), value: name }, buttons: [{ label: tr('Renomear', 'Rename'), tone: 'primary', action: (n) => reports.rename(id, n) }] });
  }
  function remove() {
    if (!report) return;
    const { id, name } = report;
    ui.confirm({ title: tr(`Excluir o relatório ${name}?`, `Delete the report ${name}?`), body: tr('Os arquivos já salvos continuam onde estão, e os bancos não mudam.', 'Files already saved stay where they are, and the databases do not change.'), buttons: [{ label: tr('Excluir', 'Delete'), tone: 'danger', action: () => (reports.remove(id), workspace.closeTab(tab.id)) }] });
  }
</script>

{#if report}
  <div class="report">
    <header>
      <b>{report.name}</b>
      <span class="when">{live?.data ? tr(`números de ${new Date(live.data.updatedAt).toLocaleString(locale, { dateStyle: 'short', timeStyle: 'short' })}`, `numbers from ${new Date(live.data.updatedAt).toLocaleString(locale, { dateStyle: 'short', timeStyle: 'short' })}`) : ''}</span>
      <span class="grow"></span>
      <button class="btn sm" disabled={live?.loading} onclick={() => reports.refresh(tab.report)}>{#if live?.loading}<span class="spin sm"></span>{:else}<Icon name="refresh" size={13} />{/if}{tr('Atualizar números', 'Update numbers')}</button>
      <button class="btn sm primary" disabled={!live?.data} onclick={save}><Icon name="save" size={13} />{tr('Salvar HTML', 'Save HTML')}</button>
      <button class="btn sm ghost" onclick={() => assistant.changeReport(tab.report)}><Icon name="sparkle" size={13} />{tr('Pedir mudança', 'Ask for a change')}</button>
      <button class="btn sm icon ghost" aria-label={tr('Mais opções', 'More options')} onclick={more}><Icon name="dots" size={14} /></button>
    </header>
    {#if live?.error}<p class="note bad" role="alert"><Icon name="warn" size={14} />{live.data ? tr('Os números não foram atualizados.', "The numbers weren't updated.") : tr('Não deu para ler os números.', "Couldn't read the numbers.")} {live.error}</p>{/if}
    {#if live?.said && !live.said.ok}<p class="note bad" role="alert"><Icon name="warn" size={14} />{tr('A página tem um erro e pode estar incompleta:', 'The page has an error and may be incomplete:')} {live.said.text}</p>{/if}
    {#if live?.cut.length}<p class="note"><Icon name="info" size={14} />{tr(`Só as primeiras ${MAX_ROWS.toLocaleString(locale)} linhas entraram em: ${live.cut.join(', ')}.`, `Only the first ${MAX_ROWS.toLocaleString(locale)} rows went into: ${live.cut.join(', ')}.`)}</p>{/if}
    {#if saved}
      <p class="note ok"><Icon name="check" size={14} /><span>{tr('Salvo em', 'Saved to')} <span class="mono">{saved}</span>. {tr('Para PDF, abra no navegador e clique em “Salvar em PDF”.', 'For a PDF, open it in the browser and click “Save as PDF”.')}</span>
        {#if isTauri}<button class="btn sm" onclick={() => openPage(saved!).catch((e) => ui.notify(String(e), 'error'))}>{tr('Abrir no navegador', 'Open in the browser')}</button>{/if}
        <button class="btn sm icon ghost" aria-label={tr('Fechar aviso', 'Close notice')} onclick={() => (saved = null)}><Icon name="close" size={12} /></button>
      </p>
    {/if}
    <div class="frame">
      {#if live?.page}
        {#key live.page}
          <ReportFrame page={live.page} title={report.name} onsaid={(ok, text) => {
            // The first error tells more than the ones it causes, or than the end of the loading.
            if (live && (!live.said || (live.said.ok && !ok))) live.said = { ok, text };
          }} />
        {/key}
      {:else if live?.loading}<div class="wait"><span class="spin"></span></div>{/if}
    </div>
  </div>
{/if}
{#if menu}<ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />{/if}

<style>
  .report { display: flex; flex-direction: column; height: 100%; min-height: 0; }
  header { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 9px 14px; border-bottom: 1px solid var(--line); }
  header b { font: 600 15px var(--display); }
  .when { font-size: 12px; color: var(--muted); }
  .grow { flex: 1; }
  .note { display: flex; align-items: center; gap: 8px; margin: 0; padding: 8px 14px; font-size: 13px; color: var(--ink-2); background: var(--panel); border-bottom: 1px solid var(--line); overflow-wrap: anywhere; user-select: text; }
  .note.bad { color: var(--red); }
  .note.ok > :global(svg) { color: var(--green); }
  .note > span:not(.mono) { flex: 1; }
  .frame { flex: 1; min-height: 0; }
  .wait { display: grid; place-items: center; height: 100%; }
</style>
