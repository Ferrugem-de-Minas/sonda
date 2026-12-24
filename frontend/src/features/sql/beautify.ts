/** SQL written again with line breaks and indentation. */
import type { Dialect } from '../../api/types';
import { commands } from '../../lib/script';
import { FORMATTER } from '../../lib/dialects.svelte';

export async function beautify(text: string, dialect: Dialect): Promise<string> {
  const { format: fmt } = await import('sql-formatter');
  const language = FORMATTER[dialect];
  const pretty = (sql: string) => fmt(sql, {
    language,
    keywordCase: 'upper',
    tabWidth: 2,
    linesBetweenQueries: 2,
    paramTypes: { custom: [{ regex: String.raw`\$\{\s*[A-Za-z_][\w.]*\s*\}` }, { regex: String.raw`:[A-Za-z_]\w*` }] },
  });
  // Command lines stay as they are, and the SQL between them is formatted.
  const parts: string[] = [];
  let at = 0;
  for (const c of [...commands(text, dialect), null]) {
    const sql = text.slice(at, c?.from).trim();
    if (sql) parts.push((parts.length ? '\n' : '') + pretty(sql));
    if (c) parts.push((sql ? '\n' : '') + text.slice(c.from, c.to).trim());
    at = c?.to ?? text.length;
  }
  return parts.join('\n');
}
