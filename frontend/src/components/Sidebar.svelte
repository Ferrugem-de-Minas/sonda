<script lang="ts">
  import { app, formatCount, quoteIdent } from '../lib/state.svelte';
  import type { ConnectionConfig, ObjectInfo } from '../lib/types';
  import Icon from './Icon.svelte';
  import ContextMenu, { type MenuItem } from './ContextMenu.svelte';

  const GROUPS: { kinds: string[]; label: string; icon: string }[] = [
    { kinds: ['table', 'partitioned'], label: 'Tabelas', icon: 'table' },
    { kinds: ['view'], label: 'Views', icon: 'view' },
    { kinds: ['matview'], label: 'Views materializadas', icon: 'matview' },
    { kinds: ['dictionary'], label: 'Dicionários', icon: 'dictionary' },
    { kinds: ['foreign'], label: 'Tabelas estrangeiras', icon: 'foreign' },
    { kinds: ['function'], label: 'Funções', icon: 'function' },
    { kinds: ['procedure'], label: 'Procedimentos', icon: 'procedure' },
    { kinds: ['sequence'], label: 'Sequências', icon: 'sequence' },
    { kinds: ['trigger'], label: 'Triggers', icon: 'trigger' },
    { kinds: ['system'], label: 'Tabelas do sistema', icon: 'table' },
  ];
  const DRIVER: Record<string, string> = { postgres: 'PG', mysql: 'MY', sqlite: 'SQ', clickhouse: 'CH' };

  let menu = $state<{ x: number; y: number; items: (MenuItem | '-')[] } | null>(null);

  const filter = $derived(app.filter.trim().toLowerCase());

  function toggle(key: string, open?: boolean) {
    app.expanded[key] = open ?? !app.expanded[key];
  }

  async function clickConnection(c: ConnectionConfig) {
    const key = `c:${c.id}`;
    app.activeConnId = c.id;
    if (!app.servers[c.id]) {
      if (app.needsPassword(c.id)) app.dialog = { kind: 'password', connId: c.id };
      else await app.connect(c.id);
      return;
    }
    toggle(key);
  }

  function clickSchema(connId: string, schema: string) {
    const key = `s:${connId}|${schema}`;
    toggle(key);
    if (app.expanded[key]) void app.loadObjects(connId, schema);
  }

  function clickObject(connId: string, schema: string, o: ObjectInfo) {
    const key = `o:${connId}|${schema}|${o.kind}|${o.name}`;
    toggle(key);
    if (app.expanded[key] && hasColumns(o.kind)) void app.tableDetails(connId, schema, o.name).catch(() => {});
  }

  const hasColumns = (k: string) => ['table', 'partitioned', 'view', 'matview', 'foreign', 'system', 'dictionary'].includes(k);

  function objectsOf(connId: string, schema: string) {
    const v = app.objects[`${connId}|${schema}`];
    return Array.isArray(v) ? v : null;
  }

  function visible(list: ObjectInfo[], kinds: string[]) {
    return list.filter((o) => kinds.includes(o.kind) && (!filter || o.name.toLowerCase().includes(filter)));
  }

  function selectSql(c: ConnectionConfig, schema: string, name: string) {
    const d = app.tableCache[`${c.id}|${schema}|${name}`];
    const cols = d?.columns.length ? d.columns.map((x) => quoteIdent(x.name, c.driver)).join(', ') : '*';
    const q = `${quoteIdent(schema, c.driver)}.${quoteIdent(name, c.driver)}`;
    return `SELECT ${cols}\nFROM ${q}\nLIMIT 100;`;
  }

  function connMenu(e: MouseEvent, c: ConnectionConfig) {
    e.preventDefault();
    const on = !!app.servers[c.id];
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: 'Novo editor SQL', icon: 'sql', hint: 'Ctrl T', action: () => app.newSqlTab(c.id) },
        on ? { label: 'Desconectar', icon: 'unplug', action: () => app.disconnect(c.id) } : { label: 'Conectar', icon: 'plug', action: () => clickConnection(c) },
        on ? { label: 'Atualizar', icon: 'refresh', action: () => app.loadSchemas(c.id) } : '-',
        '-',
        { label: 'Editar conexão', icon: 'edit', action: () => (app.dialog = { kind: 'connection', config: { ...c } }) },
        { label: 'Duplicar', icon: 'copy', action: () => (app.dialog = { kind: 'connection', config: { ...c, id: '', name: c.name + ' (cópia)' } }) },
        { label: 'Excluir conexão', icon: 'trash', danger: true, action: () => confirmDelete(c) },
      ],
    };
  }

  let confirming = $state<string | null>(null);
  function confirmDelete(c: ConnectionConfig) {
    confirming = c.id;
  }

  function objectMenu(e: MouseEvent, c: ConnectionConfig, schema: string, o: ObjectInfo) {
    e.preventDefault();
    const q = `${quoteIdent(schema, c.driver)}.${quoteIdent(o.name, c.driver)}`;
    const items: (MenuItem | '-')[] = [];
    if (hasColumns(o.kind)) {
      items.push({ label: 'Abrir dados', icon: 'table', action: () => app.openTable(c.id, schema, o.name, o.kind) });
      items.push({ label: 'Gerar SELECT', icon: 'sql', action: async () => {
        await app.tableDetails(c.id, schema, o.name).catch(() => {});
        app.newSqlTab(c.id, selectSql(c, schema, o.name), schema);
      } });
      items.push({ label: 'Contar linhas', icon: 'sql', action: () => {
        const t = app.newSqlTab(c.id, `SELECT count(*) FROM ${q};`, schema);
        if (t) void app.run(t, 'all', 0);
      } });
    } else {
      items.push({ label: 'Ver definição', icon: 'braces', action: () => app.openTable(c.id, schema, o.name, o.kind) });
    }
    items.push('-');
    items.push({ label: 'Copiar nome', icon: 'copy', action: () => navigator.clipboard?.writeText(q).catch(() => {}) });
    if (o.kind === 'matview' && c.driver === 'postgres')
      items.push({ label: 'Atualizar view materializada', icon: 'refresh', action: () => app.newSqlTab(c.id, `REFRESH MATERIALIZED VIEW ${q};`, schema) });
    menu = { x: e.clientX, y: e.clientY, items };
  }

  function schemaMenu(e: MouseEvent, c: ConnectionConfig, schema: string) {
    e.preventDefault();
    menu = {
      x: e.clientX,
      y: e.clientY,
      items: [
        { label: 'Novo editor SQL neste esquema', icon: 'sql', action: () => app.newSqlTab(c.id, '', schema) },
        { label: 'Atualizar', icon: 'refresh', action: () => app.loadObjects(c.id, schema, true) },
        { label: 'Copiar nome', icon: 'copy', action: () => navigator.clipboard?.writeText(schema).catch(() => {}) },
      ],
    };
  }
</script>

<aside class="side">
  <div class="top">
    <div class="search">
      <Icon name="search" size={14} />
      <input class="input" placeholder="Filtrar objetos" bind:value={app.filter} aria-label="Filtrar objetos" />
      {#if app.filter}<button class="clear" aria-label="Limpar filtro" onclick={() => (app.filter = '')}><Icon name="close" size={12} /></button>{/if}
    </div>
    <button class="btn icon ghost" title="Nova conexão" aria-label="Nova conexão" onclick={() => (app.dialog = { kind: 'connection', config: null })}><Icon name="plus" /></button>
  </div>

  <div class="tree scroll-thin" role="tree">
    {#if app.connections.length === 0}
      <div class="first">
        <p>Nenhuma conexão ainda.</p>
        <button class="btn primary" onclick={() => (app.dialog = { kind: 'connection', config: null })}><Icon name="plus" />Nova conexão</button>
      </div>
    {/if}

    {#each app.connections as c (c.id)}
      {@const on = !!app.servers[c.id]}
      {@const open = on && app.expanded[`c:${c.id}`]}
      <div class="node lvl0" class:active={app.activeConnId === c.id} role="treeitem" aria-selected={app.activeConnId === c.id} aria-expanded={open}>
        <button class="row" onclick={() => clickConnection(c)} ondblclick={() => on && app.newSqlTab(c.id)} oncontextmenu={(e) => connMenu(e, c)}>
          <span class="chev" class:open><Icon name="chevron" size={12} /></span>
          <span class="badge d-{c.driver}" style:--tag={c.color ?? 'transparent'}>{DRIVER[c.driver]}</span>
          <span class="name">{c.name}</span>
          {#if c.readOnly}<span class="ro" title="Somente leitura"><Icon name="lock" size={12} /></span>{/if}
          {#if app.connecting[c.id]}<span class="spin"></span>
          {:else if on}<span class="live" title="Conectado"></span>
          {:else if app.connectErrors[c.id]}<span class="bad" title={app.connectErrors[c.id]}>!</span>{/if}
        </button>
        <button class="more" aria-label="Ações da conexão" onclick={(e) => connMenu(e, c)}><Icon name="dots" size={14} /></button>
      </div>

      {#if confirming === c.id}
        <div class="confirm">
          <span>Excluir “{c.name}”?</span>
          <button class="btn sm danger" onclick={() => { confirming = null; void app.deleteConnection(c.id); }}>Excluir</button>
          <button class="btn sm ghost" onclick={() => (confirming = null)}>Cancelar</button>
        </div>
      {/if}

      {#if open}
        {#each (app.schemas[c.id] ?? []).filter((s) => app.showSystem || !s.system) as s (s.name)}
          {@const sk = `s:${c.id}|${s.name}`}
          {@const sOpen = app.expanded[sk] || (!!filter && !!objectsOf(c.id, s.name))}
          <div class="node lvl1" role="treeitem" aria-selected="false" aria-expanded={sOpen}>
            <button class="row" onclick={() => clickSchema(c.id, s.name)} oncontextmenu={(e) => schemaMenu(e, c, s.name)} title={s.comment ?? s.name}>
              <span class="chev" class:open={sOpen}><Icon name="chevron" size={12} /></span>
              <span class="ico schema"><Icon name="schema" size={15} /></span>
              <span class="name">{s.name}</span>
              {#if s.system}<span class="tag">sistema</span>{/if}
            </button>
          </div>
          {#if sOpen}
            {@const objs = app.objects[`${c.id}|${s.name}`]}
            {#if objs === 'loading'}
              <div class="hint lvl2"><span class="spin"></span>Carregando</div>
            {:else if objs && !Array.isArray(objs)}
              <div class="hint lvl2 err">{objs.error}</div>
            {:else if Array.isArray(objs)}
              {#if objs.length === 0}<div class="hint lvl2">Esquema vazio</div>{/if}
              {#each GROUPS as g (g.label)}
                {@const items = visible(objs, g.kinds)}
                {#if items.length}
                  {@const gk = `g:${c.id}|${s.name}|${g.label}`}
                  {@const gOpen = app.expanded[gk] ?? (g.kinds.includes('table') || !!filter)}
                  <div class="node lvl2" role="treeitem" aria-selected="false" aria-expanded={gOpen}>
                    <button class="row group" onclick={() => toggle(gk, !gOpen)}>
                      <span class="chev" class:open={gOpen}><Icon name="chevron" size={12} /></span>
                      <span class="name">{g.label}</span>
                      <span class="count">{items.length}</span>
                    </button>
                  </div>
                  {#if gOpen}
                    {#each items as o (o.kind + o.name + (o.detail ?? ''))}
                      {@const ok = `o:${c.id}|${s.name}|${o.kind}|${o.name}`}
                      {@const oOpen = app.expanded[ok]}
                      <div class="node lvl3" role="treeitem" aria-selected="false" aria-expanded={hasColumns(o.kind) ? !!oOpen : undefined}>
                        <button
                          class="row"
                          onclick={() => clickObject(c.id, s.name, o)}
                          ondblclick={() => app.openTable(c.id, s.name, o.name, o.kind)}
                          oncontextmenu={(e) => objectMenu(e, c, s.name, o)}
                          title={[o.name + (o.detail ? `(${o.detail})` : ''), o.comment].filter(Boolean).join('\n')}
                        >
                          <span class="chev" class:open={oOpen} class:hide={!hasColumns(o.kind)}><Icon name="chevron" size={12} /></span>
                          <span class="ico k-{o.kind}"><Icon name={o.kind === 'system' ? 'table' : o.kind} size={15} /></span>
                          <span class="name">{o.name}{#if o.detail}<span class="args">({o.detail})</span>{/if}</span>
                          {#if o.rowEstimate}<span class="count" title="Linhas (estimativa)">{formatCount(o.rowEstimate)}</span>{/if}
                        </button>
                      </div>
                      {#if oOpen && hasColumns(o.kind)}
                        {@const d = app.tableCache[`${c.id}|${s.name}|${o.name}`]}
                        {#if !d}
                          <div class="hint lvl4"><span class="spin"></span>Carregando</div>
                        {:else}
                          {#each d.columns as col (col.name)}
                            {@const fk = d.constraints.find((k) => k.kind === 'foreign' && k.columns.includes(col.name))}
                            <div class="node lvl4 col" role="treeitem" aria-selected="false" title={[col.name + ' ' + col.dataType, col.nullable ? '' : 'NOT NULL', col.default ? 'DEFAULT ' + col.default : '', col.comment ?? '', fk ? `→ ${fk.refTable}(${fk.refColumns.join(', ')})` : ''].filter(Boolean).join('\n')}>
                              <span class="ico" class:pk={col.primaryKey} class:fk={!!fk}><Icon name={col.primaryKey ? 'key' : fk ? 'link' : 'column'} size={13} /></span>
                              <span class="name">{col.name}</span>
                              <span class="type">{col.dataType}</span>
                            </div>
                          {/each}
                        {/if}
                      {/if}
                    {/each}
                  {/if}
                {/if}
              {/each}
            {/if}
          {/if}
        {/each}
        {#if (app.schemas[c.id] ?? []).some((s) => s.system)}
          <button class="sys lvl1" onclick={() => (app.showSystem = !app.showSystem)}>{app.showSystem ? 'Ocultar' : 'Mostrar'} esquemas do sistema</button>
        {/if}
      {/if}
    {/each}
  </div>
</aside>

{#if menu}<ContextMenu x={menu.x} y={menu.y} items={menu.items} onClose={() => (menu = null)} />{/if}

<style>
  .side {
    display: flex;
    flex-direction: column;
    height: 100%;
    background: var(--panel);
    border-right: 1px solid var(--line);
  }
  .top {
    display: flex;
    gap: 6px;
    padding: 10px 10px 8px;
    align-items: center;
  }
  .search {
    position: relative;
    flex: 1;
    display: flex;
    align-items: center;
    color: var(--faint);
  }
  .search :global(svg) {
    position: absolute;
    left: 9px;
  }
  .search .input {
    width: 100%;
    padding-left: 29px;
    height: 30px;
    font-size: 13px;
  }
  .clear {
    all: unset;
    position: absolute;
    right: 7px;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    border-radius: 4px;
    cursor: pointer;
  }
  .clear :global(svg) {
    position: static;
  }
  .clear:hover {
    color: var(--ink);
    background: var(--panel-3);
  }
  .tree {
    flex: 1;
    overflow: auto;
    padding: 2px 6px 16px;
    font-size: 13px;
  }
  .first {
    padding: 24px 10px;
    color: var(--muted);
    display: grid;
    gap: 10px;
    justify-items: start;
  }
  .first p {
    margin: 0;
  }
  .node {
    position: relative;
    display: flex;
    align-items: center;
    border-radius: 6px;
  }
  .row {
    all: unset;
    box-sizing: border-box;
    flex: 1;
    display: flex;
    align-items: center;
    gap: 6px;
    height: 27px;
    padding-right: 8px;
    border-radius: 6px;
    cursor: pointer;
    color: var(--ink-2);
    white-space: nowrap;
  }
  .row:hover {
    background: var(--panel-3);
    color: var(--ink);
  }
  .row:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }
  .lvl0 .row {
    height: 32px;
    color: var(--ink);
    font-weight: 500;
    padding-left: 2px;
  }
  .lvl0.active .row {
    background: var(--accent-soft);
  }
  .lvl1 .row, .lvl1.sys { padding-left: 16px; }
  .lvl2 .row, .hint.lvl2 { padding-left: 30px; }
  .lvl3 .row { padding-left: 44px; }
  .lvl4, .hint.lvl4 { padding-left: 76px; }
  .chev {
    width: 14px;
    display: grid;
    place-items: center;
    color: var(--faint);
    transition: transform 0.12s;
    flex: none;
  }
  .chev.open {
    transform: rotate(90deg);
  }
  .chev.hide {
    visibility: hidden;
  }
  .badge {
    flex: none;
    font: 600 9.5px/1 var(--mono);
    letter-spacing: 0.02em;
    width: 24px;
    height: 18px;
    display: grid;
    place-items: center;
    border-radius: 4px;
    color: #fff;
    position: relative;
  }
  .badge::after {
    content: '';
    position: absolute;
    left: -5px;
    top: 3px;
    bottom: 3px;
    width: 3px;
    border-radius: 2px;
    background: var(--tag);
  }
  .d-postgres { background: #3b5bdb; }
  .d-mysql { background: #c76b12; }
  .d-sqlite { background: #2f7d84; }
  .d-clickhouse { background: #a8911c; }
  .name {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .args {
    color: var(--faint);
    font-size: 12px;
  }
  .count {
    font: 11px var(--mono);
    color: var(--faint);
  }
  .tag {
    font-size: 10.5px;
    color: var(--faint);
    border: 1px solid var(--line);
    border-radius: 4px;
    padding: 0 4px;
  }
  .group .name {
    font-size: 12px;
    font-weight: 600;
    color: var(--muted);
    letter-spacing: 0.01em;
  }
  .ico {
    flex: none;
    display: grid;
    place-items: center;
    color: var(--muted);
  }
  .ico.schema { color: var(--accent); }
  .k-table, .k-partitioned { color: var(--teal); }
  .k-view, .k-matview { color: #8f9cff; }
  .k-function, .k-procedure { color: var(--yellow); }
  .k-sequence, .k-trigger { color: #e7a6ff; }
  .col {
    gap: 6px;
    height: 24px;
    font-size: 12.5px;
    color: var(--ink-2);
    padding-right: 8px;
  }
  .col .ico { color: var(--faint); }
  .col .ico.pk { color: var(--yellow); }
  .col .ico.fk { color: var(--teal); }
  .type {
    font: 11px var(--mono);
    color: var(--faint);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 45%;
  }
  .live {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--green);
    box-shadow: 0 0 0 3px color-mix(in srgb, var(--green) 22%, transparent);
  }
  .bad {
    color: var(--red);
    font-weight: 700;
  }
  .ro { color: var(--muted); display: grid; }
  .more {
    all: unset;
    position: absolute;
    right: 4px;
    display: none;
    place-items: center;
    width: 22px;
    height: 22px;
    border-radius: 5px;
    cursor: pointer;
    color: var(--muted);
    background: var(--panel-3);
  }
  .lvl0:hover .more, .more:focus-visible { display: grid; }
  .lvl0:hover .live, .lvl0:hover .ro { visibility: hidden; }
  .more:hover { color: var(--ink); }
  .hint {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 26px;
    color: var(--faint);
    font-size: 12.5px;
  }
  .hint.err {
    color: var(--red);
    height: auto;
    padding-top: 4px;
    padding-bottom: 4px;
  }
  .sys {
    all: unset;
    display: block;
    font-size: 12px;
    color: var(--muted);
    padding: 4px 0 6px 38px;
    cursor: pointer;
  }
  .sys:hover { color: var(--accent); }
  .confirm {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    margin: 2px 0 6px;
    border-radius: 8px;
    background: color-mix(in srgb, var(--red) 12%, transparent);
    font-size: 12.5px;
  }
  .confirm span { flex: 1; }
  .spin {
    width: 11px;
    height: 11px;
    border-radius: 50%;
    border: 2px solid var(--line);
    border-top-color: var(--teal);
    animation: rot 0.7s linear infinite;
  }
  @keyframes rot { to { transform: rotate(360deg); } }
</style>
