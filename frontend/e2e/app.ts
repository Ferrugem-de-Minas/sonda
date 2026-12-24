/** Opens Sonda as a person would: its own server, connections and database for each test. */
import { test as base, expect, type Page } from '@playwright/test';
import { spawn } from 'node:child_process';
import { chmodSync, copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { DatabaseSync } from 'node:sqlite';

const here = import.meta.dirname;
const SERVER = process.env.SONDA_SERVER ?? resolve(here, '../../target/debug/sonda-server');
const DIST = process.env.SONDA_DIST ?? resolve(here, '../dist');

function shop(path: string) {
  const db = new DatabaseSync(path);
  db.exec(`
    CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, city TEXT);
    CREATE TABLE orders (id INTEGER PRIMARY KEY, customer_id INTEGER NOT NULL REFERENCES customers(id), total REAL NOT NULL);
    INSERT INTO customers VALUES (1, 'Ana', 'Ouro Preto'), (2, 'Bento', 'Mariana'), (3, 'Clara', NULL);
    INSERT INTO orders VALUES (1, 1, 10), (2, 1, 20), (3, 2, 12);
  `);
  db.close();
}

const freePort = () =>
  new Promise<number>((done) => {
    const s = createServer().listen(0, '127.0.0.1', () => {
      const { port } = s.address() as { port: number };
      s.close(() => done(port));
    });
  });

export interface Sonda {
  page: Page;
  dir: string;
  /** Reads the database behind the app's back. */
  read(sql: string): Record<string, unknown>[];
  /** Double-clicks the connection and waits for its tables. */
  connect(): Promise<void>;
  openTable(name: string): Promise<void>;
  /** A new editor with this text. */
  write(sql: string): Promise<void>;
  run(): Promise<void>;
  /** Goes to an action by its name, with Ctrl+K. */
  go(name: string): Promise<void>;
}

export const test = base.extend<{ sonda: Sonda }>({
  sonda: async ({ page }, use) => {
    const dir = mkdtempSync(join(tmpdir(), 'sonda-e2e-'));
    const file = join(dir, 'shop.db');
    shop(file);
    shop(join(dir, 'other.db'));
    copyFileSync(join(here, 'claude.mjs'), join(dir, 'claude'));
    chmodSync(join(dir, 'claude'), 0o755);
    mkdirSync(join(dir, 'home'));
    const conn = { id: 'shop', name: 'Shop', driver: 'sqlite', host: '', port: null, database: '', user: '', password: '', savePassword: true, sslMode: 'disable', file, color: null, readOnly: false, ssh: null, environment: 'development' };
    writeFileSync(join(dir, 'store.json'), JSON.stringify([conn]));
    const port = await freePort();
    const env = { ...process.env, HOME: join(dir, 'home'), XDG_CONFIG_HOME: join(dir, 'config'), XDG_DATA_HOME: join(dir, 'data'), LC_ALL: 'en_US.UTF-8', LANG: 'en_US.UTF-8', LANGUAGE: '' };
    const server = spawn(SERVER, ['--port', String(port), '--dist', DIST, '--store', join(dir, 'store.json')], { env, stdio: 'ignore' });
    const url = `http://127.0.0.1:${port}/`;
    await expect.poll(() => fetch(url).then((r) => r.ok, () => false), { timeout: 10_000 }).toBe(true);
    const errors: string[] = [];
    page.on('pageerror', (e) => errors.push(e.stack ?? e.message));
    page.on('console', (m) => m.type() === 'error' && !/Failed to load resource/.test(m.text()) && errors.push(m.text()));
    await page.goto(url);
    const tree = page.getByRole('tree');
    await use({
      page,
      dir,
      read(sql) {
        const db = new DatabaseSync(file, { readOnly: true, timeout: 3000 });
        try {
          return db.prepare(sql).all() as Record<string, unknown>[];
        } finally {
          db.close();
        }
      },
      async connect() {
        await tree.getByText('Shop', { exact: true }).first().dblclick();
        await expect(tree.getByText('customers', { exact: true })).toBeVisible();
      },
      async openTable(name) {
        await tree.getByText(name, { exact: true }).dblclick();
        await expect(page.getByRole('tab', { name })).toBeVisible();
      },
      async write(sql) {
        await page.getByRole('button', { name: 'SQL editor' }).first().click();
        await page.locator('.cm-content').click();
        await page.keyboard.insertText(sql);
      },
      async run() {
        await page.locator('.cm-content').click();
        await page.keyboard.press('Control+Enter');
      },
      async go(name) {
        await page.keyboard.press('Control+k');
        await page.keyboard.insertText(name);
        await page.getByRole('option').filter({ hasText: name }).first().click();
      },
    });
    await page.close();
    server.kill();
    rmSync(dir, { recursive: true, force: true });
    expect(errors, 'errors in the console').toEqual([]);
  },
});
export { expect };
