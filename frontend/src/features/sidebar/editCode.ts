import { tr } from '../../lib/i18n';
import { placeParts, quoteIdent } from '../../lib/dialects.svelte';
import { dropSql } from './objectSql';

/** An object's code, ready to run again: what saving it means in each database. */
export function codeToEdit(driver: string, schema: string, o: { name: string; kind: string; detail?: string | null }, ddl: string): string {
  const code = ddl.trim().replace(/;\s*$/, '');
  const save = tr('-- Rode com Ctrl+Enter para salvar a nova versão.', '-- Run with Ctrl+Enter to save the new version.');
  const all = tr(
    '-- Aqui salvar é apagar a versão atual e criar a nova:\n-- rode o script todo com Ctrl+Shift+Enter.',
    '-- Here saving means deleting the current version and creating the new one:\n-- run the whole script with Ctrl+Shift+Enter.',
  );
  const again = () => `${all}\n${dropSql(driver, schema, o, ddl)}\n\n${code};\n`;
  switch (driver) {
    case 'postgres':
      return o.kind === 'matview' || o.kind === 'trigger' ? again() : `${save}\n${code.replace(/^CREATE (?!OR REPLACE)/i, 'CREATE OR REPLACE ')};\n`;
    case 'mysql':
      return o.kind === 'view' ? `${save}\n${code.replace(/^CREATE (?!OR REPLACE)/i, 'CREATE OR REPLACE ')};\n` : again();
    case 'clickhouse':
      return o.kind === 'function' || o.kind === 'view' ? `${save}\n${code.replace(/^CREATE (?!OR REPLACE)/i, 'CREATE OR REPLACE ')};\n` : again();
    case 'oracle': {
      const text = ddl.trim();
      const block = o.kind !== 'view' && o.kind !== 'matview';
      if (o.kind === 'matview') return again();
      return `${save}\n${block ? text.replace(/\n\/\s*$/, '') + '\n/' : code + ';'}\n`;
    }
    case 'sqlserver': {
      const parts = placeParts(schema);
      const use = parts.length > 1 ? `USE ${quoteIdent(parts[0], driver)};\nGO\n` : '';
      return `${tr('-- Rode o script todo com Ctrl+Shift+Enter para salvar a nova versão.', '-- Run the whole script with Ctrl+Shift+Enter to save the new version.')}\n${use}${ddl.trim().replace(/\bCREATE\s+(?!OR\s+ALTER)/i, 'CREATE OR ALTER ')}\nGO\n`;
    }
    default:
      return again();
  }
}
