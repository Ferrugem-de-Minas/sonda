/** What the assistant did, said in one line. */
import type { AiEvent } from '../../api/generated/AiEvent';
import { tr } from '../../lib/i18n';

function base(path: string) {
  return path.split(/[\\/]/).filter(Boolean).pop() ?? path;
}

export function toolLine(e: AiEvent): { icon: string; label: string; detail: string; sql: boolean } {
  const name = (e.tool ?? '').replace(/^mcp__sonda__/, '');
  switch (name) {
    case 'Read':
      return { icon: 'script', label: tr(`Leu ${base(e.text)}`, `Read ${base(e.text)}`), detail: e.text, sql: false };
    case 'Glob':
      return { icon: 'folder', label: tr('Procurou arquivos', 'Searched for files'), detail: e.text, sql: false };
    case 'Grep':
      return { icon: 'search', label: tr(`Buscou “${e.text.split(' · ')[0]}”`, `Searched for “${e.text.split(' · ')[0]}”`), detail: e.text, sql: false };
    case 'run_query':
      return { icon: 'play', label: tr('Consultou o banco', 'Queried the database'), detail: e.text, sql: true };
    case 'explain_query':
      return { icon: 'plan', label: tr('Viu o plano de uma consulta', "Looked at a query's plan"), detail: e.text, sql: true };
    case 'describe_table':
      return { icon: 'table', label: tr(`Olhou a tabela ${e.text}`, `Looked at the table ${e.text}`), detail: '', sql: false };
    case 'list_tables':
      return { icon: 'schema', label: e.text ? tr(`Listou as tabelas de ${e.text}`, `Listed the tables of ${e.text}`) : tr('Listou as tabelas', 'Listed the tables'), detail: '', sql: false };
    default:
      return { icon: 'dots', label: name || tr('Usou uma ferramenta', 'Used a tool'), detail: e.text, sql: false };
  }
}
