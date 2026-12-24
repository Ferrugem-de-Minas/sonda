/** What the stores keep: the tabs, the messages and the windows. */
import type { AiEvent } from '../api/generated/AiEvent';
import type { ErModel } from '../api/generated/ErModel';
import type { TableDesign } from '../api/generated/TableDesign';
import type { Task } from '../api/generated/Task';
import type { Cell, ResultSet, TableDetails } from '../api/types';
import type { ChartSpec } from '../lib/chartData';
import type { ComputedColumn } from '../lib/formula';
import type { Query } from '../lib/sql/queryBuilder';
import type { Given } from './reports.svelte';

export type RightPanel = 'details' | 'assistant' | null;
/** One message in a conversation with the assistant. */
export interface AiMessage {
  role: 'user' | 'assistant';
  /** What the person wrote. */
  text?: string;
  /** What the assistant did and said, in order. */
  events?: AiEvent[];
  running?: boolean;
  at: number;
  /** The person's queries this message asks a page for. */
  given?: Given;
}
/** A conversation with the assistant about one connection. */
export interface AiChat {
  messages: AiMessage[];
  /** Claude Code's conversation, to continue it. */
  sessionId: string | null;
  /** About a page for the person's queries: it goes on without access to the database. */
  pageOnly?: boolean;
  jobId: string | null;
}
/** The SQL in the first ```sql block of an answer, or null. */
export function firstSql(text: string): string | null {
  const m = /```(?:sql)?[ \t]*\n([\s\S]*?)```/i.exec(text);
  return m ? m[1].trim() : null;
}
/** A result with how the window shows it. */
export type ShownResult = ResultSet & {
  /** Stays when the editor runs again. */
  pinned?: string;
  view?: 'grid' | 'chart' | 'text';
  chart?: ChartSpec | null;
  /** Columns worked out from the others, only on screen. */
  computed?: ComputedColumn[];
};
export interface SqlTab {
  id: string;
  kind: 'sql';
  title: string;
  connId: string;
  schema: string | null;
  sql: string;
  results: ShownResult[];
  /** -1 shows the output of the whole run. */
  activeResult: number;
  running: boolean;
  startedAt: number;
  lastMode: 'current' | 'all' | 'selection';
  /** Changes wait for Confirmar or Desfazer instead of saving at once. */
  manualCommit: boolean;
  inTransaction: boolean;
  /** File the text came from or was saved to (desktop). */
  filePath: string | null;
  /** The text differs from the file. */
  dirty: boolean;
  /** Saved script this tab writes to as you type (relative to the scripts folder). */
  scriptPath: string | null;
  /** Text last written to the script. */
  savedText: string;
  /** Plan of the last "Explicar". */
  plan: { statement: string; dialect: string; result: ResultSet } | null;
  /** SQL the assistant panel asked to put at the cursor. */
  aiInsert?: string | null;
  /** The editor's `@ai` is writing SQL. */
  aiWorking?: boolean;
}
/** Grid edits not yet saved, by row index of the loaded data. */
export interface PendingEdits {
  changed: Record<number, Record<number, Cell>>;
  deleted: number[];
  /** New rows; `set` lists the columns given a value (the rest take their default). */
  added: { values: Cell[]; set: number[] }[];
}
export interface TableTab {
  id: string;
  kind: 'table';
  title: string;
  connId: string;
  schema: string;
  name: string;
  objKind: string;
  view: 'data' | 'structure' | 'ddl';
  /** Column open in the details panel. */
  column?: string | null;
  details: TableDetails | null;
  data: ResultSet | null;
  where: string;
  orderBy: string;
  /** Header sort, turned into ORDER BY. */
  sort: { col: string; dir: 1 | -1 }[];
  edits: PendingEdits;
  loading: boolean;
  error: string | null;
}
/** The sections of the administration tab. */
export type AdminView = 'painel' | 'sessoes' | 'travas' | 'consultas' | 'usuarios' | 'espaco' | 'backup';
/** Administration of one connection: panel, sessions, locks, users and backup. */
export interface SessionsTab {
  id: string;
  kind: 'sessions';
  title: string;
  connId: string;
  view: AdminView;
  /** The schema the backup section starts on. */
  schema: string | null;
  /** The account the users section opens on. */
  pick?: string | null;
  data: ResultSet | null;
  loading: boolean;
  onlyActive: boolean;
}
/** The table editor: a new table when `original` is null. */
export interface DesignTab {
  id: string;
  kind: 'design';
  title: string;
  connId: string;
  schema: string;
  original: string | null;
  design: TableDesign | null;
  /** The design as last loaded or saved, to tell when there are changes. */
  saved: string;
  loading: boolean;
  error: string | null;
}
export interface ErTab {
  id: string;
  kind: 'er';
  title: string;
  connId: string;
  schema: string;
  model: ErModel | null;
  views: boolean;
  loading: boolean;
  error: string | null;
}
/** Search across a connection: names in every schema, or text in one schema's tables. */
export interface SearchTab {
  id: string;
  kind: 'search';
  title: string;
  connId: string;
  /** The schema whose tables a text search reads. */
  schema: string | null;
  mode: 'names' | 'data';
}
export interface TasksTab {
  id: string;
  kind: 'tasks';
  title: string;
  /** Not tied to one connection. */
  connId: string;
  /** A task to edit as soon as the tab opens (from "Salvar como tarefa"). */
  draft: Task | null;
  /** Task whose history is shown. */
  selected: string | null;
}
export interface CompareTab {
  id: string;
  kind: 'compare';
  title: string;
  /** The source connection. */
  connId: string;
  sourceSchema: string;
  targetId: string;
  targetSchema: string;
  mode: 'schema' | 'data';
  table: string;
  filter: string;
}
export interface DebugTab {
  id: string;
  kind: 'debug';
  title: string;
  connId: string;
  schema: string;
  /** The function or procedure. */
  name: string;
}
/** The commands that ran, of every connection. */
export interface HistoryTab {
  id: string;
  kind: 'history';
  title: string;
  /** Shows only this connection; empty for all. */
  connId: string;
  filter: string;
  onlyErrors: boolean;
}
/** The versions of the saved scripts, with Git. */
export interface GitTab {
  id: string;
  kind: 'git';
  title: string;
  connId: string;
}
/** A query built by choosing tables and columns. */
export interface BuilderTab {
  id: string;
  kind: 'builder';
  title: string;
  connId: string;
  schema: string;
  query: Query;
}
export interface DashboardTab {
  id: string;
  kind: 'dashboard';
  title: string;
  /** A dashboard may read several connections. */
  connId: '';
  board: string;
}
export interface ReportTab {
  id: string;
  kind: 'report';
  title: string;
  /** A report may read several connections. */
  connId: '';
  report: string;
}
/** A relation the database doesn't declare, noted by the user. */
export interface VirtualKey {
  connId: string;
  schema: string;
  from: string;
  fromColumns: string[];
  to: string;
  toColumns: string[];
}
export type Tab = BuilderTab | DashboardTab | ReportTab | HistoryTab | GitTab | SqlTab | TableTab | SessionsTab | DesignTab | ErTab | SearchTab | TasksTab | CompareTab | DebugTab;
export interface Settings {
  /** A theme id from themes.ts, or 'auto' to follow the system. */
  theme: string;
  editorFont: number;
  gridFont: number;
  density: 'compact' | 'normal' | 'comfortable';
  rowLimit: number;
  /** Start new editors in manual commit. */
  manualCommit: boolean;
  /** Folder of pg_dump, mysqldump and the others; empty looks in the usual places. */
  toolsFolder: string;
  /** Shortcuts the person changed, by id; '' is off. */
  shortcuts: Record<string, string>;
}
export interface ConfirmDialog {
  kind: 'confirm';
  title: string;
  body: string;
  sql?: string;
  /** Text field asked before confirming (e.g. the new name). */
  input?: { label: string; value: string; /** Only this text confirms. */ match?: string; /** Room for more than one line. */ long?: boolean };
  /** One of a few options, passed along with the text. */
  choice?: { label: string; value: string; /** Enough without the text. */ alone?: boolean; options: { id: string; label: string; hint: string }[] };
  /** Closed without choosing a button. */
  cancel?: () => void;
  buttons: { label: string; tone?: 'primary' | 'danger'; action: (input: string, choice: string) => void | Promise<void> }[];
}
export const noEdits = (): PendingEdits => ({ changed: {}, deleted: [], added: [] });
export const editCount = (e: PendingEdits) => Object.keys(e.changed).length + e.deleted.length + e.added.length;
export interface HistoryItem {
  sql: string;
  connId: string;
  at: number;
  ms: number;
  ok: boolean;
  error?: string;
}
/** A table being dragged from the tree. */
export interface DraggedTable {
  connId: string;
  schema: string;
  name: string;
}
