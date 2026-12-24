/** What each MCP tool does. They use the same backend calls and state as the screens. */
import { drivers } from './drivers';
import { undoLast, type Handler } from './bridge';
import { admin } from './admin';
import { connections } from './connections';
import { debug } from './debug';
import { explore } from './explore';
import { extensionTools } from './extensions';
import { library } from './library';
import { objects } from './objects';
import { reportTools } from './reports';
import { screen } from './screen';
import { sql } from './sql';
import { transfer } from './transfer';

export const handlers: Record<string, Handler> = { ...connections, ...drivers, ...explore, ...sql, ...objects, ...transfer, ...admin, ...library, ...extensionTools, ...debug, ...screen, ...reportTools, undo: undoLast };
