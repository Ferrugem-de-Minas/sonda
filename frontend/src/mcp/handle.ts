/** What each MCP tool does. They use the same backend calls and state as the screens. */
import { drivers } from './drivers';
import { undoLast, type Handler } from './bridge';
import { admin } from './admin';
import { connectionTools } from './connections';
import { debug } from './debug';
import { explore } from './explore';
import { extensionTools } from './extensions';
import { libraryTools } from './library';
import { objects } from './objects';
import { reportTools } from './reports';
import { screen } from './screen';
import { sheetTools } from './sheets';
import { sql } from './sql';
import { transfer } from './transfer';

export const handlers: Record<string, Handler> = { ...connectionTools, ...drivers, ...explore, ...sql, ...objects, ...transfer, ...sheetTools, ...admin, ...libraryTools, ...extensionTools, ...debug, ...screen, ...reportTools, undo: undoLast };
