<script lang="ts">
  import { reportShell } from '../../api';
  import { tr } from '../../lib/i18n';

  let { page, title, onsaid }: { page: string; title: string; onsaid: (ok: boolean, text: string) => void } = $props();
  let frame = $state<HTMLIFrameElement>();
  let shell = $state<string | null | undefined>();
  void reportShell().then((s) => (shell = s));
  let sent = false;
  let heard = false;
  // A page that says nothing didn't run: a blank report must not look ready.
  $effect(() => {
    if (shell === undefined) return;
    const t = setTimeout(() => heard || onsaid(false, tr('o script da página não rodou', "the script of the page didn't run")), 6000);
    return () => clearTimeout(t);
  });

  function load() {
    // The page also "loads" when it is written into the shell.
    if (!shell || sent) return;
    sent = true;
    frame?.contentWindow?.postMessage(page, '*');
  }
  function message(e: MessageEvent) {
    // The page is code from outside: only these two things are heard, as plain text.
    if (!frame || e.source !== frame.contentWindow) return;
    heard = true;
    if (e.data?.sonda === 'ready') onsaid(true, '');
    else if (e.data?.sonda === 'error') onsaid(false, String(e.data.text ?? '').slice(0, 500));
  }
</script>

<svelte:window onmessage={message} />
{#if shell !== undefined}
  <iframe bind:this={frame} {title} sandbox="allow-scripts" referrerpolicy="no-referrer" src={shell ?? undefined} srcdoc={shell ? undefined : page} onload={load}></iframe>
{/if}

<style>
  iframe {
    display: block;
    width: 100%;
    height: 100%;
    border: 0;
    background: #fff;
    color-scheme: light;
  }
</style>
