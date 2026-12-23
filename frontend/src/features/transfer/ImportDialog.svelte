<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { app } from '../../state/app.svelte';
  import { rpc, pickFile, decodeText } from '../../api';
  import type { CsvPreview } from '../../api/generated/CsvPreview';
  import type { TransferResult } from '../../api/generated/TransferResult';
  import type { TableDetails } from '../../api/generated/TableDetails';
  import { COLUMN_TYPES } from '../../lib/dialects.svelte';
  import Icon from '../../components/Icon.svelte';

  let { connId, schema, table }: { connId: string; schema: string; table: string | null } = $props();

  const conn = $derived(app.conn(connId));
  const driver = $derived(conn?.driver ?? 'postgres');
  // svelte-ignore state_referenced_locally
  const existing = table;

  const ACCEPT = '.csv,.tsv,.txt,.json,.jsonl,.ndjson,.xlsx,.xlsm,.xls,.xlsb,.ods,text/csv,text/plain,application/json';
  /** What the file is: CSV is read as text; JSON and spreadsheets become CSV first. */
  type Source = 'csv' | 'json' | 'excel';
  function sourceOf(name: string): Source {
    if (/\.(json|jsonl|ndjson)$/i.test(name)) return 'json';
    if (/\.(xlsx|xlsm|xls|xlsb|ods)$/i.test(name)) return 'excel';
    return 'csv';
  }
  let file = $state<{ name: string; size: number; bytes: ArrayBuffer } | null>(null);
  const source = $derived<Source>(file ? sourceOf(file.name) : 'csv');
  let sheets = $state<string[]>([]);
  let sheet = $state('');
  let note = $state<string | null>(null);
  let encoding = $state<'auto' | 'utf-8' | 'windows-1252'>('auto');
  let usedEncoding = $state<'utf-8' | 'windows-1252'>('utf-8');
  let text = '';
  let delimiter = $state('');
  let header = $state(true);
  let emptyIsNull = $state(true);
  let trim = $state(false);
  let nullText = $state('');

  let preview = $state<CsvPreview | null>(null);
  let details = $state<TableDetails | null>(null);
  let error = $state<string | null>(null);
  let dragging = $state(false);

  // svelte-ignore state_referenced_locally
  let tableName = $state(existing ?? '');
  let replace = $state(false);
  /** Per CSV column: whether it goes in, its target name and type. */
  let cols = $state<{ include: boolean; target: string; sqlType: string }[]>([]);

  let sqlPreview = $state<string | null>(null);
  let running = $state(false);
  let result = $state<TransferResult | null>(null);

  // A converted file is CSV with a header and \N for NULL.
  const options = $derived(
    source === 'csv'
      ? { delimiter: delimiter || null, header, emptyIsNull, trim, nullText: nullText || null }
      : { delimiter: ',', header: true, emptyIsNull: false, trim: false, nullText: '\\N' },
  );

  function base64(buf: ArrayBuffer) {
    const bytes = new Uint8Array(buf);
    let bin = '';
    for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
    return btoa(bin);
  }

  $effect(() => {
    if (existing) {
      app.tableDetails(connId, schema, existing).then((d) => (details = d)).catch((e) => (error = String(e?.message ?? e)));
    }
  });

  function close() {
    app.dialog = null;
  }

  function cleanName(n: string) {
    const base = n.replace(/\.[^.]+$/, '').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();
    return base.replace(/[^a-z0-9_]+/g, '_').replace(/^_+|_+$/g, '').replace(/^(\d)/, 't_$1') || tr('importado', 'imported');
  }

  async function choose(f: File | null) {
    if (!f) return;
    if (f.size > 200 * 1024 * 1024) {
      error = tr('O arquivo tem mais de 200 MB. Divida-o em partes menores.', 'The file is larger than 200 MB. Split it into smaller parts.');
      return;
    }
    error = null;
    result = null;
    file = { name: f.name, size: f.size, bytes: await f.arrayBuffer() };
    sheets = [];
    sheet = '';
    note = null;
    if (!existing && !tableName) tableName = cleanName(f.name);
    await read(true);
  }

  async function read(resetColumns = false) {
    if (!file) return;
    try {
      if (source === 'csv') {
        const d = decodeText(file.bytes, encoding);
        text = d.text;
        usedEncoding = d.encoding;
      } else {
        const conv =
          source === 'json'
            ? await rpc('convertImport', { format: 'json', text: decodeText(file.bytes, 'utf-8').text, base64: null, sheet: null })
            : await rpc('convertImport', { format: 'excel', text: null, base64: base64(file.bytes), sheet: sheet || null });
        text = conv.csv;
        sheets = conv.sheets;
        if (conv.sheet && conv.sheet !== sheet) sheet = conv.sheet;
        note = conv.note ?? null;
      }
      preview = await rpc('csvPreview', { id: connId, text, options });
      error = null;
    } catch (e) {
      preview = null;
      error = String((e as Error).message ?? e);
      return;
    }
    if (resetColumns || cols.length !== preview.columns.length) {
      cols = preview.columns.map((c) => ({
        include: true,
        target: existing ? matchColumn(c.name) : cleanName(c.name),
        sqlType: c.sqlType,
      }));
    } else {
      // Keep the choices, refresh guessed types the user hasn't touched.
      preview.columns.forEach((c, i) => {
        if (!existing && cols[i].sqlType === '') cols[i].sqlType = c.sqlType;
      });
    }
  }

  function matchColumn(name: string) {
    const list = details?.columns ?? [];
    const norm = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[^a-z0-9]/g, '');
    return list.find((c) => c.name === name)?.name ?? list.find((c) => norm(c.name) === norm(name))?.name ?? '';
  }

  // Re-read when the reading options change.
  let lastKey = '';
  $effect(() => {
    const key = JSON.stringify([encoding, delimiter, header, emptyIsNull, trim, nullText, sheet]);
    if (!file) return;
    if (lastKey && key !== lastKey) void read(false);
    lastKey = key;
  });

  const chosen = $derived(cols.map((c, i) => ({ ...c, source: i })).filter((c) => c.include && c.target.trim()));

  const problems = $derived.by(() => {
    const p: string[] = [];
    if (!preview) return p;
    if (!tableName.trim()) p.push(tr('Dê um nome à tabela.', 'Give the table a name.'));
    if (!chosen.length) p.push(tr('Escolha ao menos uma coluna.', 'Choose at least one column.'));
    const seen = new Set<string>();
    for (const c of chosen) {
      const k = c.target.trim().toLowerCase();
      if (seen.has(k)) p.push(tr(`A coluna ${c.target} aparece duas vezes.`, `The column ${c.target} appears twice.`));
      seen.add(k);
    }
    return p;
  });

  function request(dryRun: boolean) {
    return {
      id: connId,
      schema,
      table: tableName.trim(),
      create: !existing,
      replace: !!existing && replace,
      text,
      options,
      columns: chosen.map((c) => ({ source: c.source, target: c.target.trim(), sqlType: existing ? null : c.sqlType })),
      dryRun,
    };
  }

  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    // Recompute the SQL shown when anything that changes it changes.
    void JSON.stringify(chosen);
    void tableName;
    void replace;
    void preview;
    clearTimeout(timer);
    if (!preview || problems.length) {
      sqlPreview = null;
      return;
    }
    timer = setTimeout(async () => {
      try {
        const r = await rpc('importCsv', request(true));
        sqlPreview = r.error ? null : r.statements.map((s) => (s.length > 1200 ? s.slice(0, 1200) + '\n…' : s)).join(';\n\n') + ';';
        if (r.error) error = r.error.message;
      } catch {
        sqlPreview = null;
      }
    }, 250);
  });

  async function run() {
    running = true;
    result = null;
    error = null;
    try {
      const r = await rpc('importCsv', request(false));
      result = r;
      if (!r.error) {
        app.notify(`${r.rows.toLocaleString(locale)} ${r.rows === 1 ? tr('linha importada', 'row imported') : tr('linhas importadas', 'rows imported')} em ${tableName}`, 'ok');
        void app.loadObjects(connId, schema, true);
        for (const t of app.tabs) {
          if (t.kind === 'table' && t.connId === connId && t.schema === schema && t.name === tableName.trim()) void app.refreshTable(t);
        }
        close();
      }
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      running = false;
    }
  }

  const failure = $derived.by(() => {
    const r = result;
    if (!r?.error) return null;
    let where = '';
    if (r.failedRows) {
      const [a, b] = r.failedRows;
      where = a === b ? tr(`Na linha ${a} dos dados. `, `In data row ${a}. `) : tr(`No lote das linhas ${a.toLocaleString(locale)} a ${b.toLocaleString(locale)} dos dados. `, `In the batch of data rows ${a.toLocaleString(locale)} to ${b.toLocaleString(locale)}. `);
    }
    const kept = r.partial ? tr(`${r.rows.toLocaleString(locale)} linhas anteriores ficaram gravadas, porque o ClickHouse não desfaz.`, `${r.rows.toLocaleString(locale)} earlier rows were saved, because ClickHouse can't undo.`) : tr('Nada foi gravado.', 'Nothing was saved.');
    return { message: r.error.message, where, kept };
  });

  function size(n: number) {
    return n < 1024 * 1024 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`;
  }

  const TYPES: Record<string, string[]> = {
    postgres: ['text', 'varchar(255)', 'bigint', 'integer', 'numeric', 'numeric(12,2)', 'boolean', 'date', 'timestamp', 'timestamptz', 'jsonb', 'uuid'],
    mysql: ['varchar(255)', 'text', 'longtext', 'bigint', 'int', 'decimal(12,2)', 'double', 'boolean', 'date', 'datetime(6)', 'json'],
    sqlite: ['TEXT', 'INTEGER', 'REAL', 'NUMERIC', 'BLOB'],
    clickhouse: ['String', 'Int64', 'Int32', 'Float64', 'Decimal(18, 2)', 'Bool', 'Date32', 'DateTime64(6)', 'UUID', 'LowCardinality(String)'],
    ...COLUMN_TYPES,
  };
  const GUESS_LABEL: Record<string, string> = {
    integer: tr('inteiro', 'integer'),
    decimal: 'decimal',
    boolean: tr('sim/não', 'yes/no'),
    date: tr('data', 'date'),
    timestamp: tr('data e hora', 'date and time'),
    text: tr('texto', 'text'),
  };
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !running && close()} />

<div class="modal-backdrop" role="presentation" onclick={() => !running && close()}></div>
<div class="modal imp" role="dialog" aria-modal="true" aria-labelledby="imptitle" style:--w="940px">
  <header>
    <h2 id="imptitle"><Icon name="download" size={16} /> {tr('Importar arquivo', 'Import file')}</h2>
    <span class="where">{conn?.name} · {schema} · {existing ? existing : tr('nova tabela', 'new table')}</span>
    <button class="btn icon ghost sm x" aria-label={tr('Fechar', 'Close')} onclick={close} disabled={running}><Icon name="close" size={14} /></button>
  </header>

  {#if !file}
    <button
      class="drop"
      class:over={dragging}
      onclick={async () => choose(await pickFile(ACCEPT))}
      ondragover={(e) => {
        e.preventDefault();
        dragging = true;
      }}
      ondragleave={() => (dragging = false)}
      ondrop={(e) => {
        e.preventDefault();
        dragging = false;
        void choose(e.dataTransfer?.files?.[0] ?? null);
      }}
    >
      <Icon name="folder" size={26} />
      <strong>{tr('Escolha um arquivo CSV, JSON ou Excel', 'Choose a CSV, JSON or Excel file')}</strong>
      <span>{tr('ou arraste para cá. CSV com vírgula, ponto e vírgula, tabulação ou barra; JSON em lista ou um por linha; planilhas .xlsx, .xls e .ods.', 'or drag it here. CSV with comma, semicolon, tab or pipe; JSON as a list or one per line; .xlsx, .xls and .ods spreadsheets.')}</span>
    </button>
    {#if error}<p class="err"><Icon name="warn" size={14} />{error}</p>{/if}
  {:else}
    <div class="body scroll-thin">
      <section class="file">
        <div class="fname">
          <Icon name="snippet" size={15} />
          <span class="mono">{file.name}</span>
          <span class="muted">{size(file.size)}{preview ? tr(` · ${preview.totalRows.toLocaleString(locale)} linhas`, ` · ${preview.totalRows.toLocaleString(locale)} rows`) : ''}</span>
          <button class="btn ghost sm" onclick={async () => choose(await pickFile(ACCEPT))}>{tr('Trocar arquivo', 'Change file')}</button>
        </div>
        {#if source === 'excel'}
          <div class="opts">
            <label>
              <span>{tr('Aba', 'Sheet')}</span>
              <select class="input" bind:value={sheet}>{#each sheets as x (x)}<option value={x}>{x}</option>{/each}</select>
            </label>
            <p class="conv">{tr('A primeira linha da aba vira o nome das colunas; células vazias viram NULL.', 'The first row of the sheet becomes the column names; empty cells become NULL.')}</p>
          </div>
        {:else if source === 'json'}
          <p class="conv">{note ?? tr('Cada objeto vira uma linha e cada chave, uma coluna.', 'Each object becomes a row and each key, a column.')} {tr('Valores aninhados entram como texto JSON; null vira NULL.', 'Nested values come in as JSON text; null becomes NULL.')}</p>
        {:else}
        <div class="opts">
          <label>
            <span>{tr('Separador', 'Separator')}</span>
            <select class="input" bind:value={delimiter}>
              <option value="">{tr('Automático', 'Automatic')}{preview && !delimiter ? ` (${preview.delimiter === '\t' ? tr('tabulação', 'tab') : preview.delimiter})` : ''}</option>
              <option value=",">{tr('Vírgula ,', 'Comma ,')}</option>
              <option value=";">{tr('Ponto e vírgula ;', 'Semicolon ;')}</option>
              <option value={'\t'}>{tr('Tabulação', 'Tab')}</option>
              <option value="|">{tr('Barra |', 'Pipe |')}</option>
            </select>
          </label>
          <label>
            <span>{tr('Codificação', 'Encoding')}</span>
            <select class="input" bind:value={encoding}>
              <option value="auto">{tr('Automática (', 'Automatic (')}{usedEncoding === 'utf-8' ? 'UTF-8' : 'Latin-1'})</option>
              <option value="utf-8">UTF-8</option>
              <option value="windows-1252">Latin-1 (Windows)</option>
            </select>
          </label>
          <label>
            <span>{tr('Texto que vale NULL', 'Text meaning NULL')}</span>
            <input class="input mono" bind:value={nullText} placeholder={tr('nenhum', 'none')} spellcheck="false" />
          </label>
          <div class="checks">
            <label class="ck"><input type="checkbox" bind:checked={header} /> {tr('Primeira linha tem os nomes', 'First row has the names')}</label>
            <label class="ck"><input type="checkbox" bind:checked={emptyIsNull} /> {tr('Campo vazio vira NULL', 'Empty field becomes NULL')}</label>
            <label class="ck"><input type="checkbox" bind:checked={trim} /> {tr('Tirar espaços das pontas', 'Trim spaces at the ends')}</label>
          </div>
        </div>
        {/if}
      </section>

      {#if preview}
        <section class="dest">
          {#if existing}
            <div class="modes" role="radiogroup" aria-label={tr('O que fazer com as linhas atuais', 'What to do with the current rows')}>
              <button class="mode" class:on={!replace} role="radio" aria-checked={!replace} onclick={() => (replace = false)}>
                <strong>Adicionar</strong><span>{tr('As linhas atuais ficam', 'The current rows stay')}</span>
              </button>
              <button class="mode" class:on={replace} role="radio" aria-checked={replace} onclick={() => (replace = true)}>
                <strong>{tr('Substituir', 'Replace')}</strong><span>{tr('Apaga as linhas atuais antes', 'Deletes the current rows first')}</span>
              </button>
            </div>
          {:else}
            <label class="tname">
              <span>{tr('Nome da nova tabela', 'Name of the new table')}</span>
              <input class="input mono" bind:value={tableName} spellcheck="false" />
            </label>
          {/if}
        </section>

        <section>
          <h3>{tr('Colunas', 'Columns')} <span class="count">{chosen.length} {tr('de', 'of')} {cols.length}</span></h3>
          <div class="map">
            <div class="mh">
              <span></span><span>{tr('No arquivo', 'In the file')}</span><span></span><span>{existing ? tr('Coluna da tabela', 'Table column') : tr('Nome na tabela', 'Name in the table')}</span>
              {#if !existing}<span>{tr('Tipo', 'Type')}</span>{/if}<span>{tr('Exemplos', 'Examples')}</span>
            </div>
            {#each cols as c, i (i)}
              {@const pc = preview.columns[i]}
              <div class="mr" class:off={!c.include || !c.target}>
                <input type="checkbox" bind:checked={c.include} aria-label={tr(`Importar ${pc?.name}`, `Import ${pc?.name}`)} />
                <span class="src">
                  <span class="mono">{pc?.name}</span>
                  <span class="guess">{GUESS_LABEL[pc?.guessed ?? 'text']}{pc?.hasNull ? tr(' · tem vazios', ' · has empty values') : ''}</span>
                </span>
                <Icon name="chevron" size={12} />
                {#if existing}
                  <select class="input mono" bind:value={c.target} disabled={!c.include} aria-label={tr(`Coluna de destino de ${pc?.name}`, `Target column for ${pc?.name}`)}>
                    <option value="">{tr('— não importar —', "— don't import —")}</option>
                    {#each details?.columns ?? [] as tc (tc.name)}
                      <option value={tc.name}>{tc.name} · {tc.dataType}</option>
                    {/each}
                  </select>
                {:else}
                  <input class="input mono" bind:value={c.target} disabled={!c.include} spellcheck="false" aria-label={tr(`Nome da coluna ${pc?.name}`, `Column name for ${pc?.name}`)} />
                  <input class="input mono" bind:value={c.sqlType} disabled={!c.include} list="imp-types" spellcheck="false" title={c.sqlType} aria-label={tr(`Tipo da coluna ${pc?.name}`, `Column type for ${pc?.name}`)} />
                {/if}
                <span class="samples mono" title={preview.rows.slice(0, 5).map((r) => r[i] ?? 'NULL').join('  ·  ')}>
                  {#each preview.rows.slice(0, 3) as r, k (k)}
                    {#if r[i] === null}<em>NULL</em>{:else}<span>{r[i]}</span>{/if}
                  {/each}
                </span>
              </div>
            {/each}
          </div>
          <datalist id="imp-types">
            {#each TYPES[driver] ?? [] as t (t)}<option value={t}></option>{/each}
          </datalist>
        </section>

        <section>
          <h3>SQL <span class="count">{tr('o primeiro comando de dados mostra uma linha', 'the first data command shows one row')}</span></h3>
          {#if sqlPreview}
            <pre class="sql">{sqlPreview}</pre>
          {:else}
            <p class="muted small">{problems[0] ?? tr('Calculando…', 'Calculating…')}</p>
          {/if}
        </section>
      {/if}

      {#if failure}
        <div class="fail" role="alert">
          <Icon name="warn" size={15} />
          <div>
            <strong>{tr('A importação parou.', 'The import stopped.')}</strong>
            <p>{failure.where}{failure.message}</p>
            <p class="muted">{failure.kept}</p>
          </div>
        </div>
      {:else if error}
        <p class="err"><Icon name="warn" size={14} />{error}</p>
      {/if}
    </div>

    <footer>
      <span class="muted small">
        {#if driver === 'clickhouse'}{tr('O ClickHouse não desfaz: se der erro no meio, as linhas anteriores ficam.', "ClickHouse can't undo: if there is an error midway, the earlier rows stay.")}{:else}{tr('Tudo numa transação: se uma linha falhar, nada é gravado.', 'All in one transaction: if a row fails, nothing is saved.')}{/if}
      </span>
      <button class="btn ghost" onclick={close} disabled={running}>{tr('Cancelar', 'Cancel')}</button>
      <button class="btn primary" onclick={run} disabled={running || !preview || problems.length > 0}>
        {#if running}<span class="spin"></span>{tr('Importando…', 'Importing…')}{:else}<Icon name="download" size={13} />{tr('Importar', 'Import')} {preview?.totalRows.toLocaleString(locale)} {tr('linhas', 'rows')}{/if}
      </button>
    </footer>
  {/if}
</div>

<style>
  .conv {
    margin: 8px 0 0;
    font-size: 12.5px;
    color: var(--muted);
    line-height: 1.45;
  }
  .imp {
    top: 50%;
    padding: 0;
    max-height: calc(100vh - 48px);
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 16px 20px 12px;
    border-bottom: 1px solid var(--line-soft);
  }
  header h2 {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 0;
  }
  .where {
    color: var(--muted);
    font-size: 13px;
  }
  .x {
    margin-left: auto;
  }
  .drop {
    margin: 20px;
    padding: 44px 20px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    border: 1.5px dashed var(--line);
    border-radius: 12px;
    background: var(--panel-2);
    color: var(--ink-2);
    cursor: pointer;
    font: inherit;
    transition: border-color 0.15s, background 0.15s;
  }
  .drop:hover,
  .drop:focus-visible,
  .drop.over {
    border-color: var(--accent);
    background: var(--accent-soft);
    outline: none;
  }
  .drop strong {
    color: var(--ink);
    font-size: 15px;
  }
  .drop span {
    font-size: 13px;
    color: var(--muted);
  }
  .body {
    overflow: auto;
    padding: 14px 20px 6px;
    display: grid;
    gap: 16px;
  }
  section h3 {
    margin: 0 0 8px;
    font: 600 11.5px var(--display);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .count {
    margin-left: 6px;
    font-weight: 500;
    letter-spacing: 0;
    text-transform: none;
    color: var(--faint);
  }
  .fname {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 10px;
    color: var(--ink);
  }
  .fname .btn {
    margin-left: auto;
  }
  .opts {
    display: grid;
    grid-template-columns: 1fr 1fr 1fr;
    gap: 10px 14px;
  }
  .opts label:not(.ck) {
    display: grid;
    gap: 4px;
  }
  .opts label > span,
  .tname > span {
    font-size: 12px;
    color: var(--muted);
  }
  .checks {
    grid-column: 1 / -1;
    display: flex;
    gap: 18px;
    flex-wrap: wrap;
  }
  .ck {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 13px;
    color: var(--ink-2);
    cursor: pointer;
  }
  .tname {
    display: grid;
    gap: 4px;
    max-width: 360px;
  }
  .modes {
    display: flex;
    gap: 10px;
  }
  .mode {
    flex: 1;
    max-width: 260px;
    display: grid;
    gap: 2px;
    text-align: left;
    padding: 10px 12px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--panel-2);
    color: var(--ink-2);
    font: inherit;
    cursor: pointer;
  }
  .mode strong {
    color: var(--ink);
    font-size: 13.5px;
  }
  .mode span {
    font-size: 12px;
    color: var(--muted);
  }
  .mode.on {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .mode:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .map {
    border: 1px solid var(--line);
    border-radius: 9px;
    overflow: hidden;
  }
  .mh,
  .mr {
    display: grid;
    grid-template-columns: 26px minmax(130px, 1fr) 14px minmax(150px, 1.1fr) minmax(120px, 0.9fr) minmax(140px, 1.2fr);
    align-items: center;
    gap: 8px;
    padding: 6px 10px;
  }
  .imp:has(.modes) .mh,
  .imp:has(.modes) .mr {
    grid-template-columns: 26px minmax(130px, 1fr) 14px minmax(200px, 1.4fr) minmax(140px, 1.2fr);
  }
  .mh {
    background: var(--panel-2);
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }
  .mr {
    border-top: 1px solid var(--line-soft);
  }
  .mr.off .src,
  .mr.off .samples {
    opacity: 0.45;
  }
  .mr :global(svg) {
    color: var(--faint);
  }
  .src {
    display: grid;
    min-width: 0;
  }
  .src .mono {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--ink);
    font-size: 13px;
  }
  .guess {
    font-size: 11.5px;
    color: var(--teal);
  }
  .mr .input {
    width: 100%;
    min-width: 0;
    height: 28px;
    font-size: 12.5px;
  }
  .samples {
    display: flex;
    gap: 6px;
    overflow: hidden;
    font-size: 12px;
    color: var(--ink-2);
    white-space: nowrap;
  }
  .samples > * {
    max-width: 110px;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 1px 6px;
    border-radius: 5px;
    background: var(--panel-3);
  }
  .samples em {
    color: var(--faint);
  }
  .muted {
    color: var(--muted);
  }
  .small {
    font-size: 12.5px;
  }
  .err {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 20px 16px;
    color: var(--red);
    font-size: 13px;
  }
  .body .err {
    margin: 0;
  }
  .fail {
    display: flex;
    gap: 10px;
    padding: 10px 12px;
    border: 1px solid color-mix(in srgb, var(--red) 45%, transparent);
    background: color-mix(in srgb, var(--red) 10%, transparent);
    border-radius: 9px;
    color: var(--ink);
    font-size: 13px;
  }
  .fail :global(svg) {
    color: var(--red);
    flex: none;
    margin-top: 2px;
  }
  .fail p {
    margin: 3px 0 0;
    word-break: break-word;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 20px 16px;
    border-top: 1px solid var(--line-soft);
  }
  footer .small {
    margin-right: auto;
  }
  pre.sql {
    max-height: 180px;
  }
  .spin {
    width: 12px;
    height: 12px;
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
