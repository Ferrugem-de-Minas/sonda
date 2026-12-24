<script lang="ts">
  /** The window open over the app, one at a time. */
  import { ui } from '../../state/ui.svelte';
  import ConnectionDialog from '../connections/ConnectionDialog.svelte';
  import MockDialog from '../table/MockDialog.svelte';
  import NewObjectDialog from '../objects/NewObjectDialog.svelte';
  import RowSecurityDialog from '../objects/RowSecurityDialog.svelte';
  import MaintenanceDialog from '../admin/MaintenanceDialog.svelte';
  import DriversDialog from '../connections/DriversDialog.svelte';
  import ImportConnectionsDialog from '../connections/ImportConnectionsDialog.svelte';
  import PasswordDialog from '../connections/PasswordDialog.svelte';
  import ConfirmDialog from '../../components/ConfirmDialog.svelte';
  import ReportDialog from '../reports/ReportDialog.svelte';
  import ReportQueries from '../reports/ReportQueries.svelte';
  import VariablesDialog from '../sql/VariablesDialog.svelte';
  import SettingsDialog from '../settings/SettingsDialog.svelte';
  import ImportDialog from '../transfer/ImportDialog.svelte';
  import SheetDialog from '../sheets/SheetDialog.svelte';
  import CrossDialog from '../sheets/CrossDialog.svelte';
  import CopyDialog from '../transfer/CopyDialog.svelte';
</script>

{#if ui.dialog?.kind === 'connection'}
  {#key ui.dialog}<ConnectionDialog config={ui.dialog.config} />{/key}
{:else if ui.dialog?.kind === 'drivers'}
  {#key ui.dialog}<DriversDialog add={ui.dialog.add} name={ui.dialog.name} />{/key}
{:else if ui.dialog?.kind === 'mock'}
  <MockDialog connId={ui.dialog.connId} schema={ui.dialog.schema} table={ui.dialog.table} />
{:else if ui.dialog?.kind === 'newObject'}
  {#key ui.dialog}<NewObjectDialog connId={ui.dialog.connId} schema={ui.dialog.schema} kind={ui.dialog.what} values={ui.dialog.values} done={ui.dialog.done} />{/key}
{:else if ui.dialog?.kind === 'rowSecurity'}
  {#key ui.dialog}<RowSecurityDialog connId={ui.dialog.connId} schema={ui.dialog.schema} table={ui.dialog.table} />{/key}
{:else if ui.dialog?.kind === 'maintenance'}
  {#key ui.dialog}<MaintenanceDialog connId={ui.dialog.connId} schema={ui.dialog.schema} tables={ui.dialog.tables} />{/key}
{:else if ui.dialog?.kind === 'importConnections'}
  <ImportConnectionsDialog />
{:else if ui.dialog?.kind === 'password'}
  <PasswordDialog connId={ui.dialog.connId} />
{:else if ui.dialog?.kind === 'confirm'}
  {#key ui.dialog}<ConfirmDialog d={ui.dialog} />{/key}
{:else if ui.dialog?.kind === 'report'}
  {#key ui.dialog}<ReportDialog connId={ui.dialog.connId} picks={ui.dialog.picks} />{/key}
{:else if ui.dialog?.kind === 'reportQueries'}
  <ReportQueries id={ui.dialog.report} />
{:else if ui.dialog?.kind === 'variables'}
  <VariablesDialog names={ui.dialog.names} values={ui.dialog.values} resolve={ui.dialog.resolve} />
{:else if ui.dialog?.kind === 'settings'}
  <SettingsDialog start={ui.dialog.pane} />
{:else if ui.dialog?.kind === 'import'}
  {#key ui.dialog}<ImportDialog connId={ui.dialog.connId} schema={ui.dialog.schema} table={ui.dialog.table} />{/key}
{:else if ui.dialog?.kind === 'sheet'}
  {#key ui.dialog}<SheetDialog given={ui.dialog.file} />{/key}
{:else if ui.dialog?.kind === 'cross'}
  {#key ui.dialog}<CrossDialog table={ui.dialog.table} />{/key}
{:else if ui.dialog?.kind === 'copy'}
  {#key ui.dialog}<CopyDialog connId={ui.dialog.connId} schema={ui.dialog.schema} tables={ui.dialog.tables} />{/key}
{/if}
