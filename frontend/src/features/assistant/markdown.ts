// A small Markdown reader for the assistant's answers. It returns blocks to
// render with Svelte, so nothing from the answer is ever inserted as HTML.

export type Inline = { t: 'text' | 'code' | 'b' | 'i'; v: string };

export type Block =
  | { type: 'p'; parts: Inline[] }
  | { type: 'h'; parts: Inline[] }
  | { type: 'list'; ordered: boolean; items: Inline[][] }
  | { type: 'code'; lang: string; text: string; /** The answer already got to its end. */ closed: boolean }
  | { type: 'table'; head: Inline[][]; rows: Inline[][][] }
  | { type: 'quote'; parts: Inline[] };

export function inline(s: string): Inline[] {
  const out: Inline[] = [];
  const re = /(`+)([\s\S]*?)\1|\*\*([^*]+)\*\*|__([^_]+)__|\*([^*\s][^*]*)\*/g;
  let last = 0;
  for (let m = re.exec(s); m; m = re.exec(s)) {
    if (m.index > last) out.push({ t: 'text', v: s.slice(last, m.index) });
    if (m[1]) out.push({ t: 'code', v: m[2] });
    else if (m[3] ?? m[4]) out.push({ t: 'b', v: (m[3] ?? m[4])! });
    else out.push({ t: 'i', v: m[5] });
    last = m.index + m[0].length;
  }
  if (last < s.length) out.push({ t: 'text', v: s.slice(last) });
  return out;
}

const cells = (line: string) =>
  line
    .trim()
    .replace(/^\||\|$/g, '')
    .split('|')
    .map((c) => inline(c.trim()));

export function parse(md: string): Block[] {
  const lines = md.replace(/\r\n/g, '\n').split('\n');
  const out: Block[] = [];
  let para: string[] = [];
  const flush = () => {
    if (para.length) out.push({ type: 'p', parts: inline(para.join(' ')) });
    para = [];
  };
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    const fence = /^\s*(```|~~~)\s*([\w+-]*)/.exec(line);
    if (fence) {
      flush();
      const body: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith(fence[1])) body.push(lines[i++]);
      out.push({ type: 'code', lang: fence[2].toLowerCase(), text: body.join('\n'), closed: i < lines.length });
      continue;
    }
    if (!line.trim()) {
      flush();
      continue;
    }
    const h = /^\s*#{1,6}\s+(.*)$/.exec(line);
    if (h) {
      flush();
      out.push({ type: 'h', parts: inline(h[1]) });
      continue;
    }
    if (/^\s*\|.*\|\s*$/.test(line) && /^\s*\|?\s*:?-{2,}/.test(lines[i + 1] ?? '')) {
      flush();
      const head = cells(line);
      i += 2;
      const rows: Inline[][][] = [];
      while (i < lines.length && /^\s*\|/.test(lines[i])) rows.push(cells(lines[i++]));
      i--;
      out.push({ type: 'table', head, rows });
      continue;
    }
    const li = /^\s*(?:([-*+])|(\d+)[.)])\s+(.*)$/.exec(line);
    if (li) {
      flush();
      const ordered = !li[1];
      const items: Inline[][] = [];
      let j = i;
      while (j < lines.length) {
        const m = /^\s*(?:([-*+])|(\d+)[.)])\s+(.*)$/.exec(lines[j]);
        if (m && !m[1] === ordered) {
          items.push(inline(m[3]));
          j++;
        } else if (lines[j].trim() && /^\s{2,}\S/.test(lines[j]) && items.length) {
          // A continuation line of the item above.
          items[items.length - 1].push({ t: 'text', v: ' ' }, ...inline(lines[j].trim()));
          j++;
        } else break;
      }
      i = j - 1;
      out.push({ type: 'list', ordered, items });
      continue;
    }
    const q = /^\s*>\s?(.*)$/.exec(line);
    if (q) {
      flush();
      out.push({ type: 'quote', parts: inline(q[1]) });
      continue;
    }
    para.push(line.trim());
  }
  flush();
  return out;
}
