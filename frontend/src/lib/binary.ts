import { locale, tr } from './i18n';
import { hexBytes } from './geo';

/** The bytes of a binary cell, whichever way the driver spelled them. */
export function cellBytes(v: unknown): Uint8Array | null {
  if (typeof v !== 'string') return null;
  const m = /^data:[^;,]+;base64,(.*)$/s.exec(v.trim());
  if (m) {
    try {
      const bin = atob(m[1]);
      const out = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
      return out;
    } catch {
      return null;
    }
  }
  return hexBytes(v);
}

const starts = (b: Uint8Array, sig: number[], at = 0) => sig.every((x, i) => b[at + i] === x);

/** A picture the page can show, by its first bytes. */
export function imageMime(b: Uint8Array): string | null {
  if (starts(b, [0x89, 0x50, 0x4e, 0x47])) return 'image/png';
  if (starts(b, [0xff, 0xd8, 0xff])) return 'image/jpeg';
  if (starts(b, [0x47, 0x49, 0x46, 0x38])) return 'image/gif';
  if (starts(b, [0x52, 0x49, 0x46, 0x46]) && starts(b, [0x57, 0x45, 0x42, 0x50], 8)) return 'image/webp';
  if (starts(b, [0x42, 0x4d])) return 'image/bmp';
  if (starts(b, [0x00, 0x00, 0x01, 0x00])) return 'image/x-icon';
  if (b.length > 12 && starts(b, [0x66, 0x74, 0x79, 0x70], 4) && /avif|avis/.test(String.fromCharCode(...b.slice(8, 12)))) return 'image/avif';
  const head = new TextDecoder().decode(b.slice(0, 256)).trimStart();
  if (/^(<\?xml[^>]*>\s*)?(<!--[\s\S]*?-->\s*)*<svg[\s>]/i.test(head)) return 'image/svg+xml';
  return null;
}

/** What kind of file the bytes look like, for the file name and the label. */
export function fileKind(b: Uint8Array): { label: string; ext: string; mime: string } {
  const img = imageMime(b);
  if (img) return { label: img.split('/')[1].replace('svg+xml', 'svg').replace('x-icon', 'ico').toUpperCase(), ext: img.split('/')[1].replace('svg+xml', 'svg').replace('x-icon', 'ico').replace('jpeg', 'jpg'), mime: img };
  if (starts(b, [0x25, 0x50, 0x44, 0x46])) return { label: 'PDF', ext: 'pdf', mime: 'application/pdf' };
  if (starts(b, [0x50, 0x4b, 0x03, 0x04])) return { label: 'ZIP', ext: 'zip', mime: 'application/zip' };
  if (starts(b, [0x1f, 0x8b])) return { label: 'GZIP', ext: 'gz', mime: 'application/gzip' };
  return { label: tr('binário', 'binary'), ext: 'bin', mime: 'application/octet-stream' };
}

export function dataUrl(b: Uint8Array, mime: string): string {
  let s = '';
  for (let i = 0; i < b.length; i += 0x8000) s += String.fromCharCode(...b.subarray(i, i + 0x8000));
  return `data:${mime};base64,${btoa(s)}`;
}

export function byteSize(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toLocaleString(locale, { maximumFractionDigits: 1 })} KB`;
  return `${(n / 1024 / 1024).toLocaleString(locale, { maximumFractionDigits: 1 })} MB`;
}

/** Offset, 16 bytes in hex and the printable characters, one line each. */
export function hexDump(b: Uint8Array, limit = 4096): string {
  const n = Math.min(b.length, limit);
  const lines: string[] = [];
  for (let o = 0; o < n; o += 16) {
    const row = b.subarray(o, Math.min(o + 16, n));
    const hex = Array.from(row, (x) => x.toString(16).padStart(2, '0')).join(' ');
    const asc = Array.from(row, (x) => (x >= 32 && x < 127 ? String.fromCharCode(x) : '·')).join('');
    lines.push(`${o.toString(16).padStart(8, '0')}  ${hex.padEnd(47, ' ')}  ${asc}`);
  }
  return lines.join('\n');
}
