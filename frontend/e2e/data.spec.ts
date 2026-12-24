import { join } from 'node:path';
import { expect, test } from './app';

test('opens a table and shows its rows', async ({ sonda }) => {
  await sonda.connect();
  await sonda.openTable('customers');
  await expect(sonda.page.getByRole('gridcell', { name: 'Ouro Preto' })).toBeVisible();
});

test('a double click connects only once', async ({ sonda }) => {
  let times = 0;
  sonda.page.on('request', (r) => r.url().endsWith('/rpc/connect') && times++);
  await sonda.connect();
  await sonda.openTable('customers');
  expect(times).toBe(1);
});

test('changes a value in the grid and saves it to the database', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.openTable('customers');
  await page.getByRole('gridcell', { name: 'Mariana' }).dblclick();
  await page.keyboard.press('Control+a');
  await page.keyboard.insertText('Sabará');
  await page.keyboard.press('Enter');
  expect(sonda.read('SELECT city FROM customers WHERE id = 2')).toEqual([{ city: 'Mariana' }]);
  await page.getByRole('button', { name: 'Save', exact: true }).click();
  await expect.poll(() => sonda.read('SELECT city FROM customers WHERE id = 2')).toEqual([{ city: 'Sabará' }]);
});

test('asks before closing a table with changes', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.openTable('customers');
  await page.getByRole('gridcell', { name: 'Mariana' }).dblclick();
  await page.keyboard.press('Control+a');
  await page.keyboard.insertText('Sabará');
  await page.keyboard.press('Enter');
  await page.getByRole('tab', { name: 'customers' }).click({ button: 'middle' });
  await expect(page.getByRole('alertdialog')).toContainText('unsaved change');
  await page.getByRole('button', { name: 'Discard and close' }).click();
  await expect(page.getByRole('tab', { name: 'customers' })).toHaveCount(0);
  expect(sonda.read('SELECT city FROM customers WHERE id = 2')).toEqual([{ city: 'Mariana' }]);
});

test('runs SQL, shows its rows and says what is wrong in a bad one', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.write('SELECT name, total * 2 AS double_total FROM orders JOIN customers ON customers.id = customer_id WHERE total = 12');
  await sonda.run();
  await expect(page.getByRole('gridcell', { name: 'Bento' })).toBeVisible();
  await expect(page.getByRole('gridcell', { name: '24' })).toBeVisible();
  await page.locator('.cm-content').click();
  await page.keyboard.press('Control+a');
  await page.keyboard.insertText('SELECT missing FROM customers');
  await sonda.run();
  await expect(page.getByText('no such column: missing').first()).toBeVisible();
});

test('asks for the values of variables', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.write('SELECT name FROM customers WHERE id = :who');
  await sonda.run();
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('textbox').fill('3');
  await page.keyboard.press('Enter');
  await expect(page.getByRole('gridcell', { name: 'Clara' })).toBeVisible();
});

test('commits by hand only when asked', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.write("UPDATE customers SET city = 'Congonhas' WHERE id = 1");
  await page.getByRole('button', { name: 'Manual', exact: true }).click();
  await sonda.run();
  await page.getByRole('button', { name: 'Roll back' }).click();
  await expect(page.getByRole('button', { name: 'Roll back' })).toHaveCount(0);
  expect(sonda.read('SELECT city FROM customers WHERE id = 1')).toEqual([{ city: 'Ouro Preto' }]);
  await sonda.run();
  await page.getByRole('button', { name: 'Commit' }).click();
  await expect.poll(() => sonda.read('SELECT city FROM customers WHERE id = 1')).toEqual([{ city: 'Congonhas' }]);
});

test('brings back the open scripts after closing the app', async ({ sonda }) => {
  const { page } = sonda;
  await sonda.connect();
  await sonda.write('SELECT 42 AS kept;');
  await expect.poll(() => page.evaluate(() => localStorage.getItem('sonda.openScripts'))).toContain('.sql');
  await page.reload();
  await expect(page.locator('.cm-content')).toContainText('SELECT 42 AS kept;');
});

test('turns a messy file into a table, correcting what Claude got wrong', async ({ sonda }) => {
  const { page } = sonda;
  const claude = async (file: string) => {
    await page.evaluate(async (claudePath) => {
      const r = await fetch('/api/rpc/saveAiConfig', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ claudePath }) });
      if (!r.ok) throw new Error(await r.text());
    }, join(sonda.dir, file));
    const looked = page.waitForResponse(/aiStatus/);
    await page.reload();
    await looked;
  };
  // Without Claude nothing of this is there.
  await claude('nobody');
  await expect(page.getByRole('heading', { name: 'Where to?' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Files' })).toHaveCount(0);
  await claude('claude');
  await expect(page.getByRole('heading', { name: 'Files' })).toBeVisible();
  const name = 'january.csv';
  const buffer = Buffer.from('Sales of january;;\nCode;Customer;Amount\n1;Ana;1.234,50\n2;Bento;10,00\n009;Zeca;7,25\n;Total;1.251,75\n');
  const load = async (n: string, b: Buffer) => {
    const chooser = page.waitForEvent('filechooser');
    await sonda.go('File to table');
    await page.getByRole('button', { name: /Choose any file/ }).click();
    await (await chooser).setFiles({ name: n, mimeType: 'text/csv', buffer: b });
  };
  await load(name, buffer);
  const dialog = page.getByRole('dialog');
  await dialog.getByRole('button', { name: 'Prepare with Claude' }).click();
  await expect(dialog.getByText('3 lines checked')).toBeVisible();
  await expect(dialog.getByText('1234.5', { exact: true })).toBeVisible();
  await expect(dialog.getByText('1.234,50')).toBeVisible();
  await dialog.getByRole('button', { name: 'Create the table' }).click();
  await expect(page.getByRole('dialog', { name: 'Cross with a database' })).toBeVisible();
  await page.getByRole('button', { name: 'Not now' }).click();
  await expect(page.getByRole('gridcell', { name: 'Zeca' })).toBeVisible();

  // The next file of the same format doesn't need Claude, and takes the place of the old rows.
  await load('february.csv', Buffer.from('Sales of february;;\nCode;Customer;Amount\n3;Clara;5,00\n'));
  await expect(dialog.getByText('This format is already known')).toBeVisible();
  await dialog.getByRole('button', { name: 'Update sales' }).click();
  await page.getByRole('button', { name: 'Not now' }).click();
  await expect(page.getByRole('gridcell', { name: 'Clara' })).toBeVisible();
  await expect(page.getByRole('gridcell', { name: 'Zeca' })).toHaveCount(0);
});
