<script lang="ts">
  import { locale, tr } from '../../lib/i18n';
  import { ROW_HEIGHT, prefs } from '../../state/prefs.svelte';
  import type { Settings } from '../../state/types';
  import { ui } from '../../state/ui.svelte';
  import { allThemes, swatch, applyTheme, themeById } from '../../lib/themes.svelte';
  import ExtensionsPane from './ExtensionsPane.svelte';
  import ShortcutsPane from './ShortcutsPane.svelte';
  import Icon from '../../components/Icon.svelte';

  const systemDark = () => window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? true;

  let { start = 'look' }: { start?: string } = $props();
  const PANES = [['look', tr('Aparência', 'Appearance')], ['keys', tr('Atalhos', 'Shortcuts')], ['extensions', tr('Extensões', 'Extensions')]] as const;
  // svelte-ignore state_referenced_locally
  let pane = $state<string>(start);

  // Pointing at a theme shows it on the whole app; leaving puts the chosen one back.
  let preview = $state<string | null>(null);
  $effect(() => {
    applyTheme(preview ?? prefs.settings.theme, systemDark());
  });

  const options = $derived([{ id: 'auto', name: tr('Automático', 'Automatic'), note: tr('Noite ou Dia, como o sistema', 'Night or Day, like the system') }, ...allThemes()]);

  function pick(id: string) {
    preview = null;
    prefs.setSettings({ theme: id });
  }

  const density: { id: Settings['density']; label: string }[] = [
    { id: 'compact', label: tr('Compacta', 'Compact') },
    { id: 'normal', label: 'Normal' },
    { id: 'comfortable', label: tr('Folgada', 'Relaxed') },
  ];
  const limits = [200, 500, 1000, 2000, 5000, 10000];

  function sw(id: string) {
    if (id === 'auto') return null;
    return swatch(themeById(id));
  }
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (ui.dialog = null)} />

<div class="modal-backdrop" role="presentation" onclick={() => (ui.dialog = null)}></div>
<div class="modal settings" role="dialog" aria-modal="true" aria-labelledby="settitle" style:--w="720px">
  <header>
    <h2 id="settitle"><Icon name="gear" size={17} />{tr('Aparência e preferências', 'Appearance and preferences')}</h2>
    <button class="btn icon ghost" aria-label={tr('Fechar', 'Close')} onclick={() => (ui.dialog = null)}><Icon name="close" size={14} /></button>
  </header>

  <div class="panes" role="tablist">
    {#each PANES as [id, label] (id)}<button role="tab" aria-selected={pane === id} class:on={pane === id} onclick={() => (pane = id)}>{label}</button>{/each}
  </div>

  <div class="body scroll-thin">
    {#if pane === 'keys'}<ShortcutsPane />{:else if pane === 'extensions'}<ExtensionsPane />{:else}
    <section>
      <h3>{tr('Tema', 'Theme')}</h3>
      <!-- svelte-ignore a11y_interactive_supports_focus -->
      <div class="themes" role="radiogroup" aria-label={tr('Tema', 'Theme')} onpointerleave={() => (preview = null)}>
        {#each options as t (t.id)}
          {@const s = sw(t.id)}
          <button
            class="theme"
            class:on={prefs.settings.theme === t.id}
            role="radio"
            aria-checked={prefs.settings.theme === t.id}
            onclick={() => pick(t.id)}
            onpointerenter={() => (preview = t.id)}
            onfocus={() => (preview = t.id)}
            onblur={() => (preview = null)}
          >
            {#if s}
              <span class="mini" style:--b={s.bg} style:--p={s.panel} style:--i={s.ink} style:--a={s.accent} style:--t={s.teal} style:--y={s.yellow} style:--l={s.line} aria-hidden="true">
                <span class="side"><i></i><i></i><i class="hl"></i><i></i></span>
                <span class="code">
                  <i style="width:34%;background:var(--a)"></i><i style="width:46%;background:var(--i);opacity:.55"></i>
                  <i style="width:22%;background:var(--a)"></i><i style="width:38%;background:var(--y)"></i>
                  <i class="row"></i><i class="row sel"></i><i class="row"></i>
                </span>
              </span>
            {:else}
              <span class="mini auto" aria-hidden="true">
                <span class="half dark"></span>
                <span class="half light"></span>
              </span>
            {/if}
            <span class="name">{t.name}{#if prefs.settings.theme === t.id}<Icon name="check" size={13} />{/if}</span>
            <span class="note">{t.note}</span>
          </button>
        {/each}
      </div>
    </section>

    <section class="two">
      <div>
        <h3>{tr('Texto', 'Text')}</h3>
        <label class="range">
          <span>{tr('Editor SQL', 'SQL editor')} <b>{prefs.settings.editorFont}px</b></span>
          <input type="range" min="11" max="20" step="0.5" value={prefs.settings.editorFont} oninput={(e) => prefs.setSettings({ editorFont: Number((e.target as HTMLInputElement).value) })} />
        </label>
        <label class="range">
          <span>{tr('Grade de resultados', 'Results grid')} <b>{prefs.settings.gridFont}px</b></span>
          <input type="range" min="10.5" max="17" step="0.5" value={prefs.settings.gridFont} oninput={(e) => prefs.setSettings({ gridFont: Number((e.target as HTMLInputElement).value) })} />
        </label>
        <div class="sample" style:font-size="{prefs.settings.gridFont}px" style:--rh="{ROW_HEIGHT[prefs.settings.density]}px">
          <span>id</span><span>{tr('nome', 'name')}</span><span class="n">total</span>
          <span>1</span><span>Ana Souza</span><span class="n">1.250,00</span>
          <span>2</span><span>Bruno Lima</span><span class="n">98,40</span>
        </div>
      </div>
      <div>
        <h3>{tr('Grade', 'Grid')}</h3>
        <div class="seg" role="radiogroup" aria-label={tr('Altura das linhas', 'Row height')}>
          {#each density as o (o.id)}
            <button role="radio" aria-checked={prefs.settings.density === o.id} class:on={prefs.settings.density === o.id} onclick={() => prefs.setSettings({ density: o.id })}>{o.label}</button>
          {/each}
        </div>
        <label class="field">
          <span>{tr('Linhas por consulta', 'Rows per query')}</span>
          <select class="input" value={prefs.settings.rowLimit} onchange={(e) => prefs.setSettings({ rowLimit: Number((e.target as HTMLSelectElement).value) })}>
            {#each limits as n (n)}<option value={n}>{n.toLocaleString(locale)}</option>{/each}
          </select>
          <small>{tr('O resto chega ao rolar ou em “Carregar mais”.', 'The rest arrives as you scroll or with “Load more”.')}</small>
        </label>
        <h3 class="gap">{tr('Transações', 'Transactions')}</h3>
        <label class="check">
          <input type="checkbox" checked={prefs.settings.manualCommit} onchange={(e) => prefs.setSettings({ manualCommit: (e.target as HTMLInputElement).checked })} />
          <span>{tr('Novos editores começam no modo manual', 'New editors start in manual mode')}<small>{tr('As alterações esperam Confirmar ou Desfazer. Não vale para o ClickHouse.', "Changes wait for Commit or Roll back. Doesn't apply to ClickHouse.")}</small></span>
        </label>
      </div>
    </section>
    {/if}
  </div>
</div>

<style>
  .panes {
    display: flex;
    gap: 4px;
    padding: 0 18px;
    border-bottom: 1px solid var(--line);
  }
  .panes button {
    margin-bottom: -1px;
    padding: 9px 6px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: none;
    color: var(--muted);
    font: 500 13px var(--font);
    cursor: pointer;
  }
  .panes button.on {
    border-color: var(--accent);
    color: var(--ink);
  }
  .panes button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -3px;
  }
  .settings {
    padding: 0;
    top: 50%;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 16px 16px 12px 22px;
    border-bottom: 1px solid var(--line);
  }
  header h2 {
    display: flex;
    align-items: center;
    gap: 9px;
    margin: 0;
  }
  .body {
    overflow: auto;
    padding: 6px 22px 22px;
  }
  h3 {
    margin: 16px 0 10px;
    font: 600 11.5px var(--font);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--muted);
  }
  h3.gap {
    margin-top: 20px;
  }
  .themes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(146px, 1fr));
    gap: 10px;
  }
  .theme {
    all: unset;
    box-sizing: border-box;
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 7px 7px 9px;
    border-radius: 10px;
    border: 1px solid var(--line);
    background: var(--panel-2);
    cursor: pointer;
    transition:
      border-color 0.12s,
      transform 0.12s;
  }
  .theme:hover {
    border-color: var(--faint);
    transform: translateY(-1px);
  }
  .theme:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  .theme.on {
    border-color: var(--accent);
    box-shadow: 0 0 0 1px var(--accent);
  }
  .mini {
    display: flex;
    height: 70px;
    margin-bottom: 6px;
    border-radius: 6px;
    overflow: hidden;
    background: var(--b);
    border: 1px solid var(--l);
  }
  .mini .side {
    width: 30%;
    display: flex;
    flex-direction: column;
    gap: 5px;
    padding: 8px 6px;
    background: var(--p);
    border-right: 1px solid var(--l);
  }
  .mini .side i {
    height: 4px;
    border-radius: 2px;
    background: var(--i);
    opacity: 0.35;
  }
  .mini .side i.hl {
    background: var(--a);
    opacity: 1;
  }
  .mini .code {
    flex: 1;
    display: flex;
    flex-wrap: wrap;
    align-content: flex-start;
    gap: 4px 5px;
    padding: 8px;
  }
  .mini .code i {
    height: 4px;
    border-radius: 2px;
  }
  .mini .code i.row {
    width: 100%;
    height: 6px;
    background: var(--p);
    border-radius: 1px;
  }
  .mini .code i.row:first-of-type {
    margin-top: 4px;
  }
  .mini .code i.sel {
    background: color-mix(in srgb, var(--t) 35%, transparent);
    box-shadow: inset 2px 0 0 var(--t);
  }
  .mini.auto {
    border-color: var(--line);
  }
  .half {
    flex: 1;
  }
  .half.dark {
    background: linear-gradient(135deg, #0b1433 55%, #6273f2 55% 62%, #0b1433 62%);
  }
  .half.light {
    background: linear-gradient(135deg, #eef0f7 55%, #3b4fd8 55% 62%, #eef0f7 62%);
  }
  .name {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 0 3px;
    font: 600 13px var(--font);
    color: var(--ink);
  }
  .name :global(svg) {
    color: var(--accent);
  }
  .note {
    padding: 0 3px;
    font-size: 11.5px;
    color: var(--muted);
  }
  .two {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 26px;
  }
  .range {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 12px;
    font-size: 13px;
    color: var(--ink-2);
  }
  .range span {
    display: flex;
    justify-content: space-between;
  }
  .range b {
    font: 600 12px var(--mono);
    color: var(--accent);
  }
  input[type='range'] {
    accent-color: var(--accent);
    width: 100%;
  }
  .sample {
    display: grid;
    grid-template-columns: 34px 1fr auto;
    border: 1px solid var(--line);
    border-radius: 7px;
    overflow: hidden;
    font-family: var(--mono);
    background: var(--panel);
  }
  .sample span {
    padding: 0 9px;
    line-height: var(--rh);
    border-bottom: 1px solid var(--line-soft);
    color: var(--ink-2);
    white-space: nowrap;
    transition: line-height 0.15s;
  }
  .sample span:nth-child(-n + 3) {
    background: var(--panel-2);
    font-family: var(--font);
    font-weight: 600;
    color: var(--ink);
  }
  .sample .n {
    text-align: right;
  }
  .seg {
    display: inline-flex;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--panel-2);
    margin-bottom: 14px;
  }
  .seg button {
    all: unset;
    padding: 4px 12px;
    border-radius: 6px;
    font-size: 13px;
    color: var(--muted);
    cursor: pointer;
  }
  .seg button:hover {
    color: var(--ink);
  }
  .seg button:focus-visible {
    outline: 2px solid var(--accent);
  }
  .seg button.on {
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 13px;
    color: var(--ink-2);
  }
  .field select {
    width: 140px;
  }
  small {
    display: block;
    font-size: 11.5px;
    color: var(--faint);
  }
  .check {
    display: flex;
    gap: 9px;
    align-items: flex-start;
    font-size: 13px;
    color: var(--ink-2);
    cursor: pointer;
  }
  .check input {
    margin-top: 3px;
    accent-color: var(--accent);
  }
  @media (max-width: 640px) {
    .two {
      grid-template-columns: 1fr;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .theme,
    .sample span {
      transition: none;
    }
  }
</style>
