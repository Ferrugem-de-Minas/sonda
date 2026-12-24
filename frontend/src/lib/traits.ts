/**
 * What each database can do. A screen asks for the ability it needs (`traits(c.driver).transactions`)
 * and never for the name of a database, so a new one is described here and nowhere else.
 */
import type { Dialect } from '../api/types';
import { tr } from './i18n';

export interface Traits {
  /** A file in this computer: no server, accounts, sessions or password. */
  file: boolean;
  /** Commands can wait for a commit. */
  transactions: boolean;
  /** Opens a transaction that also undoes CREATE and ALTER; null where those are final. */
  undoesStructure: string | null;
  /** A whole script can be undone when one command fails. */
  undoesScripts: boolean;
  /** Around a query that must not write. */
  readOnly: [string[], string[]];
  /** Rows can be changed one by one, by their key. */
  editsRows: boolean;
  /** Foreign keys, and indexes besides the order of the table. */
  relations: boolean;
  comments: boolean;
  /** A running command can be stopped. */
  cancels: boolean;
  /** What it calls a schema is a database. */
  schemaIsDatabase: boolean;
  /** The schema where things go when nobody says. */
  mainSchema: string | null;
  /** An account is a name and where it connects from. */
  accountHost: boolean;
  /** An account carries options, such as being able to create databases. */
  accountOptions: boolean;
  /** Showing a plan takes more than one statement. */
  planInSteps: boolean;
  /** Format its own dump program writes by default; null where Sonda doesn't run one. */
  ownDump: 'custom' | 'sql' | null;
  /** Its own dump program compresses, runs in parallel and restores by parts. */
  richDump: boolean;
  rowSecurity: boolean;
  debugger: boolean;
  /** Materialized views are refreshed by hand. */
  refreshesViews: boolean;
  /** TRUNCATE on a partitioned table empties every partition. */
  emptiesPartitioned: boolean;
  /** Refuses to delete what other objects use. */
  guardsDependents: boolean;
  /** Column types that `=` can't compare. */
  incomparable: string[];
  /** What it calls the place to connect to. */
  databaseWord: () => string;
  /** The database that every new server has. */
  firstDatabase: string | null;
  /** Encryption is a choice between HTTP and HTTPS. */
  overHttp: boolean;
  /** Its sessions stay open, so a network may drop them when idle. */
  longSessions: boolean;
  /** Measuring the plan of a command that writes makes the changes. */
  measuringWrites: boolean;
}

const base: Traits = {
  file: false, transactions: true, undoesStructure: null, undoesScripts: false, readOnly: [[], []], editsRows: true, relations: true, comments: true, cancels: true, schemaIsDatabase: false, mainSchema: null, accountHost: false, accountOptions: false,
  planInSteps: false, ownDump: null, richDump: false, rowSecurity: false, debugger: false, refreshesViews: false, emptiesPartitioned: false, guardsDependents: false, incomparable: [], databaseWord: () => tr('Banco', 'Database'), firstDatabase: null, overHttp: false, longSessions: false, measuringWrites: false,
};

const TRAITS: Record<Dialect, Traits> = {
  postgres: {
    ...base, undoesStructure: 'BEGIN', undoesScripts: true, readOnly: [['BEGIN READ ONLY'], ['ROLLBACK']], mainSchema: 'public', firstDatabase: 'postgres', ownDump: 'custom', richDump: true, rowSecurity: true, accountOptions: true, debugger: true, refreshesViews: true,
    emptiesPartitioned: true, guardsDependents: true, incomparable: ['json'], longSessions: true, measuringWrites: true,
  },
  mysql: { ...base, readOnly: [['START TRANSACTION READ ONLY'], ['ROLLBACK']], schemaIsDatabase: true, accountHost: true, ownDump: 'sql', longSessions: true },
  sqlite: { ...base, file: true, undoesStructure: 'BEGIN', undoesScripts: true, comments: false, cancels: false, mainSchema: 'main' },
  clickhouse: { ...base, transactions: false, editsRows: false, relations: false, schemaIsDatabase: true, firstDatabase: 'default', overHttp: true },
  oracle: { ...base, planInSteps: true, databaseWord: () => tr('Serviço', 'Service'), longSessions: true },
  sqlserver: { ...base, undoesStructure: 'BEGIN TRANSACTION', planInSteps: true, mainSchema: 'dbo', longSessions: true },
  ansi: base,
  hive: base,
};

export const traits = (dialect: string | undefined): Traits => TRAITS[dialect as Dialect] ?? base;
