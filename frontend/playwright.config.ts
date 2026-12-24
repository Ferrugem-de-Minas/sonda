import { defineConfig } from '@playwright/test';

// Uses the built interface and the web server. Build them first:
//   npm run build && cargo build -p sonda-server
export default defineConfig({
  testDir: 'e2e',
  timeout: 30_000,
  workers: 4,
  retries: process.env.CI ? 1 : 0,
  reporter: process.env.CI ? 'github' : 'list',
  use: { channel: 'chrome', locale: 'en-US', viewport: { width: 1440, height: 900 }, screenshot: 'only-on-failure' },
});
