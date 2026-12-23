<script lang="ts">
  import { tr } from '../../lib/i18n';
  import type { JoinedConnection } from '../../api/generated/JoinedConnection';
  import { badge, databaseLabel } from '../../lib/dialects.svelte';
  import { app } from '../../state/app.svelte';
  import Icon from '../../components/Icon.svelte';
  import { colorOf } from './databases';

  let { sources = $bindable(), self }: { sources: JoinedConnection[] | undefined; self: string } = $props();
  const list = $derived(sources ?? []);
  const free = $derived(app.connections.filter((c) => c.id !== self && c.jdbc?.driver !== 'trevo' && !list.some((s) => s.connectionId === c.id)));

  const FORBIDDEN = ['trevo', 'information_schema'];
  function aliasFor(name: string) {
    const base =
      name
        .normalize('NFD')
        .replace(/[\u0300-\u036f]/g, '')
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '_')
        .replace(/^[^a-z]+|_+$/g, '')
        .slice(0, 20) || 'db';
    let alias = FORBIDDEN.includes(base) ? `${base}_db` : base;
    for (let n = 2; list.some((s) => s.alias === alias); n++) alias = `${base}_${n}`;
    return alias;
  }
  function add(id: string) {
    const c = app.conn(id);
    if (c) sources = [...list, { alias: aliasFor(c.name), connectionId: id, writable: false }];
  }
  const problem = (s: JoinedConnection) =>
    !/^[a-z][a-z0-9_]*$/.test(s.alias) || FORBIDDEN.includes(s.alias)
      ? tr('Use letras minúsculas, números e _, começando com letra.', 'Use lower case letters, numbers and _, starting with a letter.')
      : list.filter((o) => o.alias === s.alias).length > 1
        ? tr('Este apelido já está em uso.', 'This alias is already in use.')
        : '';
  const place = (id: string) => {
    const c = app.conn(id);
    return c?.driver === 'postgres' ? '.public' : c?.driver === 'sqlserver' ? '.dbo' : '';
  };
  const example = $derived(
    list.length > 1
      ? `SELECT *\nFROM ${list[0].alias}${place(list[0].connectionId)}.${tr('clientes', 'customers')} c\nJOIN ${list[1].alias}${place(list[1].connectionId)}.${tr('pedidos p ON p.cliente_id', 'orders o ON o.customer_id')} = c.id`
      : '',
  );
</script>

<div class="join">
  <p>{tr('Escolha as conexões. Cada uma vira um nome que você usa no FROM, e o Trevo cruza os dados na sua máquina, sem copiar nada para os bancos.', 'Choose the connections. Each becomes a name to use in FROM, and Trevo combines the data on your computer, copying nothing into the databases.')}</p>
  {#each list as s, i (s.connectionId)}
    {@const c = app.conn(s.connectionId)}
    <div class="src">
      <span class="tile" style:--c={c ? colorOf(c.jdbc?.driver, c.driver) : '#8691bd'} aria-hidden="true">{c ? badge(c) : '?'}</span>
      <span class="who">{c?.name ?? tr('Conexão excluída', 'Deleted connection')}<small>{c ? databaseLabel(c) : ''}{#if c && !c.hasPassword && !c.noPassword && c.user} · {tr('a senha não está salva', 'the password is not saved')}{/if}</small></span>
      <label class="alias"><span>{tr('Apelido', 'Alias')}</span><input class="input mono" class:bad={!!problem(s)} title={problem(s)} bind:value={s.alias} spellcheck="false" /></label>
      <label class="w" title={c?.readOnly ? tr('A conexão é somente leitura.', 'The connection is read-only.') : ''}><input type="checkbox" checked={s.writable && !c?.readOnly} disabled={c?.readOnly} onchange={(e) => (s.writable = e.currentTarget.checked)} />{tr('Pode gravar', 'Can write')}</label>
      <button type="button" class="btn icon ghost sm" aria-label={tr(`Tirar ${c?.name ?? s.alias}`, `Remove ${c?.name ?? s.alias}`)} onclick={() => (sources = list.filter((_, j) => j !== i))}><Icon name="close" size={13} /></button>
      {#if problem(s)}<small class="err">{problem(s)}</small>{/if}
    </div>
  {/each}
  {#if free.length}
    <div class="free">
      <span>{list.length ? tr('Adicionar', 'Add') : tr('Suas conexões', 'Your connections')}</span>
      {#each free as c (c.id)}
        <button type="button" onclick={() => add(c.id)}><Icon name="plus" size={12} />{c.name}<small>{databaseLabel(c)}</small></button>
      {/each}
    </div>
  {:else if !list.length}
    <p class="empty">{tr('Você ainda não tem conexões para juntar. Crie as conexões dos bancos primeiro e volte aqui.', "You don't have connections to join yet. Create the database connections first and come back.")}</p>
  {/if}
  {#if example}
    <pre>{example}</pre>
  {/if}
</div>

<style>
  .join {
    display: grid;
    gap: 9px;
  }
  p {
    margin: 0;
    font-size: 13px;
    color: var(--muted);
    max-width: 68ch;
  }
  .src {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 12px;
    padding: 9px 11px;
    border: 1px solid var(--line);
    border-radius: 9px;
    background: var(--panel-2);
  }
  .tile {
    flex: none;
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: 8px;
    font: 700 11px var(--mono);
    color: color-mix(in srgb, var(--c) 72%, var(--ink));
    background: color-mix(in srgb, var(--c) 20%, var(--panel));
  }
  .who {
    flex: 1;
    min-width: 140px;
    font-weight: 600;
    font-size: 13px;
  }
  small {
    display: block;
    font-weight: 400;
    font-size: 11.5px;
    color: var(--muted);
  }
  .alias {
    display: flex;
    align-items: center;
    gap: 7px;
    font-size: 12px;
    color: var(--muted);
  }
  .alias input {
    width: 150px;
    height: 28px;
    color: var(--ink);
  }
  .bad {
    border-color: var(--red);
  }
  .err {
    flex-basis: 100%;
    color: var(--red);
  }
  .w {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12.5px;
  }
  .free {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 7px;
    font-size: 12.5px;
    color: var(--muted);
  }
  .free button {
    all: unset;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border: 1px dashed var(--line);
    border-radius: 8px;
    color: var(--ink);
    cursor: pointer;
  }
  .free button:hover {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .free button:focus-visible {
    outline: 2px solid var(--accent);
  }
  pre {
    margin: 4px 0 0;
    padding: 11px 13px;
    border-radius: 9px;
    background: var(--bg);
    font: 12.5px/1.55 var(--mono);
    color: var(--ink-2);
    overflow-x: auto;
  }
</style>
