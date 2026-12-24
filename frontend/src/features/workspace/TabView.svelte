<script lang="ts">
  /** The screen of a tab, by its kind. */
  import { tasks } from '../../state/tasks.svelte';
  import SqlTabView from '../sql/SqlTabView.svelte';
  import TableTabView from '../table/TableTabView.svelte';
  import BuilderTabView from '../builder/BuilderTabView.svelte';
  import ReportTabView from '../reports/ReportTabView.svelte';
  import DashboardTabView from '../dashboards/DashboardTabView.svelte';
  import HistoryTabView from '../home/HistoryTabView.svelte';
  import GitTabView from '../git/GitTabView.svelte';
  import AdminTabView from '../admin/AdminTabView.svelte';
  import TableDesignView from '../table/TableDesignView.svelte';
  import ErTabView from '../er/ErTabView.svelte';
  import SearchTabView from '../search/SearchTabView.svelte';
  import TasksTabView from '../tasks/TasksTabView.svelte';
  import CompareTabView from '../compare/CompareTabView.svelte';
  import DebugTabView from '../debug/DebugTabView.svelte';
  import type { Tab } from '../../state/types';

  let { t, visible }: { t: Tab; visible: boolean } = $props();
</script>

{#if t.kind === 'sql'}
  <SqlTabView tab={t} />
{:else if t.kind === 'table'}
  <TableTabView tab={t} />
{:else if t.kind === 'design'}
  <TableDesignView tab={t} />
{:else if t.kind === 'er'}
  <ErTabView tab={t} />
{:else if t.kind === 'search'}
  <SearchTabView tab={t} />
{:else if t.kind === 'tasks'}
  <TasksTabView tab={t} />
{:else if t.kind === 'compare'}
  <CompareTabView tab={t} />
{:else if t.kind === 'builder'}
  <BuilderTabView tab={t} />
{:else if t.kind === 'dashboard'}
  <DashboardTabView tab={t} {visible} />
{:else if t.kind === 'report'}
  <ReportTabView tab={t} />
{:else if t.kind === 'history'}
  <HistoryTabView tab={t} />
{:else if t.kind === 'git'}
  <GitTabView tab={t} {visible} />
{:else if t.kind === 'debug'}
  <DebugTabView tab={t} />
{:else}
  <AdminTabView tab={t} />
{/if}
