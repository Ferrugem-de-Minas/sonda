/** The permissions of each database. */
import { overJdbc } from '../dialects.svelte';
import { tr } from '../i18n';

// Kept equal to `schema_grants` in application/accounts.rs.
const NO_SCHEMA_GRANTS = ['oracle', 'hsqldb', 'firebird'];
/** Where a permission can apply: the scope and its name. */
export const grantScopes = (dialect: string, jdbc?: string): string[][] =>
  dialect === 'postgres'
    ? [
        ['table', tr('Uma tabela ou view', 'A table or view')],
        ['schema_tables', tr('Todas as tabelas de um esquema', 'All tables in a schema')],
        ['schema_sequences', tr('Todas as sequências de um esquema', 'All sequences in a schema')],
        ['schema', tr('O esquema (entrar e criar nele)', 'The schema (enter it and create in it)')],
        ['database', tr('O banco (conectar, criar esquemas)', 'The database (connect, create schemas)')],
      ]
    : overJdbc(dialect)
      ? [
          ['table', tr('Uma tabela ou view', 'A table or view')],
          ...(NO_SCHEMA_GRANTS.includes(jdbc ?? '') ? [] : [['schema', tr('Um esquema', 'A schema')]]),
          ...(dialect === 'oracle' ? [['server', tr('O banco inteiro (criar tabelas, sessões…)', 'The entire database (create tables, sessions…)')]] : dialect === 'sqlserver' ? [['database', tr('O banco aberto', 'The open database')]] : []),
        ]
      : [
        ['table', tr('Uma tabela', 'A table')],
        ['database', tr('Um banco inteiro', 'An entire database')],
        ['server', tr('O servidor inteiro', 'The entire server')],
      ];

/** What can be granted there. */
export function privilegesOf(dialect: string, scope: string): string[] {
  if (dialect === 'postgres') {
    if (scope === 'database') return ['CONNECT', 'CREATE', 'TEMPORARY'];
    if (scope === 'schema') return ['USAGE', 'CREATE'];
    if (scope === 'schema_sequences') return ['USAGE', 'SELECT', 'UPDATE'];
    return ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'TRUNCATE', 'REFERENCES', 'TRIGGER'];
  }
  if (dialect === 'mysql') {
    const base = ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'CREATE', 'DROP', 'ALTER', 'INDEX', 'REFERENCES', 'TRIGGER', 'SHOW VIEW', 'CREATE VIEW'];
    return scope === 'table' ? base : [...base, 'EXECUTE', 'CREATE ROUTINE', 'ALTER ROUTINE', 'LOCK TABLES', 'CREATE TEMPORARY TABLES', 'EVENT'];
  }
  if (scope === 'server' && dialect === 'oracle') return ['CREATE SESSION', 'CREATE TABLE', 'CREATE VIEW', 'CREATE SEQUENCE', 'CREATE PROCEDURE', 'CREATE TRIGGER', 'CREATE SYNONYM', 'UNLIMITED TABLESPACE', 'SELECT ANY TABLE', 'SELECT ANY DICTIONARY'];
  if (dialect === 'sqlserver') return scope === 'database' ? ['CONNECT', 'SELECT', 'INSERT', 'UPDATE', 'DELETE', 'EXECUTE', 'CREATE TABLE', 'CREATE VIEW', 'CREATE PROCEDURE', 'VIEW DEFINITION', 'SHOWPLAN'] : ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'EXECUTE', 'ALTER', 'CONTROL', 'VIEW DEFINITION'];
  if (dialect === 'oracle') return ['SELECT', 'INSERT', 'UPDATE', 'DELETE', 'ALTER', 'INDEX', 'REFERENCES', 'EXECUTE'];
  if (overJdbc(dialect)) return ['SELECT', 'INSERT', 'UPDATE', 'DELETE'];
  return ['SELECT', 'INSERT', 'ALTER', 'CREATE', 'DROP', 'TRUNCATE', 'OPTIMIZE', 'SHOW'];
}
