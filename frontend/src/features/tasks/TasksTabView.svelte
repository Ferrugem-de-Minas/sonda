<script lang="ts">
  import { focus } from '../../lib/focus';
  import { locale, tr } from '../../lib/i18n';
  import { catalog } from '../../state/catalog.svelte';
  import { connections } from '../../state/connections.svelte';
  import { projects } from '../../state/projects.svelte';
  import { runner } from '../../state/runner.svelte';
  import { tasks } from '../../state/tasks.svelte';
  import type { TasksTab } from '../../state/types';
  import { FORMATS, isTauri, pickFolder } from '../../api';
  import type { Task } from '../../api/generated/Task';
  import type { ExportFormat } from '../../api/generated/ExportFormat';
  import type { CopyMode } from '../../api/generated/CopyMode';
  import Icon from '../../components/Icon.svelte';

  let { tab }: { tab: TasksTab } = $props();

  type Kind = 'export' | 'backup' | 'copy';
  const KINDS: { id: Kind; label: string; icon: string; note: string }[] = [
    { id: 'export', label: tr('Exportar consulta', 'Export query'), icon: 'download', note: tr('Roda um SELECT e grava o resultado num arquivo', 'Runs a SELECT and writes the result to a file') },
    { id: 'backup', label: 'Backup', icon: 'save', note: tr('Copia a estrutura e os dados de um esquema em .sql', 'Copies the structure and data of a schema to .sql') },
    { id: 'copy', label: tr('Copiar tabelas', 'Copy tables'), icon: 'copy', note: tr('Leva tabelas de uma conexão para outra', 'Takes tables from one connection to another') },
  ];

  function kindOf(t: Task): Kind {
    return t.job.export ? 'export' : t.job.backup ? 'backup' : 'copy';
  }

  // ------------------------------------------------------------ editor

  let editing = $state<Task | null>(null);
  let error = $state<string | null>(null);
  let saving = $state(false);
  let confirmDelete = $state<string | null>(null);

  $effect(() => {
    if (tab.draft) {
      editing = tab.draft;
      tab.draft = null;
      error = null;
    }
  });

  const firstConn = () => connections.activeId ?? projects.mine[0]?.id ?? '';

  function blank(kind: Kind): Task {
    const id = firstConn();
    const base: Task = { id: '', name: '', job: { export: null, backup: null, copy: null }, folder: '', fileName: '', everyMinutes: null, runs: [] };
    if (kind === 'export') {
      base.job.export = { id, sql: '', schema: null, format: 'csv', table: null };
      base.fileName = 'resultado-{data}_{hora}.csv';
    } else if (kind === 'backup') {
      base.job.backup = { id, schema: '', tables: [], structure: true, data: true, drop: false, code: true };
      base.fileName = 'backup-{data}.sql';
    } else {
      base.job.copy = { sourceId: id, sourceSchema: '', tables: [], targetId: connections.all.find((c) => c.id !== id)?.id ?? id, targetSchema: '', mode: 'create', dryRun: false };
    }
    return base;
  }

  function setKind(k: Kind) {
    if (!editing || kindOf(editing) === k) return;
    const name = editing.name;
    const folder = editing.folder;
    editing = { ...blank(k), id: editing.id, name, folder, everyMinutes: editing.everyMinutes };
  }

  async function save() {
    if (!editing) return;
    saving = true;
    error = null;
    try {
      const saved = await tasks.save($state.snapshot(editing) as Task);
      tab.selected = saved.id;
      editing = null;
    } catch (e) {
      error = String((e as Error).message ?? e);
    } finally {
      saving = false;
    }
  }

  // Schemas and tables for whichever connections the form names.
  function ensureSchemas(id: string | undefined) {
    if (!id || catalog.schemas[id]) return;
    void connections.ensureConnected(id).then((ok) => {
      if (ok) void catalog.loadSchemas(id);
    });
  }
  function schemasOf(id: string | undefined) {
    return (id ? (catalog.schemas[id] ?? []) : []).filter((s) => !s.system);
  }
  function tablesOf(id: string | undefined, schema: string | undefined) {
    if (!id || !schema) return [];
    const v = catalog.objects[`${id}|${schema}`];
    return Array.isArray(v) ? v.filter((o) => o.kind === 'table' || o.kind === 'partitioned') : [];
  }
  $effect(() => {
    const j = editing?.job;
    if (!j) return;
    ensureSchemas(j.export?.id);
    ensureSchemas(j.backup?.id);
    ensureSchemas(j.copy?.sourceId);
    ensureSchemas(j.copy?.targetId);
    if (j.backup?.id && j.backup.schema && connections.servers[j.backup.id]) void catalog.loadObjects(j.backup.id, j.backup.schema);
    if (j.copy?.sourceId && j.copy.sourceSchema && connections.servers[j.copy.sourceId]) void catalog.loadObjects(j.copy.sourceId, j.copy.sourceSchema);
  });
  // Pick the connection's main schema when none is chosen.
  $effect(() => {
    const j = editing?.job;
    if (!j) return;
    const main = (id: string) => runner.sqlSchema({ connId: id }) ?? '';
    if (j.backup && !j.backup.schema && catalog.schemas[j.backup.id]) j.backup.schema = main(j.backup.id);
    if (j.copy && !j.copy.sourceSchema && catalog.schemas[j.copy.sourceId]) j.copy.sourceSchema = main(j.copy.sourceId);
    if (j.copy && !j.copy.targetSchema && catalog.schemas[j.copy.targetId]) j.copy.targetSchema = main(j.copy.targetId);
  });

  function toggleTable(list: string[], name: string) {
    const i = list.indexOf(name);
    if (i >= 0) list.splice(i, 1);
    else list.push(name);
  }

  // The extension follows the format, unless the name was changed by hand.
  function setFormat(f: ExportFormat) {
    if (!editing?.job.export) return;
    const old = FORMATS.find((x) => x.id === editing!.job.export!.format)?.ext;
    const ext = FORMATS.find((x) => x.id === f)?.ext ?? f;
    editing.job.export.format = f;
    if (old && editing.fileName.endsWith(`.${old}`)) editing.fileName = editing.fileName.slice(0, -old.length) + ext;
  }

  // Interval as a number and a unit.
  const UNITS = [
    { id: 1, label: tr('minutos', 'minutes') },
    { id: 60, label: tr('horas', 'hours') },
    { id: 1440, label: tr('dias', 'days') },
  ];
  let every = $state(1);
  let unit = $state(60);
  let scheduled = $state(false);
  $effect(() => {
    const m = editing?.everyMinutes;
    if (!editing) return;
    scheduled = !!m;
    if (m) {
      unit = m % 1440 === 0 ? 1440 : m % 60 === 0 ? 60 : 1;
      every = m / unit;
    }
  });
  function applyInterval() {
    if (!editing) return;
    editing.everyMinutes = scheduled ? Math.max(1, Math.round(every * unit)) : null;
  }

  async function chooseFolder() {
    const f = await pickFolder();
    if (f && editing) editing.folder = f;
  }

  function preview(pattern: string) {
    const d = new Date();
    const pad = (n: number) => String(n).padStart(2, '0');
    return pattern.replaceAll('{data}', `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`).replaceAll('{hora}', `${pad(d.getHours())}-${pad(d.getMinutes())}`);
  }

  // ------------------------------------------------------------ list

  const selected = $derived(tasks.all.find((t) => t.id === tab.selected) ?? null);

  function connName(id: string | undefined) {
    return (id && connections.get(id)?.name) || tr('conexão removida', 'removed connection');
  }

  function summary(t: Task) {
    const j = t.job;
    if (j.export) {
      const format = FORMATS.find((f) => f.id === j.export!.format)?.label ?? j.export.format;
      return tr(`${format} de ${connName(j.export.id)}`, `${format} from ${connName(j.export.id)}`);
    }
    if (j.backup) return `${j.backup.schema} ${tr('em', 'in')} ${connName(j.backup.id)}${j.backup.tables.length ? `, ${j.backup.tables.length} ${j.backup.tables.length === 1 ? tr('tabela', 'table') : tr('tabelas', 'tables')}` : ''}`;
    if (j.copy) return tr(`${j.copy.tables.length} ${j.copy.tables.length === 1 ? 'tabela' : 'tabelas'} de ${connName(j.copy.sourceId)} para ${connName(j.copy.targetId)}`, `${j.copy.tables.length} ${j.copy.tables.length === 1 ? 'table' : 'tables'} from ${connName(j.copy.sourceId)} to ${connName(j.copy.targetId)}`);
    return '';
  }

  function interval(m: number | null | undefined) {
    if (!m) return null;
    if (m % 1440 === 0) return m === 1440 ? tr('todo dia', 'every day') : tr(`a cada ${m / 1440} dias`, `every ${m / 1440} days`);
    if (m % 60 === 0) return m === 60 ? tr('a cada hora', 'every hour') : tr(`a cada ${m / 60} h`, `every ${m / 60} h`);
    return tr(`a cada ${m} min`, `every ${m} min`);
  }

  function ago(ms: number) {
    const s = Math.max(0, (Date.now() - ms) / 1000);
    if (s < 60) return tr('agora há pouco', 'just now');
    if (s < 3600) return tr(`há ${Math.floor(s / 60)} min`, `${Math.floor(s / 60)} min ago`);
    if (s < 86400) return `há ${Math.floor(s / 3600)} h`;
    return new Date(ms).toLocaleString(locale, { day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit' });
  }

  function duration(ms: number) {
    return ms < 1000 ? `${ms} ms` : `${(ms / 1000).toFixed(ms < 10_000 ? 1 : 0).replace('.', ',')} s`;
  }

  const modes: { id: CopyMode; label: string }[] = [
    { id: 'create', label: tr('Criar a tabela no destino', 'Create the table at the target') },
    { id: 'append', label: tr('Somar às linhas que já existem', 'Add to the existing rows') },
    { id: 'replace', label: tr('Esvaziar e copiar de novo', 'Empty and copy again') },
  ];
</script>

<div class="tasks">
  <section class="list">
    <header>
      <div>
        <h2>{tr('Tarefas', 'Tasks')}</h2>
        <p>{tr('Exportações, backups e cópias guardados para rodar de novo com um clique.', 'Exports, backups and copies saved to run again with one click.')}</p>
      </div>
      <button class="btn sm primary" onclick={() => { editing = blank('export'); error = null; }}><Icon name="plus" size={14} />{tr('Nova tarefa', 'New task')}</button>
    </header>

    {#if projects.shownTasks.length === 0 && !editing}
      <div class="empty">
        <span class="big"><Icon name="event" size={22} /></span>
        <p>{tr('Nenhuma tarefa ainda.', 'No tasks yet.')}</p>
        <p class="sub">{tr('Crie uma aqui, ou use “Salvar como tarefa” ao exportar um resultado, fazer backup ou copiar tabelas.', 'Create one here, or use “Save as task” when exporting a result, backing up or copying tables.')}</p>
      </div>
    {/if}

    <ul>
      {#each projects.shownTasks as t (t.id)}
        {@const k = kindOf(t)}
        {@const last = t.runs[0]}
        {@const running = !!tasks.running[t.id]}
        <li class:sel={tab.selected === t.id}>
          <button class="card" onclick={() => (tab.selected = t.id)} aria-pressed={tab.selected === t.id}>
            <span class="ic k-{k}"><Icon name={KINDS.find((x) => x.id === k)!.icon} size={16} /></span>
            <span class="main">
              <span class="name">{t.name}</span>
              <span class="sum">{summary(t)}</span>
              <span class="meta">
                {#if interval(t.everyMinutes)}<span class="every"><Icon name="event" size={11} />{interval(t.everyMinutes)}</span>{/if}
                {#if running}<span class="state run"><span class="spin"></span>{tr('Rodando', 'Running')}</span>
                {:else if last}<span class="state" class:ok={last.ok} class:bad={!last.ok}>{last.ok ? tr('Deu certo', 'Succeeded') : tr('Falhou', 'Failed')} {ago(Number(last.at))}</span>
                {:else}<span class="state">{tr('Ainda não rodou', 'Not run yet')}</span>{/if}
              </span>
            </span>
          </button>
          <div class="acts">
            <button class="btn sm" disabled={running} onclick={() => tasks.run(t.id)}><Icon name="play" size={12} />{tr('Rodar', 'Run')}</button>
            <button class="btn icon sm ghost" aria-label={tr(`Editar ${t.name}`, `Edit ${t.name}`)} title={tr('Editar', 'Edit')} onclick={() => { editing = $state.snapshot(t) as Task; error = null; }}><Icon name="edit" size={14} /></button>
            <button class="btn icon sm ghost" aria-label={tr(`Excluir ${t.name}`, `Delete ${t.name}`)} title={tr('Excluir', 'Delete')} onclick={() => (confirmDelete = t.id)}><Icon name="trash" size={14} /></button>
          </div>
          {#if confirmDelete === t.id}
            <div class="confirm">
              <span>{tr('Excluir “', 'Delete “')}{t.name}{tr('” e o histórico? Os arquivos já gravados ficam.', '” and its history? Files already written stay.')}</span>
              <button class="btn sm danger" onclick={() => { confirmDelete = null; if (tab.selected === t.id) tab.selected = null; void tasks.remove(t.id); }}>{tr('Excluir', 'Delete')}</button>
              <button class="btn sm ghost" onclick={() => (confirmDelete = null)}>{tr('Cancelar', 'Cancel')}</button>
            </div>
          {/if}
        </li>
      {/each}
    </ul>
    {#if tasks.all.some((t) => t.everyMinutes)}
      <p class="foot"><Icon name="info" size={12} />{tr('As tarefas com intervalo rodam sozinhas enquanto o Sonda estiver aberto.', 'Tasks with an interval run by themselves while Sonda is open.')}</p>
    {/if}
  </section>

  <section class="side scroll-thin">
    {#if editing}
      {@const k = kindOf(editing)}
      <form class="edit" onsubmit={(e) => { e.preventDefault(); void save(); }}>
        <h3>{editing.id ? tr('Editar tarefa', 'Edit task') : tr('Nova tarefa', 'New task')}</h3>
        <label class="f">{tr('Nome', 'Name')}
          <input class="input" bind:value={editing.name} placeholder={tr('Ex.: vendas do dia', "E.g. today's sales")} use:focus />
        </label>

        <div class="kinds" role="radiogroup" aria-label={tr('O que a tarefa faz', 'What the task does')}>
          {#each KINDS as x (x.id)}
            <button type="button" role="radio" aria-checked={k === x.id} class:on={k === x.id} onclick={() => setKind(x.id)} title={x.note}>
              <Icon name={x.icon} size={14} />{x.label}
            </button>
          {/each}
        </div>

        {#if editing.job.export}
          {@const ex = editing.job.export}
          <div class="row2">
            <label class="f">{tr('Conexão', 'Connection')}
              <select class="input" bind:value={ex.id}>{#each projects.choices(ex.id) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}</select>
            </label>
            <label class="f">{tr('Esquema', 'Schema')}
              <select class="input" value={ex.schema ?? ''} onchange={(e) => (ex.schema = (e.target as HTMLSelectElement).value || null)}>
                <option value="">{tr('Padrão da conexão', 'Connection default')}</option>
                {#each schemasOf(ex.id) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}
              </select>
            </label>
          </div>
          <label class="f">{tr('Consulta', 'Query')}
            <textarea class="input sql" rows="6" bind:value={ex.sql} spellcheck="false" placeholder={tr('select * from pedidos where criado_em >= current_date', 'select * from orders where created_at >= current_date')}></textarea>
          </label>
          <label class="f">{tr('Formato', 'Format')}
            <select class="input" value={ex.format} onchange={(e) => setFormat((e.target as HTMLSelectElement).value as ExportFormat)}>
              {#each FORMATS as f (f.id)}<option value={f.id}>{f.label} · {f.note}</option>{/each}
            </select>
          </label>
        {:else if editing.job.backup}
          {@const b = editing.job.backup}
          {@const ts = tablesOf(b.id, b.schema)}
          <div class="row2">
            <label class="f">{tr('Conexão', 'Connection')}
              <select class="input" bind:value={b.id} onchange={() => { b.schema = ''; b.tables = []; }}>{#each projects.choices(b.id) as c (c.id)}<option value={c.id}>{c.name}</option>{/each}</select>
            </label>
            <label class="f">{tr('Esquema', 'Schema')}
              <select class="input" bind:value={b.schema} onchange={() => (b.tables = [])}>{#each schemasOf(b.id) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}</select>
            </label>
          </div>
          <div class="f">
            <span class="lab">{tr('Tabelas', 'Tables')} <small>{b.tables.length ? `${b.tables.length} de ${ts.length}` : tr('todas', 'all')}</small></span>
            <div class="picks scroll-thin">
              {#each ts as t (t.name)}
                <label class="pick"><input type="checkbox" checked={b.tables.includes(t.name)} onchange={() => toggleTable(b.tables, t.name)} />{t.name}</label>
              {:else}
                <span class="muted">{b.schema ? tr('Carregando tabelas…', 'Loading tables…') : tr('Escolha o esquema', 'Choose the schema')}</span>
              {/each}
            </div>
          </div>
          <div class="checks">
            <label><input type="checkbox" bind:checked={b.structure} />{tr('Estrutura', 'Structure')}</label>
            <label><input type="checkbox" bind:checked={b.data} />{tr('Dados', 'Data')}</label>
            <label><input type="checkbox" bind:checked={b.code} />{tr('Views e funções', 'Views and functions')}</label>
            <label><input type="checkbox" bind:checked={b.drop} />{tr('Começar com DROP', 'Start with DROP')}</label>
          </div>
        {:else if editing.job.copy}
          {@const c = editing.job.copy}
          {@const ts = tablesOf(c.sourceId, c.sourceSchema)}
          <div class="row2">
            <label class="f">{tr('De', 'From')}
              <select class="input" bind:value={c.sourceId} onchange={() => { c.sourceSchema = ''; c.tables = []; }}>{#each connections.all as x (x.id)}<option value={x.id}>{x.name}</option>{/each}</select>
            </label>
            <label class="f">{tr('Esquema', 'Schema')}
              <select class="input" bind:value={c.sourceSchema} onchange={() => (c.tables = [])}>{#each schemasOf(c.sourceId) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}</select>
            </label>
          </div>
          <div class="f">
            <span class="lab">{tr('Tabelas', 'Tables')} <small>{c.tables.length} {tr('de', 'of')} {ts.length}</small></span>
            <div class="picks scroll-thin">
              {#each ts as t (t.name)}
                <label class="pick"><input type="checkbox" checked={c.tables.includes(t.name)} onchange={() => toggleTable(c.tables, t.name)} />{t.name}</label>
              {:else}
                <span class="muted">{c.sourceSchema ? tr('Carregando tabelas…', 'Loading tables…') : tr('Escolha o esquema', 'Choose the schema')}</span>
              {/each}
            </div>
          </div>
          <div class="row2">
            <label class="f">{tr('Para', 'To')}
              <select class="input" bind:value={c.targetId} onchange={() => (c.targetSchema = '')}>{#each projects.choices(c.targetId) as x (x.id)}<option value={x.id}>{x.name}</option>{/each}</select>
            </label>
            <label class="f">{tr('Esquema', 'Schema')}
              <select class="input" bind:value={c.targetSchema}>{#each schemasOf(c.targetId) as s (s.name)}<option value={s.name}>{s.name}</option>{/each}</select>
            </label>
          </div>
          <label class="f">{tr('No destino', 'At the target')}
            <select class="input" bind:value={c.mode}>{#each modes as m (m.id)}<option value={m.id}>{m.label}</option>{/each}</select>
          </label>
          {#if c.mode === 'create'}<p class="hint"><Icon name="info" size={12} />{tr('Na segunda vez a tabela já existe e a cópia falha. Para rodar sempre, use “Esvaziar e copiar de novo”.', 'On the second run the table already exists and the copy fails. To run it every time, use “Empty and copy again”.')}</p>{/if}
        {/if}

        {#if k !== 'copy'}
          <div class="f">
            <span class="lab">{tr('Pasta', 'Folder')}</span>
            <div class="folder">
              <input class="input" bind:value={editing.folder} placeholder={isTauri ? tr('Escolha uma pasta', 'Choose a folder') : tr('/caminho/no/servidor', '/path/on/server')} />
              {#if isTauri}<button type="button" class="btn" onclick={chooseFolder}><Icon name="folder" size={14} />{tr('Escolher', 'Choose')}</button>{/if}
            </div>
          </div>
          <label class="f">{tr('Nome do arquivo', 'File name')}
            <input class="input mono" bind:value={editing.fileName} />
            <small class="prev">{'{data}'} {tr('e', 'and')} {'{hora}'} {tr('viram a data e a hora:', 'become the date and time:')} <b>{preview(editing.fileName)}</b></small>
          </label>
        {/if}

        <div class="sched">
          <label class="on"><input type="checkbox" bind:checked={scheduled} onchange={applyInterval} />{tr('Rodar sozinha a cada', 'Run by itself every')}</label>
          <input class="input sm num" type="number" min="1" bind:value={every} disabled={!scheduled} oninput={applyInterval} aria-label={tr('Intervalo', 'Interval')} />
          <select class="input sm" bind:value={unit} disabled={!scheduled} onchange={applyInterval} aria-label={tr('Unidade', 'Unit')}>{#each UNITS as u (u.id)}<option value={u.id}>{u.label}</option>{/each}</select>
        </div>
        {#if scheduled}<p class="hint"><Icon name="info" size={12} />{tr('Roda enquanto o Sonda estiver aberto.', 'Runs while Sonda is open.')}</p>{/if}

        {#if error}<p class="err"><Icon name="warn" size={13} />{error}</p>{/if}
        <div class="buttons">
          <button type="button" class="btn ghost" onclick={() => (editing = null)}>{tr('Cancelar', 'Cancel')}</button>
          <button class="btn primary" disabled={saving}>{#if saving}<span class="spin"></span>{/if}{tr('Salvar tarefa', 'Save task')}</button>
        </div>
      </form>
    {:else if selected}
      <div class="hist">
        <h3>{selected.name}</h3>
        <p class="sum2">{summary(selected)}{#if selected.folder && !selected.job.copy}{' · '}<span class="mono">{selected.folder}</span>{/if}</p>
        {#if selected.runs.length === 0}
          <p class="muted">{tr('Ainda não rodou. Use “Rodar” para ver o resultado aqui.', 'Not run yet. Use “Run” to see the result here.')}</p>
        {:else}
          <ol>
            {#each selected.runs as r, i (Number(r.at) + ':' + i)}
              <li class:bad={!r.ok}>
                <span class="dot" class:ok={r.ok}></span>
                <div>
                  <p class="msg">{r.message}</p>
                  <p class="when">{ago(Number(r.at))} · {duration(Number(r.ms))}{r.scheduled ? tr(' · pelo intervalo', ' · by interval') : ''}</p>
                  {#if r.file}<button class="file" title={tr('Copiar o caminho', 'Copy the path')} onclick={() => navigator.clipboard?.writeText(r.file!).catch(() => {})}><Icon name="copy" size={11} />{r.file}</button>{/if}
                </div>
              </li>
            {/each}
          </ol>
        {/if}
      </div>
    {:else}
      <div class="pick-one">
        <Icon name="history" size={20} />
        <p>{tr('Escolha uma tarefa para ver as últimas execuções.', 'Choose a task to see its latest runs.')}</p>
      </div>
    {/if}
  </section>
</div>

<style>
  .tasks {
    height: 100%;
    display: grid;
    grid-template-columns: minmax(360px, 1fr) minmax(380px, 460px);
    min-height: 0;
  }
  .list {
    overflow: auto;
    padding: 22px 24px;
    min-width: 0;
  }
  .list header {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 16px;
    margin-bottom: 18px;
  }
  h2 {
    margin: 0 0 4px;
    font: 600 18px var(--display, var(--font));
  }
  .list header p {
    margin: 0;
    color: var(--muted);
    font-size: 13px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 8px;
  }
  li {
    position: relative;
    border: 1px solid var(--line);
    border-radius: 11px;
    background: var(--panel);
    transition: border-color 0.12s, background 0.12s;
  }
  li:hover {
    border-color: color-mix(in srgb, var(--accent) 30%, var(--line));
  }
  li.sel {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 6%, var(--panel));
  }
  .card {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    display: flex;
    gap: 12px;
    padding: 13px 170px 13px 14px;
    cursor: pointer;
    border-radius: 11px;
  }
  .card:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .ic {
    flex: none;
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border-radius: 9px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .ic.k-backup {
    background: color-mix(in srgb, var(--teal) 16%, transparent);
    color: var(--teal);
  }
  .ic.k-copy {
    background: color-mix(in srgb, var(--yellow) 16%, transparent);
    color: var(--yellow);
  }
  .main {
    min-width: 0;
    display: grid;
    gap: 3px;
  }
  .name {
    font-weight: 600;
    color: var(--ink);
    font-size: 13.5px;
  }
  .sum {
    color: var(--muted);
    font-size: 12.5px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    display: flex;
    gap: 10px;
    align-items: center;
    margin-top: 3px;
    font-size: 11.5px;
    color: var(--faint);
  }
  .every {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    color: var(--ink-2);
  }
  .state {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .state.ok {
    color: var(--green);
  }
  .state.bad {
    color: var(--red);
  }
  .state.run {
    color: var(--accent);
  }
  .acts {
    position: absolute;
    top: 14px;
    right: 12px;
    display: flex;
    gap: 2px;
    align-items: center;
  }
  .acts .btn:first-child {
    margin-right: 4px;
  }
  .confirm {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 14px 12px 60px;
    font-size: 12.5px;
    color: var(--ink-2);
  }
  .confirm span {
    flex: 1;
  }
  .empty {
    display: grid;
    justify-items: center;
    text-align: center;
    gap: 6px;
    padding: 48px 20px;
    color: var(--muted);
  }
  .empty .big {
    display: grid;
    place-items: center;
    width: 46px;
    height: 46px;
    border-radius: 12px;
    background: var(--panel-2);
    color: var(--faint);
    margin-bottom: 6px;
  }
  .empty p {
    margin: 0;
    max-width: 380px;
  }
  .empty .sub {
    font-size: 12.5px;
    color: var(--faint);
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 14px 2px 0;
    font-size: 12px;
    color: var(--faint);
  }
  .side {
    border-left: 1px solid var(--line);
    background: var(--panel);
    overflow: auto;
    min-width: 0;
  }
  .edit,
  .hist {
    padding: 22px 22px 28px;
  }
  h3 {
    margin: 0 0 16px;
    font: 600 15px var(--display, var(--font));
  }
  .f {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-bottom: 14px;
    font-size: 12.5px;
    color: var(--muted);
    min-width: 0;
  }
  .f .input {
    color: var(--ink);
  }
  .lab {
    display: flex;
    justify-content: space-between;
  }
  .lab small {
    color: var(--faint);
  }
  .row2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .sql,
  .mono {
    font: 12.5px var(--mono);
  }
  textarea.sql {
    resize: vertical;
    line-height: 1.5;
    min-height: 96px;
  }
  .kinds {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
    margin-bottom: 16px;
  }
  .kinds button {
    all: unset;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 8px 6px;
    border: 1px solid var(--line);
    border-radius: 8px;
    font-size: 12px;
    color: var(--muted);
    cursor: pointer;
    text-align: center;
    transition: border-color 0.12s, color 0.12s, background 0.12s;
  }
  .kinds button:hover {
    color: var(--ink-2);
    border-color: color-mix(in srgb, var(--accent) 35%, var(--line));
  }
  .kinds button.on {
    color: var(--ink);
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .kinds button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .picks {
    max-height: 150px;
    overflow: auto;
    border: 1px solid var(--line);
    border-radius: 8px;
    padding: 6px 8px;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
    gap: 2px 8px;
    background: var(--bg);
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 6px;
    font: 12px var(--mono);
    color: var(--ink-2);
    padding: 3px 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 16px;
    margin: -2px 0 16px;
    font-size: 12.5px;
    color: var(--ink-2);
  }
  .checks label {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .folder {
    display: flex;
    gap: 6px;
  }
  .folder .input {
    flex: 1;
    min-width: 0;
    font: 12.5px var(--mono);
  }
  .prev {
    color: var(--faint);
    font-size: 11.5px;
  }
  .prev b {
    font: 500 11.5px var(--mono);
    color: var(--ink-2);
  }
  .sched {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 0 4px;
    border-top: 1px solid var(--line-soft);
    font-size: 12.5px;
    color: var(--ink-2);
  }
  .sched .on {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .num {
    width: 64px;
  }
  .hint {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    margin: 4px 0 12px;
    font-size: 12px;
    color: var(--faint);
    line-height: 1.4;
  }
  .hint :global(svg) {
    flex: none;
    margin-top: 2px;
  }
  .err {
    display: flex;
    gap: 6px;
    align-items: center;
    margin: 8px 0 0;
    padding: 8px 10px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--red) 12%, transparent);
    color: var(--red);
    font-size: 12.5px;
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 18px;
  }
  .muted {
    color: var(--faint);
    font-size: 12.5px;
  }
  .sum2 {
    margin: -10px 0 16px;
    color: var(--muted);
    font-size: 12.5px;
    overflow-wrap: anywhere;
  }
  ol {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  ol li {
    display: flex;
    gap: 10px;
    padding: 10px 0;
    border: 0;
    border-bottom: 1px solid var(--line-soft);
    border-radius: 0;
    background: none;
  }
  ol li:hover {
    border-color: var(--line-soft);
  }
  .dot {
    flex: none;
    width: 8px;
    height: 8px;
    margin-top: 5px;
    border-radius: 50%;
    background: var(--red);
  }
  .dot.ok {
    background: var(--green);
  }
  .msg {
    margin: 0;
    font-size: 13px;
    color: var(--ink);
    overflow-wrap: anywhere;
  }
  li.bad .msg {
    color: var(--red);
  }
  .when {
    margin: 2px 0 0;
    font-size: 11.5px;
    color: var(--faint);
  }
  .file {
    all: unset;
    display: inline-flex;
    gap: 5px;
    align-items: center;
    margin-top: 4px;
    font: 11px var(--mono);
    color: var(--muted);
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  .file:hover {
    color: var(--ink-2);
  }
  .pick-one {
    display: grid;
    justify-items: center;
    gap: 8px;
    padding: 64px 24px;
    text-align: center;
    color: var(--faint);
    font-size: 13px;
  }
  @media (prefers-reduced-motion: reduce) {
    li,
    .kinds button {
      transition: none;
    }
  }
</style>
