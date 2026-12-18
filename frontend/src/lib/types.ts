export type Dialect = 'postgres' | 'mysql' | 'sqlite' | 'clickhouse';

export interface ConnectionConfig {
  id: string;
  name: string;
  driver: Dialect;
  host: string;
  port: number | null;
  database: string;
  user: string;
  password: string | null;
  savePassword: boolean;
  sslMode: string | null;
  file: string | null;
  color: string | null;
  readOnly: boolean;
  hasPassword?: boolean;
}

export interface ServerInfo {
  dialect: Dialect;
  version: string;
  database: string;
  user: string;
}

export type ValueKind = 'number' | 'bool' | 'text' | 'json' | 'date' | 'binary' | 'array';

export interface ColumnInfo {
  name: string;
  typeName: string;
  kind: ValueKind;
}

export interface DbError {
  message: string;
  code?: string | null;
  position?: number | null;
  detail?: string | null;
  hint?: string | null;
}

export type Cell = string | number | boolean | null;

export interface ResultSet {
  statement: string;
  start: number;
  end: number;
  columns: ColumnInfo[];
  rows: Cell[][];
  rowsAffected: number | null;
  truncated: boolean;
  offset: number;
  durationMs: number;
  error: DbError | null;
  isQuery: boolean;
}

export interface SchemaInfo {
  name: string;
  system: boolean;
  comment: string | null;
}

export interface ObjectInfo {
  name: string;
  kind: string;
  comment: string | null;
  rowEstimate: number | null;
  detail: string | null;
}

export interface ColumnMeta {
  name: string;
  position: number;
  dataType: string;
  nullable: boolean;
  default: string | null;
  comment: string | null;
  primaryKey: boolean;
  extra: string | null;
}

export interface IndexMeta {
  name: string;
  columns: string[];
  unique: boolean;
  primary: boolean;
  method: string | null;
  definition: string | null;
}

export interface ConstraintMeta {
  name: string;
  kind: string;
  columns: string[];
  refSchema: string | null;
  refTable: string | null;
  refColumns: string[];
  onUpdate: string | null;
  onDelete: string | null;
  definition: string | null;
}

export interface TableDetails {
  schema: string;
  name: string;
  kind: string;
  comment: string | null;
  columns: ColumnMeta[];
  indexes: IndexMeta[];
  constraints: ConstraintMeta[];
  ddl: string | null;
  rowEstimate: number | null;
  sizeBytes: number | null;
  engine?: string | null;
}

export interface Statement {
  text: string;
  start: number;
  end: number;
}
