/** The kinds of object of the tree: how they are grouped and named. */
import { type DbUser } from '../../api/generated/DbUser';
import { tr } from '../../lib/i18n';

export const GROUPS: { kinds: string[]; label: string }[] = [
  { kinds: ['table', 'partitioned'], label: tr('Tabelas', 'Tables') },
  { kinds: ['view'], label: 'Views' },
  { kinds: ['matview'], label: tr('Views materializadas', 'Materialized views') },
  { kinds: ['dictionary'], label: tr('Dicionários', 'Dictionaries') },
  { kinds: ['foreign'], label: tr('Tabelas estrangeiras', 'Foreign tables') },
  { kinds: ['function'], label: tr('Funções', 'Functions') },
  { kinds: ['procedure'], label: tr('Procedimentos', 'Procedures') },
  { kinds: ['package'], label: tr('Pacotes', 'Packages') },
  { kinds: ['sequence'], label: tr('Sequências', 'Sequences') },
  { kinds: ['trigger'], label: 'Triggers' },
  { kinds: ['synonym'], label: tr('Sinônimos', 'Synonyms') },
  { kinds: ['type'], label: tr('Tipos', 'Types') },
  { kinds: ['event'], label: tr('Eventos agendados', 'Scheduled events') },
  { kinds: ['extension'], label: tr('Extensões', 'Extensions') },
  { kinds: ['system'], label: tr('Tabelas do sistema', 'System tables') },
];

export const NOUN: Record<string, string> = { table: tr('a tabela', 'the table'), partitioned: tr('a tabela', 'the table'), view: tr('a view', 'the view'), matview: tr('a view materializada', 'the materialized view'), dictionary: tr('o dicionário', 'the dictionary'), foreign: tr('a tabela estrangeira', 'the foreign table'),
  function: tr('a função', 'the function'), procedure: tr('o procedimento', 'the procedure'), sequence: tr('a sequência', 'the sequence'), trigger: tr('o trigger', 'the trigger'), package: tr('o pacote', 'the package'), synonym: tr('o sinônimo', 'the synonym'), type: tr('o tipo', 'the type'), event: tr('o evento', 'the event'), extension: tr('a extensão', 'the extension'),
};

export const hasColumns = (k: string) => ['table', 'partitioned', 'view', 'matview', 'foreign', 'system', 'dictionary'].includes(k);
/** Objects whose detail is a description (when it fires, a version), not an argument list. */
export const isNote = (k: string) => ['trigger', 'event', 'extension'].includes(k);

/** One text per object, to compare and to key lists. */
export const idOf = (connId: string, schema: string, kind: string, name: string) => JSON.stringify([connId, schema, kind, name]);
export const accountKey = (u: DbUser) => (u.host ? `${u.name}@${u.host}` : u.name);
