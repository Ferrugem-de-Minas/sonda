import '@fontsource/red-hat-text/400.css';
import '@fontsource/red-hat-text/500.css';
import '@fontsource/red-hat-text/600.css';
import '@fontsource/red-hat-mono/400.css';
import '@fontsource/red-hat-mono/500.css';
import '@fontsource/red-hat-display/600.css';
import '@fontsource/red-hat-display/700.css';
import './app.css';
import { mount } from 'svelte';
import App from './App.svelte';

export default mount(App, { target: document.getElementById('app')! });

// Screen tests drive the app through this handle; it only exists with ?e2e in the address.
if (new URLSearchParams(location.search).has('e2e')) {
  void import('./state/app.svelte').then(({ app }) => ((window as unknown as { __app: unknown }).__app = app));
}
