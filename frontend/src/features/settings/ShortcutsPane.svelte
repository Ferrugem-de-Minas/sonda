<script lang="ts">
  import { tr } from '../../lib/i18n';
  import { prefs } from '../../state/prefs.svelte';
  import { keyNames, keysOf, PLACES, pressed, problem, SHORTCUTS, type Shortcut } from '../../lib/shortcuts';
  import Icon from '../../components/Icon.svelte';

  const custom = $derived(prefs.settings.shortcuts);
  let find = $state('');
  let listening = $state<string | null>(null);
  let wrong = $state<{ id: string; keys: string; text: string; clash?: string } | null>(null);
  const changed = $derived(Object.keys(custom).length);

  const words = (s: string) => s.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '');
  const groups = $derived(
    (Object.keys(PLACES) as Shortcut['place'][]).map((p) => ({ p, list: SHORTCUTS.filter((s) => s.place === p && words(`${s.label} ${keyNames(keysOf(s.id, custom)).join(' ')}`).includes(words(find))) })).filter((g) => g.list.length),
  );

  function set(id: string, keys: string, free?: string) {
    const next = { ...custom, [id]: keys, ...(free ? { [free]: '' } : {}) };
    for (const s of SHORTCUTS) if (next[s.id] === s.keys) delete next[s.id];
    prefs.setSettings({ shortcuts: next });
    listening = null;
    wrong = null;
  }
  function listen(e: KeyboardEvent) {
    if (!listening) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') return void ((listening = null), (wrong = null));
    if (e.key === 'Backspace' && !e.ctrlKey && !e.altKey && !e.metaKey) return set(listening, '');
    const keys = pressed(e);
    if (!keys) return;
    const bad = problem(listening, keys, custom);
    if (bad) wrong = { id: listening, keys, ...bad };
    else set(listening, keys);
  }
  function back(s: Shortcut) {
    const { [s.id]: _, ...rest } = custom;
    const bad = problem(s.id, s.keys, rest);
    prefs.setSettings({ shortcuts: bad?.clash ? { ...rest, [bad.clash]: '' } : rest });
  }
</script>

<svelte:window onkeydowncapture={listen} />

<div class="top">
  <input class="input" placeholder={tr('Procurar atalho…', 'Search shortcuts…')} aria-label={tr('Procurar atalho', 'Search shortcuts')} bind:value={find} />
  <button class="btn" disabled={!changed} onclick={() => prefs.setSettings({ shortcuts: {} })}>{tr('Voltar todos ao padrão', 'Reset all')}</button>
</div>
<p class="how">{tr('Clique nas teclas e aperte as novas. Backspace desliga o atalho e Esc desiste.', 'Click the keys and press the new ones. Backspace turns the shortcut off and Esc gives up.')}</p>
{#each groups as g (g.p)}
  <h3>{PLACES[g.p]}</h3>
  <ul>
    {#each g.list as s (s.id)}
      {@const keys = keyNames(keysOf(s.id, custom))}
      <li>
        <span class="lbl">{s.label}</span>
        {#if custom[s.id] !== undefined}<button class="btn sm icon ghost" title={tr('Voltar ao padrão', 'Reset')} aria-label={tr(`Voltar ${s.label} ao padrão`, `Reset ${s.label}`)} onclick={() => back(s)}><Icon name="undo" size={13} /></button>{/if}
        <button class="keys" class:on={listening === s.id} aria-label={tr(`Mudar o atalho de ${s.label}`, `Change the shortcut of ${s.label}`)} onclick={() => ((listening = listening === s.id ? null : s.id), (wrong = null))} onblur={() => setTimeout(() => !wrong && listening === s.id && (listening = null), 150)}>
          {#if listening === s.id}<span class="wait">{tr('Aperte as teclas…', 'Press the keys…')}</span>
          {:else if keys.length}{#each keys as k, i (i)}<kbd>{k}</kbd>{/each}
          {:else}<span class="off">{tr('desligado', 'off')}</span>{/if}
        </button>
        {#if wrong?.id === s.id}
          <p class="bad"><span>{#each keyNames(wrong.keys) as k, i (i)}<kbd>{k}</kbd>{/each}</span> {wrong.text}
            {#if wrong.clash}{@const w = wrong}<button class="link" onclick={() => set(w.id, w.keys, w.clash)}>{tr('Usar aqui e desligar lá', 'Use it here and turn that one off')}</button>{/if}</p>
        {/if}
      </li>
    {/each}
  </ul>
{:else}<p class="how">{tr('Nenhum atalho com esse nome.', 'No shortcut with that name.')}</p>{/each}

<style>
  .top {
    display: flex;
    gap: 8px;
    margin-top: 16px;
  }
  .top input {
    flex: 1;
  }
  .how {
    margin: 10px 0 0;
    color: var(--muted);
    font-size: 12.5px;
  }
  h3 {
    margin: 18px 0 4px;
    font: 600 13px var(--font);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 4px 0;
    border-bottom: 1px solid var(--line);
    font-size: 13px;
  }
  .lbl {
    flex: 1;
  }
  .keys {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
    min-width: 130px;
    min-height: 30px;
    padding: 3px 7px;
    border: 1px solid transparent;
    border-radius: 7px;
    background: none;
    color: var(--ink);
    font: inherit;
    cursor: pointer;
  }
  .keys:hover {
    border-color: var(--line);
    background: var(--panel-2);
  }
  .keys:focus-visible,
  .keys.on {
    border-color: var(--accent);
    outline: none;
  }
  .wait {
    color: var(--accent);
  }
  .off {
    color: var(--faint);
  }
  .bad {
    flex-basis: 100%;
    margin: 0 0 4px;
    color: var(--red);
    font-size: 12.5px;
  }
  .bad kbd {
    margin-right: 3px;
  }
  .link {
    padding: 0;
    border: 0;
    background: none;
    color: var(--accent);
    font: inherit;
    cursor: pointer;
  }
</style>
