// Gerado pelo Rust (crates/core/src/service.rs). Não edite: rode `cargo test -p sonda-core`.

import type { ConnectionConfig } from './ConnectionConfig';
import type { DesignArg } from './DesignArg';
import type { DesignResult } from './DesignResult';
import type { EndTransactionArg } from './EndTransactionArg';
import type { IdArg } from './IdArg';
import type { NoArgs } from './NoArgs';
import type { ObjectInfo } from './ObjectInfo';
import type { QueryArg } from './QueryArg';
import type { QueryResult } from './QueryResult';
import type { SaveChangesArg } from './SaveChangesArg';
import type { SaveResult } from './SaveResult';
import type { SavedConnection } from './SavedConnection';
import type { SchemaArg } from './SchemaArg';
import type { SchemaInfo } from './SchemaInfo';
import type { ServerInfo } from './ServerInfo';
import type { SessionArg } from './SessionArg';
import type { SplitArg } from './SplitArg';
import type { Statement } from './Statement';
import type { TableDesign } from './TableDesign';
import type { TableDetails } from './TableDetails';

export interface RpcMethods {
  listConnections: { params: NoArgs; result: Array<SavedConnection> };
  saveConnection: { params: ConnectionConfig; result: SavedConnection };
  deleteConnection: { params: IdArg; result: null };
  testConnection: { params: ConnectionConfig; result: ServerInfo };
  connect: { params: IdArg; result: ServerInfo };
  disconnect: { params: IdArg; result: null };
  schemas: { params: IdArg; result: Array<SchemaInfo> };
  objects: { params: SchemaArg; result: Array<ObjectInfo> };
  table: { params: SchemaArg; result: TableDetails };
  completion: { params: SchemaArg; result: { [key in string]: Array<string> } };
  split: { params: SplitArg; result: Array<Statement> };
  query: { params: QueryArg; result: QueryResult };
  endTransaction: { params: EndTransactionArg; result: null };
  saveChanges: { params: SaveChangesArg; result: SaveResult };
  tableDesign: { params: SchemaArg; result: TableDesign };
  designTable: { params: DesignArg; result: DesignResult };
  cancel: { params: SessionArg; result: null };
  closeSession: { params: SessionArg; result: null };
}
