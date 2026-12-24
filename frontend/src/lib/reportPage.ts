/**
 * Puts the numbers of the queries into a page written by Claude. The page is code from outside:
 * it runs in a frame of its own, and what it may do is written at its top, so it goes with the file too.
 */
import type { Cell, ResultSet } from '../api/types';
import { locale, tr } from './i18n';

export interface ReportData {
  /** The rows of each query, as objects. */
  data: Record<string, Record<string, Cell>[]>;
  columns: Record<string, string[]>;
  updatedAt: string;
}

export const MAX_HTML = 400_000;
export const MAX_ROWS = 5000;

/** What would be blocked, said before it fails in silence. In English: Claude reads it. */
export function problems(html: string): string[] {
  const out: string[] = [];
  const no = (re: RegExp, text: string) => re.test(html) && out.push(text);
  if (html.length > MAX_HTML) out.push(`the page has ${html.length} characters and the limit is ${MAX_HTML}; the rows come from the queries, not from the page`);
  if (!/<[a-z]/i.test(html)) out.push('this is not HTML');
  no(/<script\b[^>]*\ssrc\s*=/i, 'scripts can only be inside the page: remove <script src>');
  no(/<link\b/i, 'the page has no network: remove <link> and use system fonts and a <style>');
  no(/<(iframe|object|embed|frame|base)\b/i, 'iframe, object, embed and base are not allowed');
  no(/<meta\b[^>]*http-equiv/i, 'remove <meta http-equiv>: Sonda writes the policy of the page');
  no(/<[a-z][^<>]*\son[a-z]+\s*=\s*["'`]/i, 'attributes such as onclick are blocked: use addEventListener');
  no(/@import\b|url\(\s*["']?(https?:)?\/\//i, 'the page has no network: remove @import and url(http…)');
  no(/<(img|video|audio|source|image)\b[^>]*\s(src|srcset|href)\s*=\s*["']?(https?:)?\/\//i, 'the page has no network: draw with SVG or use data: images');
  no(/\b(fetch|importScripts|import)\s*\(|\b(XMLHttpRequest|WebSocket|EventSource|RTCPeerConnection|sendBeacon)\b/, 'the page has no network: remove fetch and the like; the rows are in sonda.data');
  no(/\b(localStorage|sessionStorage|indexedDB)\b|document\.cookie/, 'the page has no storage: remove localStorage and the like');
  no(/window\.open\s*\(|\blocation\s*(=[^=]|\.\s*(href\s*=[^=]|assign|replace))/, 'the page cannot navigate: remove window.open and location');
  return out;
}

/** The rows as the page gets them. Numbers that JavaScript would round stay as text. */
export function rowsOf(rs: ResultSet): Record<string, Cell>[] {
  return rs.rows.map((r) =>
    Object.fromEntries(
      rs.columns.map((c, i) => {
        const v = r[i];
        const n = typeof v === 'string' && c.kind === 'number' && v.trim() !== '' ? Number(v) : NaN;
        return [c.name, Number.isFinite(n) && Math.abs(n) <= Number.MAX_SAFE_INTEGER ? n : v];
      }),
    ),
  );
}

/** JSON that can sit inside a script: no value can close it or open another. */
export const safeJson = (v: unknown) => JSON.stringify(v).replace(/[<>&\u2028\u2029]/g, (c) => `\\u${c.charCodeAt(0).toString(16).padStart(4, '0')}`);

const POLICY = "default-src 'none'; script-src 'nonce-{nonce}'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data:; form-action 'none'; base-uri 'none'";
const nonceOf = () => crypto.randomUUID().replace(/-/g, '');

/** Tells the app that holds the page how it went; alone in a browser, there is nobody to tell. */
const REPORTS = `const tell = (kind, text) => parent !== window && parent.postMessage({ sonda: kind, text: String(text).slice(0, 500) }, '*');
addEventListener('error', (e) => tell('error', e.message || 'error'));
addEventListener('unhandledrejection', (e) => tell('error', (e.reason && e.reason.message) || e.reason));
addEventListener('securitypolicyviolation', (e) => tell('error', 'blocked: ' + e.violatedDirective + ' ' + e.blockedURI));
addEventListener('load', () => setTimeout(() => tell('ready', ''), 50));`;

/** The whole document. `file` adds the button that makes a PDF, for who opens it in a browser. */
export function compose(html: string, title: string, data: ReportData, file = false, nonce = nonceOf()): string {
  const script = (code: string) => `<script nonce="${nonce}">${code}</script>`;
  const text = (s: string) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;');
  const pdf = file
    ? `<style>#sonda-pdf{position:fixed;right:16px;bottom:16px;z-index:2147483647;font:500 14px system-ui,sans-serif;padding:9px 16px;border:0;border-radius:8px;background:#1f2a5a;color:#fff;cursor:pointer;box-shadow:0 4px 16px rgba(0,0,0,.25)}@media(max-width:640px){#sonda-pdf{position:static;display:block;margin:24px auto}}@media print{#sonda-pdf{display:none!important}}</style>` +
      script(`addEventListener('DOMContentLoaded',()=>{const b=document.createElement('button');b.id='sonda-pdf';b.textContent=${safeJson(tr('Salvar em PDF', 'Save as PDF'))};b.addEventListener('click',()=>print());document.body.append(b)})`)
    : '';
  // Before anything of the page: what comes later can only make the policy stricter.
  return [
    '<!doctype html>',
    '<meta charset="utf-8">',
    // Weak defaults, which the page's own styles win over.
    '<style>@media print{h1,h2,h3,h4{break-after:avoid}svg,figure,tr{break-inside:avoid}p{orphans:3;widows:3}}</style>',
    `<meta http-equiv="Content-Security-Policy" content="${POLICY.replace('{nonce}', nonce)}">`,
    '<meta name="viewport" content="width=device-width, initial-scale=1"><meta name="referrer" content="no-referrer">',
    /<title\b/i.test(html) ? '' : `<title>${text(title)}</title>`,
    '<style>*{print-color-adjust:exact;-webkit-print-color-adjust:exact}</style>',
    script(`(()=>{${REPORTS}\nwindow.sonda=Object.freeze(${safeJson({ ...data, locale })});})()`),
    pdf,
    html.replace(/^\s*<!doctype[^>]*>/i, '').replace(/<script\b/gi, `<script nonce="${nonce}"`),
  ].join('\n');
}

/** Columns that may say who someone is, or hold a secret: worth a look before the file leaves. */
const PERSONAL = /mail|cpf|cnpj|passport|\bssn\b|phone|telefone|celular|whats|endere[cç]o|address|nascimento|birth|senha|passw|token|secret|segredo|card_?num|cart[aã]o|iban/i;
export const personal = (d: ReportData) => Object.entries(d.columns).flatMap(([q, cols]) => cols.filter((c) => PERSONAL.test(c)).map((c) => `${q}.${c}`));
export const contents = (d: ReportData) =>
  Object.entries(d.columns).map(([q, cols]) => `${q}: ${d.data[q].length.toLocaleString(locale)} ${d.data[q].length === 1 ? tr('linha', 'row') : tr('linhas', 'rows')} (${cols.join(', ')})`);

export interface Draft {
  title: string;
  /** Without SQL, they are the ones the person gave. */
  queries: { name: string; sql: string }[];
  html: string;
}

const HEAD = /<script\b[^>]*type\s*=\s*["']application\/sonda["'][^>]*>([\s\S]*?)<\/script\s*>/i;

/** A report in the assistant's answer: a page that starts by saying its title and queries. */
export function readDraft(text: string): Draft | null {
  const head = HEAD.exec(text);
  if (!head) return null;
  try {
    const { title, queries } = JSON.parse(head[1]) as { title?: unknown; queries?: Record<string, unknown> | unknown[] };
    const list = Array.isArray(queries) ? queries.map((name) => ({ name: String(name), sql: '' })) : Object.entries(queries ?? {}).map(([name, sql]) => ({ name, sql: String(sql) }));
    if (typeof title !== 'string' || !title.trim() || !list.length) return null;
    return { title: title.trim(), queries: list, html: text.replace(HEAD, '').trim() };
  } catch {
    return null;
  }
}
/** The same report as text, for the assistant to change. */
export const writeDraft = (d: Draft) =>
  `<script type="application/sonda">\n${JSON.stringify({ title: d.title, queries: d.queries.some((q) => q.sql) ? Object.fromEntries(d.queries.map((q) => [q.name, q.sql])) : d.queries.map((q) => q.name) }, null, 1).replace(/<\//g, '<\\/')}\n</script>\n${d.html}`;

/** The looks of a report that the assistant knows by name (see REPORT_RULES in claude_code.rs). */
export const reportStyles = () => [
  { id: 'Executive', label: tr('Executivo', 'Executive'), hint: tr('sóbrio, para a diretoria', 'sober, for a board') },
  { id: 'Editorial', label: 'Editorial', hint: tr('como uma revista de negócios', 'like a business magazine') },
  { id: 'Dark', label: tr('Escuro', 'Dark'), hint: tr('números enormes, para o telão', 'huge numbers, for a big screen') },
  { id: 'Minimal', label: tr('Minimalista', 'Minimal'), hint: tr('só o essencial, com muito espaço', 'only the essential, with a lot of space') },
];
export const inStyle = (id: string) => (id ? tr(`\nEstilo: ${id}`, `\nStyle: ${id}`) : '');
