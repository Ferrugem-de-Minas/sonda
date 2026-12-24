<script lang="ts">
  /** The rows beside what was written in the file, and every line that stayed out. */
  import { locale, tr } from '../../lib/i18n';
  import { cellsOf, type Extracted, type Line } from '../../lib/extraction/extract';
  import { FIELD_TYPES, type FieldType } from '../../lib/extraction/spec';
  import type { Sheet } from '../../state/sheets.svelte';
  import Icon from '../../components/Icon.svelte';

  let { result, titles, text, reused, left = $bindable(), table = $bindable(), wish = $bindable(), exists, known, onType, onAgain }: {
    result: Extracted;
    /** The names of the columns in the file. */
    titles: string[];
    /** The file has no columns: every value comes from the whole line. */
    text: boolean;
    reused: boolean;
    /** Fields the person doesn't want, by key. */
    left: Record<string, boolean>;
    table: string;
    wish: string;
    exists: boolean;
    known: Sheet | null;
    onType: (key: string, type: FieldType) => void;
    onAgain: () => void;
  } = $props();

  const TYPE: Record<FieldType, string> = { text: tr('texto', 'text'), integer: tr('inteiro', 'integer'), decimal: tr('decimal', 'decimal'), date: tr('data', 'date'), datetime: tr('data e hora', 'date and time'), boolean: tr('sim ou não', 'yes or no') };
  const n = (x: number) => x.toLocaleString(locale);
  /** Columns of the file with data that no field uses. */
  const unused = $derived(result.unused.map((i) => titles[i]?.trim() || tr(`coluna ${i + 1}`, `column ${i + 1}`)));
  const odd = $derived(result.odd);
  const plain = $derived(result.skipped.count);
  const blanks = $derived(result.spec.fields.filter((f) => result.blanks[f.key]));
  /** The check speaks English, to Claude. */
  function said(problem: string) {
    const field = result.spec.fields.find((f) => problem.startsWith(`${f.key} `))?.name;
    if (!field) return tr('O programa não conseguiu ler a linha.', "The program couldn't read the line.");
    return / is null, but/.test(problem) ? tr(`${field}: o que está no arquivo se perderia.`, `${field}: what is in the file would be lost.`) : tr(`${field}: o resultado não é o que a linha diz.`, `${field}: the result is not what the line says.`);
  }
  const whole = (l: Line) => l.cells.filter((c) => c.trim()).join(' · ').slice(0, 600);
</script>

<div class="body scroll-thin">
  {#if reused}<p class="note"><Icon name="check" size={14} />{tr('Este formato já é conhecido: o programa guardado leu o arquivo, sem chamar o Claude.', 'This format is already known: the saved program read the file, without calling Claude.')}</p>{/if}
  <div class="sums">
    <span class="ok"><b>{n(result.count)}</b> {result.count === 1 ? tr('linha conferida', 'line checked') : tr('linhas conferidas', 'lines checked')}</span>
    {#if odd.count}<span class="bad"><b>{n(odd.count)}</b> {tr('fora, mas parecem dados', 'left out, but look like data')}</span>{/if}
    {#if plain}<span><b>{n(plain)}</b> {tr('que não são dados', 'that are not data')}</span>{/if}
    {#if result.problems.count}<span class="bad"><b>{n(result.problems.count)}</b> {tr('com problema, que ficam de fora', 'with a problem, left out')}</span>{/if}
  </div>
  <label class="name"><span>{tr('Nome da tabela', 'Name of the table')}</span><input class="input mono" bind:value={table} spellcheck="false" />
    {#if exists}<small>{known ? tr(`Troca as ${n(known.rows)} linhas que vieram de ${known.file}.`, `Replaces the ${n(known.rows)} rows that came from ${known.file}.`) : tr('Já existe: as linhas dela serão trocadas.', 'It already exists: its rows will be replaced.')}</small>{/if}
  </label>

  <div class="grid scroll-thin">
    <table>
      <thead>
        <tr>
          <th></th>
          {#each result.spec.fields as f (f.key)}
            <th class:off={left[f.key]}>
              <span class="col"><input type="checkbox" checked={!left[f.key]} onchange={(e) => (left[f.key] = !e.currentTarget.checked)} aria-label={tr(`Trazer ${f.name}`, `Bring ${f.name}`)} /><input class="input sm mono" bind:value={f.name} disabled={left[f.key]} spellcheck="false" aria-label={tr(`Nome da coluna ${f.key}`, `Name of the column ${f.key}`)} /></span>
              <select class="input sm" value={f.type} disabled={left[f.key]} onchange={(e) => onType(f.key, e.currentTarget.value as FieldType)} aria-label={tr(`Tipo de ${f.name}`, `Type of ${f.name}`)}>{#each FIELD_TYPES as t (t)}<option value={t}>{TYPE[t]}</option>{/each}</select>
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#each result.shown as s (s.at)}
          <tr>
            <td class="at" title={tr('Linha do arquivo', 'Line of the file')}>{s.line}</td>
            {#each result.spec.fields as f, k (f.key)}
              {@const v = s.row[k]}
              {@const was = cellsOf(f, s.cells)}
              <td class:off={left[f.key]}>
                <span class:null={v === null}>{v === null ? 'NULL' : f.type === 'boolean' ? (v === '1' ? tr('sim', 'yes') : tr('não', 'no')) : v}</span>
                {#if !text && was !== (v ?? '')}<small title={tr('No arquivo', 'In the file')}>{was.slice(0, 200) || '—'}</small>{/if}
              </td>
            {/each}
          </tr>
          {#if text}<tr class="whole"><td></td><td colspan={result.spec.fields.length} title={s.cells[0]}>{s.cells[0].slice(0, 400)}</td></tr>{/if}
        {/each}
      </tbody>
    </table>
  </div>
  <p class="hint">{text ? tr('Embaixo de cada linha está o que o arquivo diz. O Sonda conferiu todas assim, sem o Claude.', 'Below each row is what the file says. Sonda checked them all this way, without Claude.') : tr('Embaixo de cada valor que mudou está o que o arquivo diz. O Sonda conferiu todas as linhas assim, sem o Claude.', 'Below each value that changed is what the file says. Sonda checked every line this way, without Claude.')}</p>
  {#if unused.length}<p class="note"><Icon name="warn" size={14} />{tr(`Colunas do arquivo que não vieram: ${unused.join(', ')}.`, `Columns of the file that didn't come: ${unused.join(', ')}.`)}</p>{/if}

  {#if blanks.length}<p class="note"><Icon name="warn" size={14} />{tr(`Vazias em algumas linhas, e aqui o Sonda não sabe dizer se o texto tinha o valor: ${blanks.map((f) => `${f.name} (${n(result.blanks[f.key])})`).join(', ')}.`, `Empty in some lines, and here Sonda can't tell if the text had the value: ${blanks.map((f) => `${f.name} (${n(result.blanks[f.key])})`).join(', ')}.`)}</p>{/if}

  {#if result.problems.count}
    <details open>
      <summary>{tr(`Linhas com problema (${n(result.problems.count)})`, `Lines with a problem (${n(result.problems.count)})`)}</summary>
      <ul>{#each result.problems.list.slice(0, 50) as p (p.at)}<li><b>{p.line}</b> <span>{whole(p)}</span><small title={p.problem}>{said(p.problem)}</small></li>{/each}</ul>
    </details>
  {/if}
  {#if odd.count}
    <details open>
      <summary>{tr(`Linhas que ficaram de fora, mas parecem dados (${n(odd.count)})`, `Lines left out that look like data (${n(odd.count)})`)}</summary>
      <ul>{#each odd.list.slice(0, 50) as s (s.at)}<li><b>{s.line}</b> <span>{whole(s)}</span><small>{s.reason}</small></li>{/each}</ul>
    </details>
  {/if}
  {#if plain}
    <details>
      <summary>{tr(`Linhas que não são dados (${n(plain)})`, `Lines that are not data (${n(plain)})`)}</summary>
      <ul>{#each result.skipped.reasons.slice(0, 50) as r (r.reason)}<li><b>{n(r.count)}</b> <span>{r.reason}</span><small>{r.examples.map((x) => `${x.line}: ${whole(x)}`).join('  |  ')}</small></li>{/each}</ul>
    </details>
  {/if}
  <details>
    <summary>{tr('O programa que leu o arquivo', 'The program that read the file')}</summary>
    <pre>{result.code}</pre>
  </details>
  <div class="again">
    <input class="input" bind:value={wish} placeholder={tr('Quer mudar algo? Ex.: CPF só com números', 'Want to change something? E.g. phone with digits only')} aria-label={tr('O que mudar', 'What to change')} onkeydown={(e) => e.key === 'Enter' && wish.trim() && onAgain()} />
    <button class="btn" disabled={!wish.trim() && !result.problems.count && !odd.count} onclick={onAgain}><Icon name="sparkle" size={13} />{tr('Refazer com o Claude', 'Redo with Claude')}</button>
  </div>
</div>

<style>
  .body { display: flex; flex-direction: column; gap: 12px; overflow: auto; min-height: 0; }
  .sums { display: flex; flex-wrap: wrap; gap: 18px; font-size: 13px; color: var(--muted); }
  .sums b { color: var(--ink); font-size: 16px; }
  .sums .ok b { color: var(--green); }
  .sums .bad b { color: var(--red); }
  .name { display: flex; align-items: center; gap: 10px; font-size: 13px; }
  .name .input { width: 240px; }
  small { color: var(--muted); font-size: 12px; }
  .grid { flex: none; overflow-x: auto; border: 1px solid var(--line); border-radius: 9px; }
  table { border-collapse: collapse; font-size: 12.5px; }
  th { padding: 8px; text-align: left; vertical-align: top; font-weight: 400; border-bottom: 1px solid var(--line); }
  th .input { width: 100%; min-width: 118px; }
  .col { display: flex; align-items: center; gap: 6px; margin-bottom: 5px; }
  td { max-width: 230px; padding: 5px 10px; border-bottom: 1px solid var(--line); font-family: var(--mono); font-size: 12px; vertical-align: top; }
  td span, td small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  td small { font-size: 11px; }
  .whole td { padding-top: 0; max-width: none; color: var(--muted); font-size: 11px; white-space: nowrap; }
  tr:has(+ .whole) td { border-bottom: 0; }
  .at { color: var(--muted); text-align: right; }
  .off { opacity: 0.4; }
  .null { color: var(--muted); font-style: italic; }
  .hint { margin: 0; color: var(--muted); font-size: 12px; }
  .note { display: flex; gap: 8px; margin: 0; font-size: 13px; }
  .note :global(svg) { flex: none; margin-top: 2px; }
  summary { font-size: 13px; cursor: pointer; }
  ul { margin: 6px 0 0; padding: 0; list-style: none; max-height: 180px; overflow: auto; font-size: 12.5px; }
  li { padding: 5px 2px; border-bottom: 1px solid var(--line); }
  li small { display: block; overflow-wrap: anywhere; }
  pre { max-height: 220px; overflow: auto; margin: 6px 0 0; padding: 10px 12px; border: 1px solid var(--line); border-radius: 9px; font: 12px/1.5 var(--mono); }
  .again { display: flex; gap: 8px; }
  .again .input { flex: 1; }
</style>
