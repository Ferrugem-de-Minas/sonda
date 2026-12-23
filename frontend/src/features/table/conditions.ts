/** Splits a WHERE into the conditions that can be removed one at a time. When in doubt, it is a single one. */
export function conditions(where: string): string[] {
  const text = where.trim();
  if (!text) return [];
  // Comments and escapes change from one database to another.
  if (/\\|\$|#|--|\/\*/.test(text)) return [text];
  const cuts: [number, number][] = [];
  let depth = 0;
  let between = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === "'" || c === '"' || c === '`') {
      const end = text.indexOf(c, i + 1);
      if (end < 0) return [text];
      i = end;
    } else if (c === '(' || c === '[') depth++;
    else if (c === ')' || c === ']') {
      if (--depth < 0) return [text];
    } else if (!depth && c === '|' && text[i + 1] === '|') return [text];
    else if (/[\p{L}_]/u.test(c)) {
      const word = /^[\p{L}\p{N}_]+/u.exec(text.slice(i))![0];
      const w = word.toLowerCase();
      if (w === 'case') depth++;
      else if (w === 'end' && depth) depth--;
      else if (!depth && (w === 'or' || w === 'xor')) return [text];
      else if (!depth && w === 'between') between++;
      else if (!depth && w === 'and') {
        if (between) between--;
        else cuts.push([i, i + word.length]);
      }
      i += word.length - 1;
    } else if (/\d/.test(c)) i += /^[\p{L}\p{N}_.]+/u.exec(text.slice(i))![0].length - 1;
  }
  if (depth) return [text];
  if (!cuts.length) {
    const inner = unwrap(text);
    const parts = inner === text ? [] : conditions(inner);
    return parts.length > 1 ? parts : [text];
  }
  let from = 0;
  const parts = [...cuts, [text.length, text.length]].map(([a, b]) => {
    const part = text.slice(from, a).trim();
    from = b;
    return part;
  });
  return parts.every(Boolean) ? parts.flatMap(conditions) : [text];
}

/** The text without the parentheses around the whole of it. */
export function unwrap(text: string): string {
  if (!text.startsWith('(') || !text.endsWith(')')) return text;
  let depth = 0;
  for (let i = 0; i < text.length; i++) {
    const c = text[i];
    if (c === "'" || c === '"' || c === '`') {
      i = text.indexOf(c, i + 1);
      if (i < 0) return text;
    } else if (c === '(') depth++;
    else if (c === ')' && !--depth && i < text.length - 1) return text;
  }
  return text.slice(1, -1).trim();
}
