import { join } from 'node:path';
import { expect, test } from './app';

test('creates a connection to a file', async ({ sonda }) => {
  const { page } = sonda;
  await page.getByRole('button', { name: 'New connection' }).first().click();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: 'SQLite' }).first().click();
  await dialog.getByPlaceholder('/home/you/').fill(join(sonda.dir, 'other.db'));
  await dialog.getByLabel('Name').first().fill('Other');
  await dialog.getByRole('button', { name: /^(Save|Connect)/ }).last().click();
  await expect(page.getByRole('treeitem').getByText('Other', { exact: true })).toBeVisible();
});

test('keeps a query on a dashboard', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.write('SELECT SUM(total) AS sold FROM orders');
  await sonda.run();
  await expect(page.getByRole('gridcell', { name: '42' })).toBeVisible();
  await page.getByRole('button', { name: 'Add to dashboard' }).click();
  await page.getByText('New dashboard…').click();
  await page.getByRole('alertdialog').getByRole('textbox').fill('Sales');
  await page.getByRole('button', { name: 'Create', exact: true }).click();
  await expect(page.getByRole('tab', { name: 'Sales' })).toBeVisible();
  await expect(page.getByRole('main')).toContainText('42');
});

test('makes a report whose numbers come from the SQL of the person', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.write('-- Total sold\nSELECT SUM(total) AS total FROM orders');
  await sonda.run();
  await expect(page.getByRole('gridcell', { name: '42' })).toBeVisible();
  await page.evaluate(async (claudePath) => {
    const r = await fetch('/api/rpc/saveAiConfig', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ claudePath }) });
    if (!r.ok) throw new Error(await r.text());
  }, join(sonda.dir, 'claude'));
  await page.getByRole('button', { name: 'Create report' }).click();
  await page.getByRole('button', { name: 'Ask Claude' }).click();
  // The answer brings another SQL, that says 999.
  await page.getByRole('button', { name: 'Open report' }).click();
  await expect(page.frameLocator('iframe').getByRole('heading')).toHaveText('Sold: 42');
});

test('changes the structure of a table', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.openTable('customers');
  await page.getByRole('button', { name: 'Edit structure' }).click();
  await expect(page.getByRole('tab', { name: 'Structure · customers' })).toBeVisible();
  await expect(page.locator('input[value="city"], input').first()).toBeVisible();
});

test('every other tab opens without an error', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  for (const [action, tab] of [
    ['Command history', 'History'],
    ['Tasks', 'Tasks'],
    ['Build a query', 'Build a query'],
    ['Search Shop', 'Search'],
    ['Administration of Shop', 'Administration'],
    ['Versions of the scripts', 'Versions'],
  ]) {
    await sonda.go(action);
    await expect(page.getByRole('tab', { name: tab }).first(), action).toBeVisible();
  }
  for (const [action, tab] of [['Table diagram', 'Diagram'], ['Compare with another schema…', 'Compare']]) {
    await page.getByRole('tree').getByText('main', { exact: true }).click({ button: 'right' });
    await page.getByRole('menuitem', { name: action }).first().click();
    await expect(page.getByRole('tab', { name: tab }).first(), action).toBeVisible();
  }
});

test('goes to a table by its name', async ({ sonda }) => {
  await sonda.connect();
  await sonda.go('orders');
  await expect(sonda.page.getByRole('tab', { name: 'orders' })).toBeVisible();
  await expect(sonda.page.getByRole('gridcell', { name: '20', exact: true })).toBeVisible();
});
