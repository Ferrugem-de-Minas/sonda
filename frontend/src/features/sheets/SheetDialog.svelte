<script lang="ts">
  /** From a file to a table: what Claude will see, its work, and the result to check before it is kept. */
  import { onDestroy } from 'svelte';
  import { locale, tr } from '../../lib/i18n';
  import { personalIn } from '../../lib/extraction/personal';
  import { apply, extract, isStopped, type Extracted } from '../../lib/extraction/extract';
  import { headerAt } from '../../lib/extraction/header';
  import { signature, type Block } from '../../lib/extraction/source';
  import { cleanName, type FieldType, type Spec } from '../../lib/extraction/spec';
  import { pickFile } from '../../api';
  import { assistant } from '../../state/assistant.svelte';
  import { loader } from '../../state/loader.svelte';
  import { inputOf, OpenFile, SHEET_FILES, sheets, type Input } from '../../state/sheets.svelte';
  import { ui } from '../../state/ui.svelte';
  import { workspace } from '../../state/workspace.svelte';
  import Icon from '../../components/Icon.svelte';
  import FileStep from './FileStep.svelte';
  import ReviewStep from './ReviewStep.svelte';

  let { given }: { given?: File } = $props();

  let file = $state.raw<OpenFile | null>(null);
  let first = $state.raw<Block | null>(null);
  let wish = $state('');
  let hide = $state(true);
  let result = $state<Extracted | null>(null);
  /** The program was kept from another file of the same format. */
  let reused = $state(false);
  let left = $state<Record<string, boolean>>({});
  let table = $state('');
  let taken = $state<string[]>([]);
  let step = $state<{ what: 'opening' | 'reading' | 'asking' | 'checking' | 'saving'; attempt: number; done: number } | null>(null);
  /** Set while there is something to interrupt. */
  let stop = $state<(() => void) | null>(null);
  let stopped = false;
  let error = $state<string | null>(null);
  const busy = $derived(!!step);

  const rows = $derived(first?.rows ?? []);
  const header = $derived(file?.kind === 'text' ? -1 : headerAt(rows));
  const personal = $derived(personalIn(rows));
  const mark = $derived(file ? signature(file.kind, rows) : null);

  // svelte-ignore state_referenced_locally
  if (given) void open(inputOf(given));
  void sheets.tables().then((t) => (taken = t), () => {});
  onDestroy(() => {
    file?.close();
    void result?.sink.drop().catch(() => {});
  });

  const said = (e: unknown) => String((e as Error).message ?? e);
  async function choose() {
    const f = await pickFile(SHEET_FILES);
    if (f) await open(inputOf(f));
  }
  async function forget() {
    const old = result;
    result = null;
    await old?.sink.drop().catch(() => {});
  }
  const work = (what: NonNullable<typeof step>['what'], attempt = 1, done = 0) => (step = { what, attempt, done });
  const tools = async () => ({ sink: await sheets.stages(), onStep: work, stopped: () => stopped });
  /** What runs with a button to interrupt it. */
  async function stoppable(run: () => Promise<void>) {
    stopped = false;
    stop = () => (stopped = true);
    error = null;
    try {
      await run();
    } catch (e) {
      error = stopped ? null : said(e);
    } finally {
      step = stop = null;
    }
  }

  async function open(f: Input) {
    await forget();
    error = null;
    work('opening');
    try {
      const opened = await OpenFile.open(f, null, (done) => work('opening', 1, done));
      file?.close();
      await read(opened);
    } catch (e) {
      error = said(e);
    } finally {
      step = null;
    }
  }
  async function pick(sheet: string) {
    error = null;
    work('opening');
    try {
      if (file) await read(await file.pick(sheet));
    } catch (e) {
      error = said(e);
    } finally {
      step = null;
    }
  }
  async function read(f: OpenFile) {
    for await (const b of f.blocks()) {
      first = b;
      break;
    }
    file = f;
    // The format is known: its program does the work again, without Claude.
    const before = sheets.known(mark);
    if (!before) return;
    await stoppable(async () => {
      work('checking');
      const { result: e } = await apply(f, before.spec, before.code, await tools()).catch((x) => {
        if (isStopped(x)) throw x;
        return { result: null };
      });
      // The program no longer serves: Claude writes another.
      if (!e?.count) return void (await e?.sink.drop());
      result = e;
      reused = true;
      table = before.table;
      left = {};
    });
  }

  const prepare = (fixed = false) =>
    stoppable(async () => {
      if (!file) return;
      const spec = fixed && result ? ($state.snapshot(result.spec) as Spec) : undefined;
      const e = await extract(
        { file: file.name, source: file, wish, hide, fixed: spec, language: tr('Brazilian Portuguese', 'English') },
        { ...(await tools()), ask: (p) => assistant.writeProgram(p, (s) => (stop = () => ((stopped = true), s()))) },
      );
      const again = !!result;
      await forget();
      if (!again) {
        const name = cleanName(e.spec.table) || cleanName(file.name.replace(/\.[^.]+$/, '')) || 'data';
        table = name;
        for (let i = 2; taken.includes(table); i++) table = `${name}_${i}`;
        left = {};
      }
      result = e;
      reused = false;
    });

  const name = $derived(cleanName(table));
  const fields = $derived(result?.spec.fields.filter((f) => !left[f.key]) ?? []);
  const problem = $derived.by(() => {
    if (!result) return null;
    if (!name) return tr('Dê um nome à tabela.', 'Give the table a name.');
    if (!fields.length) return tr('Deixe ao menos uma coluna.', 'Leave at least one column.');
    const names = fields.map((f) => cleanName(f.name));
    if (names.some((n) => !n)) return tr('Há uma coluna sem nome.', 'There is a column without a name.');
    const twice = names.find((n, i) => names.indexOf(n) !== i);
    return twice ? tr(`A coluna ${twice} aparece duas vezes.`, `The column ${twice} appears twice.`) : null;
  });

  async function save() {
    if (!result || !file || problem) return;
    error = null;
    work('saving');
    try {
      const kept = fields.map((f) => ({ ...$state.snapshot(f), name: cleanName(f.name) }));
      const t = await sheets.keep(result, kept, name, { file: file.name, signature: mark });
      result = null;
      workspace.openTable(t.connId, t.schema, t.table, 'table');
      const tab = workspace.tabs.find((x) => x.kind === 'table' && x.connId === t.connId && x.name === t.table);
      // It may have been open with the rows of the file before.
      if (tab?.kind === 'table') void loader.refreshTable(tab);
      ui.dialog = { kind: 'cross', table: t.table };
    } catch (e) {
      error = said(e);
    } finally {
      step = null;
    }
  }
  const retype = async (key: string, type: FieldType) => {
    const f = result?.spec.fields.find((x) => x.key === key);
    if (!f) return;
    const was = f.type;
    f.type = type;
    await prepare(true);
    // Stopped or refused: the rows are still the ones from before.
    const now = result?.spec.fields.find((x) => x.key === key);
    if (now === f) f.type = was;
  };
  const close = () => !busy && (ui.dialog = null);
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && close()} />
<div class="modal-backdrop" role="presentation" onclick={close}></div>
<div class="modal sheet" role="dialog" aria-modal="true" aria-labelledby="shtitle" style:--w="980px">
  <header>
    <h2 id="shtitle"><Icon name="table" size={16} /> {tr('Arquivo para tabela', 'File to table')}</h2>
    {#if file}<span class="where mono">{file.name}</span>{/if}
    <button class="btn icon ghost sm x" aria-label={tr('Fechar', 'Close')} onclick={close} disabled={busy}><Icon name="close" size={14} /></button>
  </header>

  {#if step}
    <div class="working" role="status">
      <span class="spin"></span>
      <div>
        <b>
          {#if step.what === 'asking'}{step.attempt === 1 ? tr('O Claude está escrevendo o programa que lê este arquivo…', 'Claude is writing the program that reads this file…') : tr(`O Claude está corrigindo o programa (tentativa ${step.attempt})…`, `Claude is correcting the program (attempt ${step.attempt})…`)}
          {:else if step.what === 'opening'}{tr('Abrindo o arquivo…', 'Opening the file…')}
          {:else if step.what === 'reading'}{tr('Escolhendo as linhas de exemplo…', 'Choosing the sample lines…')}
          {:else if step.what === 'checking'}{tr('Conferindo cada linha com o arquivo…', 'Checking each line against the file…')}
          {:else}{tr('Guardando a tabela…', 'Saving the table…')}{/if}
          {#if step.done > 0 && step.done < 1}{step.done.toLocaleString(locale, { style: 'percent' })}{/if}
        </b>
        <small>{tr('O programa roda isolado, sem rede nem acesso aos seus arquivos.', 'The program runs isolated, with no network or access to your files.')}</small>
      </div>
      {#if stop}<button class="btn sm" onclick={() => stop?.()}>{tr('Parar', 'Stop')}</button>{/if}
    </div>
  {:else if result && file}
    <ReviewStep {result} titles={header < 0 ? [] : rows[header]} text={file.kind === 'text'} {reused} bind:left bind:table bind:wish exists={taken.includes(name)} known={sheets.get(name)} onType={retype} onAgain={() => prepare()} />
  {:else}
    <FileStep info={file?.info ?? null} {first} {header} {personal} bind:wish bind:hide onFile={(f) => open(inputOf(f))} onChoose={choose} onSheet={pick} />
  {/if}

  {#if error}<p class="err" role="alert"><Icon name="warn" size={14} />{error}</p>{/if}
  {#if !step && file}
    <footer>
      <span class="muted">{problem ?? ''}</span>
      {#if result}
        <button class="btn ghost" onclick={() => ((error = null), forget())}>{tr('Voltar', 'Back')}</button>
        <button class="btn primary" disabled={!!problem} onclick={save}><Icon name="check" size={13} />{taken.includes(name) ? tr(`Atualizar ${name}`, `Update ${name}`) : tr('Criar a tabela', 'Create the table')}</button>
      {:else}
        <button class="btn ghost" onclick={choose}>{tr('Trocar arquivo', 'Change file')}</button>
        <button class="btn primary" onclick={() => prepare()}><Icon name="sparkle" size={13} />{tr('Preparar com o Claude', 'Prepare with Claude')}</button>
      {/if}
    </footer>
  {/if}
</div>

<style>
  .sheet { top: 50%; gap: 14px; }
  header { display: flex; align-items: center; gap: 12px; }
  h2 { display: flex; align-items: center; gap: 8px; margin: 0; }
  .where { flex: 1; min-width: 0; color: var(--muted); font-size: 12.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .x { margin-left: auto; }
  .working { display: flex; align-items: center; gap: 14px; padding: 42px 20px; }
  .working div { flex: 1; }
  .working small { display: block; margin-top: 3px; color: var(--muted); font-size: 12.5px; }
  .err { display: flex; gap: 8px; margin: 0; color: var(--red); font-size: 13px; overflow-wrap: anywhere; }
  .err :global(svg) { flex: none; margin-top: 2px; }
  footer { display: flex; align-items: center; gap: 8px; }
  .muted { flex: 1; color: var(--muted); font-size: 12.5px; }
</style>
