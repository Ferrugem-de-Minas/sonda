<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { inStyle, reportStyles } from '../../lib/reportPage';
  import { assistant } from '../../state/assistant.svelte';
  import { connections } from '../../state/connections.svelte';
  import { ui } from '../../state/ui.svelte';
  import { nameOf, type ReportQuery } from '../../state/reports.svelte';
  import Icon from '../../components/Icon.svelte';
  import { candidates, describe, personalIn, readAll, SAMPLE, unique, type Pick } from './given';

  let { connId, picks }: { connId: string; picks: ReportQuery[] } = $props();
  // svelte-ignore state_referenced_locally
  const first: Pick[] = picks.map((q, i) => ({ key: `given:${i}`, group: tr('Escolhidas', 'Chosen'), title: q.title ?? q.name, connId: q.connId, schema: q.schema, sql: q.sql }));
  let list = $state<Pick[]>(first);
  let chosen = $state<string[]>(first.map((p) => p.key));
  let titles = $state<Record<string, string>>({});
  let mine = $state(true);
  let looking = $state(true);
  let filter = $state('');
  let what = $state('');
  let style = $state('');
  let sample = $state(true);
  let step = $state<string | null>(null);
  let error = $state<string | null>(null);
  /** Columns that look personal, about to go to Claude. */
  let careful = $state<string[]>([]);

  // svelte-ignore state_referenced_locally
  candidates(connId).then((found) => {
    list = unique([...first, ...found]);
    if (!list.length) mine = false;
    looking = false;
  });
  const shown = $derived(list.filter((p) => chosen.includes(p.key) || `${p.title} ${p.sql} ${p.group}`.toLowerCase().includes(filter.trim().toLowerCase())));
  const ready = $derived(!step && (mine ? chosen.length > 0 : !!what.trim()));
  const line = (sql: string) => sql.replace(/--[^\n]*|\/\*[\s\S]*?\*\//g, ' ').replace(/\s+/g, ' ').trim();
  const toggle = (k: string) => {
    chosen = chosen.includes(k) ? chosen.filter((x) => x !== k) : [...chosen, k];
    careful = [];
  };

  async function ask() {
    if (!ready) return;
    const text = what.trim();
    if (!mine) {
      ui.dialog = null;
      return assistant.askReport(connId, tr(`Faça um relatório em página HTML para apresentar: ${text}`, `Make a report as an HTML page to present: ${text}`) + inStyle(style));
    }
    error = null;
    const names: string[] = [];
    const queries: ReportQuery[] = chosen.map((k) => {
      const p = list.find((x) => x.key === k)!;
      const title = (titles[k] ?? p.title).trim() || p.title;
      const name = nameOf(title, names);
      names.push(name);
      return { name, title, connId: p.connId, schema: p.schema, sql: p.sql };
    });
    try {
      const reads = await readAll(queries, (q) => (step = q.title!));
      const who = sample ? personalIn(reads) : [];
      if (who.length && !careful.length) return void (careful = who);
      const head = tr('Faça um relatório em página HTML para apresentar, com as minhas consultas', 'Make a report as an HTML page to present, with my queries') + (text ? `: ${text}` : '.') + inStyle(style);
      const said = `${head}\n\n${queries.map((q) => `- ${q.title}`).join('\n')}\n\n${sample ? tr(`Foram o SQL, as colunas e até ${SAMPLE} linhas de cada uma.`, `The SQL, the columns and up to ${SAMPLE} rows of each were sent.`) : tr('Foram só o SQL e as colunas, sem nenhuma linha.', 'Only the SQL and the columns were sent, with no rows.')}`;
      ui.dialog = null;
      assistant.askReport(queries[0].connId, said, { prompt: `${head}\n\n${describe(reads, sample)}`, given: { queries } });
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      step = null;
    }
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !step && (ui.dialog = null)} />
<div class="modal-backdrop" role="presentation" onclick={() => !step && (ui.dialog = null)}></div>
<div class="modal" role="dialog" aria-modal="true" aria-labelledby="rptitle" style:--w="680px">
  <form onsubmit={(e) => (e.preventDefault(), void ask())}>
    <h2 id="rptitle">{tr('Novo relatório', 'New report')}</h2>
    <div class="from" role="tablist">
      <button type="button" role="tab" aria-selected={mine} class:on={mine} onclick={() => (mine = true)}><b>{tr('Com as minhas consultas', 'With my queries')}</b><small>{tr('o Claude só desenha; o seu SQL não muda', "Claude only designs; your SQL doesn't change")}</small></button>
      <button type="button" role="tab" aria-selected={!mine} class:on={!mine} onclick={() => (mine = false)}><b>{tr('O Claude escreve as consultas', 'Claude writes the queries')}</b><small>{tr(`lendo ${connections.get(connId)?.name ?? ''}`, `reading ${connections.get(connId)?.name ?? ''}`)}</small></button>
    </div>
    {#if mine}
      {#if list.length > 8}<input class="input" bind:value={filter} placeholder={tr('Filtrar consultas', 'Filter queries')} aria-label={tr('Filtrar consultas', 'Filter queries')} />{/if}
      <div class="list scroll-thin">
        {#each shown as p, i (p.key)}
          {@const on = chosen.includes(p.key)}
          {#if p.group !== shown[i - 1]?.group}<h3>{p.group}</h3>{/if}
          <div class="q" class:on>
            <input type="checkbox" checked={on} onchange={() => toggle(p.key)} aria-label={p.title} />
            <div>
              {#if on}<input class="input sm" value={titles[p.key] ?? p.title} oninput={(e) => (titles[p.key] = e.currentTarget.value)} aria-label={tr('O que a consulta mostra', 'What the query shows')} title={tr('Diga o que a consulta mostra: é assim que o Claude entende os números', 'Say what the query shows: it is how Claude understands the numbers')} />
              {:else}<button type="button" class="name" onclick={() => toggle(p.key)}>{p.title}</button>{/if}
              <small title={p.sql}>{connections.get(p.connId)?.name} · <span class="mono">{line(p.sql)}</span></small>
            </div>
          </div>
        {:else}
          <p class="none">{looking ? tr('Procurando as suas consultas…', 'Looking for your queries…') : filter ? tr('Nenhuma consulta com esse texto.', 'No query with that text.') : tr('Nenhuma consulta que só lê nos editores abertos, nos painéis ou nos scripts salvos. Escreva uma no editor e volte aqui.', 'No query that only reads in the open editors, dashboards or saved scripts. Write one in the editor and come back.')}</p>
        {/each}
      </div>
    {/if}
    <label class="fld">
      <span>{mine ? tr('Para quem é e o que destacar (opcional)', 'Who it is for and what to highlight (optional)') : tr('O que o relatório deve mostrar', 'What the report should show')}</span>
      <textarea class="input" rows={mine ? 2 : 4} bind:value={what} onkeydown={(e) => e.key === 'Enter' && (e.ctrlKey || e.metaKey) && (e.preventDefault(), void ask())}></textarea>
    </label>
    <div class="row">
      <label class="fld"><span>{tr('Estilo', 'Style')}</span>
        <select class="input" bind:value={style}>
          <option value="">{tr('Claude escolhe', 'Claude picks')}</option>
          {#each reportStyles() as s (s.id)}<option value={s.id}>{s.label}: {s.hint}</option>{/each}
        </select>
      </label>
      {#if mine}<label class="send"><input type="checkbox" bind:checked={sample} onchange={() => (careful = [])} /><span>{tr(`Mostrar até ${SAMPLE} linhas ao Claude`, `Show Claude up to ${SAMPLE} rows`)}<small>{tr('Sem isso, vão só o SQL e as colunas.', 'Without it, only the SQL and the columns go.')}</small></span></label>{/if}
    </div>
    {#if careful.length}<p class="note" role="alert"><Icon name="warn" size={14} />{tr(`Parece haver dado pessoal ou segredo em ${careful.join(', ')}. Desmarque as linhas de exemplo, ou envie assim mesmo.`, `There may be personal data or secrets in ${careful.join(', ')}. Turn the sample rows off, or send it anyway.`)}</p>{/if}
    {#if error}<p class="note bad" role="alert"><Icon name="warn" size={14} />{error}</p>{/if}
    <div class="actions">
      <button type="button" class="btn ghost" disabled={!!step} onclick={() => (ui.dialog = null)}>{tr('Cancelar', 'Cancel')}</button>
      <button type="submit" class="btn primary" disabled={!ready}>{#if step}<span class="spin sm"></span>{tr(`Lendo ${step}…`, `Reading ${step}…`)}{:else if careful.length}{tr('Enviar assim mesmo', 'Send anyway')}{:else}{tr('Pedir ao Claude', 'Ask Claude')}{/if}</button>
    </div>
  </form>
</div>

<style>
  form { display: flex; flex-direction: column; gap: 12px; }
  .from { display: grid; grid-template-columns: 1fr 1fr; gap: 8px; }
  .from button { padding: 9px 12px; border: 1px solid var(--line); border-radius: 9px; background: none; color: var(--ink); text-align: left; cursor: pointer; }
  .from button.on { border-color: var(--accent); background: var(--accent-soft); }
  .from b { font-weight: 600; font-size: 13.5px; }
  small { display: block; color: var(--muted); font-size: 12px; }
  .list { max-height: min(34vh, 320px); overflow: auto; border: 1px solid var(--line); border-radius: 9px; padding: 4px 0; }
  h3 { margin: 8px 12px 4px; font: 600 12px var(--display); color: var(--muted); }
  .q { display: flex; align-items: flex-start; gap: 10px; padding: 6px 12px; }
  .q > input { margin-top: 4px; }
  .q.on { background: var(--accent-soft); }
  .q > div { flex: 1; min-width: 0; }
  .q small { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .q .input { width: 100%; margin-bottom: 3px; }
  .name { padding: 0; border: 0; background: none; color: var(--ink); font: inherit; font-size: 13.5px; text-align: left; cursor: pointer; }
  .none { margin: 0; padding: 14px; color: var(--muted); font-size: 13px; }
  .fld { display: flex; flex-direction: column; gap: 5px; font-size: 12.5px; color: var(--muted); }
  .fld .input { width: 100%; }
  textarea { resize: vertical; line-height: 1.5; }
  .row { display: grid; grid-template-columns: 1fr 1fr; gap: 16px; align-items: end; }
  .send { display: flex; gap: 9px; align-items: flex-start; font-size: 13px; }
  .note { display: flex; gap: 8px; margin: 0; font-size: 13px; color: var(--ink-2); }
  .note :global(svg) { flex: none; margin-top: 2px; }
  .note.bad { color: var(--red); overflow-wrap: anywhere; }
  .actions { margin-top: 0; }
</style>
