/** The diagram as a file that opens anywhere: the styles go inside it. */
import { saveMadeFile } from '../../api';
import type { Rect } from './geometry';

const STYLE_PROPS = ['fill', 'stroke', 'stroke-width', 'stroke-dasharray', 'opacity', 'font-family', 'font-size', 'font-weight', 'text-anchor', 'dominant-baseline', 'paint-order'];

function standalone(world: SVGGElement, b: Rect) {
  const pad = 32;
  const w = Math.ceil(b.x2 - b.x1 + pad * 2);
  const h = Math.ceil(b.y2 - b.y1 + pad * 2);
  const clone = world.cloneNode(true) as SVGGElement;
  const src = [world, ...world.querySelectorAll('*')];
  const dst = [clone, ...clone.querySelectorAll('*')];
  src.forEach((el, i) => {
    const cs = getComputedStyle(el);
    const out = dst[i] as SVGElement;
    out.removeAttribute('class');
    out.style.cssText = STYLE_PROPS.map((p) => `${p}:${cs.getPropertyValue(p)}`).join(';');
  });
  clone.querySelectorAll('.hit, [data-noexport]').forEach((n) => n.remove());
  clone.setAttribute('transform', `translate(${pad - b.x1} ${pad - b.y1})`);
  const bg = getComputedStyle(world).getPropertyValue('--bg').trim() || '#ffffff';
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 ${w} ${h}"><rect width="100%" height="100%" fill="${bg}"/>${new XMLSerializer().serializeToString(clone)}</svg>`;
  return { svg, w, h };
}

/** Saves it and says where; null when the person gave up. */
export async function savePicture(world: SVGGElement, b: Rect, kind: 'svg' | 'png', name: string): Promise<string | null> {
  const made = standalone(world, b);
  if (kind === 'svg') return saveMadeFile({ text: made.svg }, `${name}.svg`, 'SVG');
  const img = new Image();
  img.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(made.svg)}`;
  await img.decode();
  const scale = Math.min(2, 16000 / Math.max(made.w, made.h));
  const canvas = document.createElement('canvas');
  canvas.width = Math.round(made.w * scale);
  canvas.height = Math.round(made.h * scale);
  canvas.getContext('2d')!.drawImage(img, 0, 0, canvas.width, canvas.height);
  return saveMadeFile({ dataUrl: canvas.toDataURL('image/png') }, `${name}.png`, 'PNG');
}
