import { defineConfig } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// The desktop app (Tauri) loads the built files; `npm run dev` proxies the
// API to the web server (cargo run -p sonda-server) on port 7878.
export default defineConfig({
  plugins: [svelte()],
  base: './',
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    proxy: { '/api': 'http://127.0.0.1:7878' },
  },
  build: { target: 'es2021', chunkSizeWarningLimit: 1200 },
});
