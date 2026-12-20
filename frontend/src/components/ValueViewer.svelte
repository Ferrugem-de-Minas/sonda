<script lang="ts">
  import { locale, tr } from '../lib/i18n';
  import type { Cell, ColumnInfo } from '../lib/types';
  import { describe, isSpatialType, parseGeometry, type Geo } from '../lib/geo';
  import { byteSize, cellBytes, dataUrl, fileKind, hexDump, imageMime } from '../lib/binary';
  import { saveMadeFile } from '../lib/api';
  import { app } from '../lib/state.svelte';
  import Icon from './Icon.svelte';
  import JsonTree from './JsonTree.svelte';
  import GeoMap from './GeoMap.svelte';

  type Tab = 'texto' | 'json' | 'imagem' | 'mapa' | 'hex';

  let {
    value,
    col,
    row,
    column = [],
    selected = [],
    onCopy,
    onClose,
  }: {
    value: Cell;
    col: ColumnInfo;
    /** Position of the row in the grid, from 0. */
    row: number;
    /** Every loaded value of this column, in grid order, for the map. */
    column?: Cell[];
    /** Grid rows selected in this column, for the map. */
    selected?: number[];
    onCopy: (text: string, label?: string) => void;
    onClose: () => void;
  } = $props();

  const showType = (t: string) => (t === t.toUpperCase() ? t.toLowerCase() : t);
  const isNull = $derived(value === null || value === undefined);

  const parsedJson = $derived.by((): { ok: true; v: unknown } | null => {
    if (isNull || typeof value !== 'string') return null;
    const s = value.trim();
    if (col.kind !== 'json' && !(s.startsWith('{') || s.startsWith('['))) return null;
    try {
      const v = JSON.parse(s);
      return v !== null && typeof v === 'object' ? { ok: true, v } : null;
    } catch {
      return null;
    }
  });

  const bytes = $derived(isNull || (col.kind !== 'binary' && !(typeof value === 'string' && value.startsWith('data:')) && !isSpatialType(col.typeName)) ? null : cellBytes(value));
  const mime = $derived(bytes ? imageMime(bytes) : null);
  const image = $derived(bytes && mime ? dataUrl(bytes, mime) : null);
  const geo = $derived(isNull ? null : parseGeometry(value, col.typeName));

  const tabs = $derived.by(() => {
    const t: { id: Tab; label: string; icon: string }[] = [];
    if (geo) t.push({ id: 'mapa', label: tr('Mapa', 'Map'), icon: 'map' });
    if (image) t.push({ id: 'imagem', label: tr('Imagem', 'Image'), icon: 'image' });
    if (parsedJson) t.push({ id: 'json', label: 'JSON', icon: 'braces' });
    t.push({ id: 'texto', label: tr('Texto', 'Text'), icon: 'sql' });
    if (bytes) t.push({ id: 'hex', label: 'Hex', icon: 'hex' });
    return t;
  });

  let chosen = $state<Tab | null>(null);
  // A different kind of value falls back to its best view; the same kind keeps the tab the user picked.
  const tab = $derived(chosen && tabs.some((t) => t.id === chosen) ? chosen : tabs[0].id);

  const text = $derived.by(() => {
    if (isNull) return 'NULL';
    if (parsedJson) return JSON.stringify(parsedJson.v, null, 2);
    return String(value);
  });

  // JSON tree
  let openDepth = $state(2);
  let treeKey = $state(0);
  function expand(d: number) {
    openDepth = d;
    treeKey++;
  }

  // Image
  let dims = $state<string | null>(null);
  let zoomFit = $state(true);

  // Map: this value, the selected rows or every loaded row.
  let mapAll = $state(false);
  const mapItems = $derived.by(() => {
    if (!geo) return [];
    const label = (r: number) => tr(`${col.name} · linha ${r + 1}`, `${col.name} · row ${r + 1}`);
    const idx = mapAll ? column.map((_, i) => i) : selected.length > 1 ? selected : [row];
    const out: { geo: Geo; current: boolean; label: string }[] = [];
    for (const r of idx.slice(0, 5000)) {
      const g = r === row ? geo : parseGeometry(column[r], col.typeName);
      if (g) out.push({ geo: g, current: r === row, label: label(r) });
    }
    return out;
  });
  const mapCount = $derived(mapItems.length);

  async function saveFile() {
    if (!bytes) return;
    const k = fileKind(bytes);
    try {
      const where = await saveMadeFile({ dataUrl: dataUrl(bytes, k.mime) }, tr(`${col.name}-linha-${row + 1}.${k.ext}`, `${col.name}-row-${row + 1}.${k.ext}`), k.label);
      if (where) app.notify(tr(`Arquivo salvo: ${where}`, `File saved: ${where}`), 'ok');
    } catch (e) {
      app.notify(String((e as Error).message ?? e), 'error');
    }
  }

  // Resizable width, kept between values.
  let width = $state(Number(localStorage.getItem('sonda.viewerW')) || 440);
  function startResize(e: PointerEvent) {
    e.preventDefault();
    const x0 = e.clientX;
    const w0 = width;
    const max = Math.max(320, window.innerWidth * 0.7);
    const mv = (ev: PointerEvent) => (width = Math.round(Math.min(max, Math.max(300, w0 - (ev.clientX - x0)))));
    const up = () => {
      window.removeEventListener('pointermove', mv);
      window.removeEventListener('pointerup', up);
      localStorage.setItem('sonda.viewerW', String(width));
    };
    window.addEventListener('pointermove', mv);
    window.addEventListener('pointerup', up);
  }
  function resizeKey(e: KeyboardEvent) {
    if (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight') return;
    e.preventDefault();
    width = Math.min(window.innerWidth * 0.7, Math.max(300, width + (e.key === 'ArrowLeft' ? 40 : -40)));
    localStorage.setItem('sonda.viewerW', String(width));
  }
</script>

<aside class="viewer" style:width="{width}px">
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div class="handle" role="separator" aria-orientation="vertical" aria-label={tr('Largura do painel', 'Panel width')} tabindex="0" onpointerdown={startResize} onkeydown={resizeKey}></div>
  <header>
    <div class="who">
      <strong>{col.name}</strong>
      <span class="mono vt">{showType(col.typeName)} {tr('· linha', '· row')} {row + 1}{#if bytes} · {byteSize(bytes.length)}{/if}</span>
    </div>
    <div class="vbtns">
      {#if bytes}<button class="btn sm" onclick={saveFile} title={tr('Salvar o conteúdo como arquivo', 'Save the content as a file')}><Icon name="download" size={14} />{tr('Salvar', 'Save')}</button>{/if}
      <button class="btn sm" onclick={() => onCopy(isNull ? '' : tab === 'texto' || tab === 'json' ? text : String(value))}><Icon name="copy" size={14} />{tr('Copiar', 'Copy')}</button>
      <button class="btn sm icon ghost" aria-label={tr('Fechar', 'Close')} title={tr('Fechar (Esc)', 'Close (Esc)')} onclick={onClose}><Icon name="close" size={14} /></button>
    </div>
  </header>
  {#if tabs.length > 1}
    <div class="tabs" role="tablist" aria-label={tr('Como ver o valor', 'How to view the value')}>
      {#each tabs as t (t.id)}
        <button role="tab" aria-selected={tab === t.id} class:on={tab === t.id} onclick={() => (chosen = t.id)}><Icon name={t.icon} size={13} />{t.label}</button>
      {/each}
    </div>
  {/if}

  {#if tab === 'mapa' && geo}
    <div class="mapbar">
      <span class="mono">{describe(geo)}</span>
      <span class="grow"></span>
      {#if column.length > 1}
        <label class="tg" title={tr('Mostra no mesmo mapa os valores das outras linhas já carregadas', 'Shows the values of the other loaded rows on the same map')}><input type="checkbox" bind:checked={mapAll} />{tr('Todas as linhas carregadas', 'All loaded rows')}</label>
      {/if}
    </div>
    {#if mapCount > 1}<p class="hint">{mapCount.toLocaleString(locale)} {tr('valores no mapa; o desta linha está em destaque.', "values on the map; this row's value is highlighted.")}</p>{/if}
    <GeoMap items={mapItems} />
  {:else if tab === 'imagem' && image}
    <div class="imgbar">
      <span>{mime?.split('/')[1].toUpperCase().replace('SVG+XML', 'SVG').replace('X-ICON', 'ICO')}{#if dims} · {dims}{/if}</span>
      <span class="grow"></span>
      <label class="tg"><input type="checkbox" bind:checked={zoomFit} />{tr('Caber no painel', 'Fit to panel')}</label>
    </div>
    <div class="img scroll-thin" class:fit={zoomFit}>
      <img
        src={image}
        alt={tr(`Conteúdo de ${col.name}`, `Content of ${col.name}`)}
        onload={(e) => {
          const i = e.currentTarget as HTMLImageElement;
          dims = `${i.naturalWidth} × ${i.naturalHeight} px`;
        }}
      />
    </div>
  {:else if tab === 'json' && parsedJson}
    <div class="imgbar">
      <span>{Array.isArray(parsedJson.v) ? tr(`lista de ${(parsedJson.v as unknown[]).length}`, `list of ${(parsedJson.v as unknown[]).length}`) : tr(`objeto com ${Object.keys(parsedJson.v as object).length} chaves`, `object with ${Object.keys(parsedJson.v as object).length} keys`)}</span>
      <span class="grow"></span>
      <button class="link" onclick={() => expand(99)}>{tr('expandir tudo', 'expand all')}</button>
      <button class="link" onclick={() => expand(1)}>{tr('recolher', 'collapse')}</button>
    </div>
    <div class="tree scroll-thin">
      {#key treeKey}
        <JsonTree value={parsedJson.v} {openDepth} onPick={(p) => onCopy(p, tr(`Caminho copiado: ${p}`, `Path copied: ${p}`))} />
      {/key}
    </div>
    <p class="hint foot">{tr('Clique numa chave para copiar o caminho dela.', 'Click a key to copy its path.')}</p>
  {:else if tab === 'hex' && bytes}
    <pre class="hex scroll-thin">{hexDump(bytes)}</pre>
    {#if bytes.length > 4096}<p class="hint foot">{tr('Mostrando os primeiros 4 KB de', 'Showing the first 4 KB of')} {byteSize(bytes.length)}{tr('. Use Salvar para o arquivo inteiro.', '. Use Save for the whole file.')}</p>{/if}
  {:else}
    <pre class="scroll-thin" class:isnull={isNull}>{text}</pre>
  {/if}
</aside>

<style>
  .viewer {
    position: relative;
    max-width: 70%;
    min-width: 300px;
    border-left: 1px solid var(--line);
    background: var(--panel-2);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .handle {
    position: absolute;
    left: -4px;
    top: 0;
    bottom: 0;
    width: 8px;
    cursor: col-resize;
    z-index: 5;
    outline: none;
  }
  .handle:hover,
  .handle:focus-visible {
    background: linear-gradient(90deg, transparent 3px, var(--accent) 3px, var(--accent) 5px, transparent 5px);
  }
  header {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line);
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .who strong {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .vt {
    font-size: 11px;
    color: var(--muted);
  }
  .vbtns {
    display: flex;
    gap: 4px;
    flex: none;
  }
  .tabs {
    display: flex;
    gap: 2px;
    padding: 6px 8px 0;
    border-bottom: 1px solid var(--line);
  }
  .tabs button {
    all: unset;
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 5px 10px 7px;
    font-size: 12px;
    color: var(--muted);
    cursor: pointer;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
  }
  .tabs button:hover {
    color: var(--ink);
  }
  .tabs button:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
    border-radius: 4px;
  }
  .tabs button.on {
    color: var(--ink);
    border-bottom-color: var(--accent);
  }
  pre {
    margin: 0;
    padding: 12px;
    flex: 1;
    overflow: auto;
    font: 12.5px/1.55 var(--mono);
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  pre.isnull {
    color: var(--faint);
  }
  pre.hex {
    white-space: pre;
    font-size: 11.5px;
    color: var(--ink-2);
  }
  .mapbar,
  .imgbar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 10px;
    font-size: 11.5px;
    color: var(--muted);
    border-bottom: 1px solid var(--line-soft);
  }
  .grow {
    flex: 1;
  }
  .tg {
    display: flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
  }
  .tg input {
    accent-color: var(--accent);
  }
  .hint {
    margin: 0;
    padding: 5px 10px;
    font-size: 11.5px;
    color: var(--muted);
  }
  .hint.foot {
    border-top: 1px solid var(--line-soft);
  }
  .img {
    flex: 1;
    overflow: auto;
    display: grid;
    place-items: center;
    padding: 14px;
    background:
      repeating-conic-gradient(color-mix(in srgb, var(--ink) 6%, transparent) 0 25%, transparent 0 50%) 0 0 / 16px 16px,
      var(--panel);
  }
  .img.fit img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
  }
  .img img {
    image-rendering: auto;
    box-shadow: 0 1px 8px rgb(0 0 0 / 0.25);
  }
  .tree {
    flex: 1;
    overflow: auto;
    padding: 10px 12px;
  }
  .link {
    all: unset;
    color: var(--accent);
    cursor: pointer;
    font-size: 11.5px;
  }
  .link:hover,
  .link:focus-visible {
    text-decoration: underline;
  }
</style>
