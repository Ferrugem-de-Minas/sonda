<script lang="ts">
  /** Serves the MCP while the app is open, and shows its questions over any screen. */
  import { onMount } from 'svelte';
  import { tr } from '../lib/i18n';
  import { questions, startMcp, type Question } from './bridge';
  import { handlers } from './handle';
  import './mcp.css';

  let question = $state.raw<Question | undefined>(questions.get()[0]);
  let values = $state<Record<string, string>>({});
  const missing = $derived(!!question?.fields.some((f) => (f.match === undefined ? !f.optional && !values[f.key] : values[f.key]?.trim() !== f.match)));

  onMount(() => {
    const off = questions.subscribe(() => {
      const next = questions.get()[0];
      if (next === question) return;
      // What was typed in one question can't stay for the next.
      values = {};
      question = next;
    });
    const stop = startMcp(handlers);
    return () => {
      off();
      stop();
    };
  });

  function submit(e: SubmitEvent) {
    e.preventDefault();
    const q = question;
    if (q && !missing) q.answer(Object.fromEntries(q.fields.map((f) => [f.key, values[f.key] ?? ''])));
  }
</script>

{#if question}
  {@const q = question}
  <div class="mcp-backdrop" role="alertdialog" aria-modal="true" aria-label={q.title}>
    <!-- No button gets the focus: an Enter typed elsewhere confirms nothing. -->
    <form class="mcp-ask" onsubmit={submit}>
      <p class="mcp-from">{tr('Pedido do terminal', 'Request from the terminal')}</p>
      <p class="mcp-title">{q.title}</p>
      {#if q.items.length}
        <ul>
          {#each q.items as item, i (i)}<li>{item}</li>{/each}
        </ul>
      {/if}
      {#each q.fields as f (f.key)}
        <label class="mcp-field">
          <span>{f.label}</span>
          <input type={f.secret ? 'password' : 'text'} autocomplete="off" placeholder={f.match} value={values[f.key] ?? ''} oninput={(e) => (values[f.key] = e.currentTarget.value)} />
        </label>
      {/each}
      {#if q.fields.some((f) => f.secret)}
        <p class="mcp-from">{tr('O que você digitar aqui fica no app e não vai para o Claude.', 'What you type here stays in the app and does not go to Claude.')}</p>
      {/if}
      <div class="mcp-buttons">
        <button type="button" onclick={() => q.answer(null)}>{tr('Cancelar', 'Cancel')}</button>
        <button type="submit" class="mcp-yes" disabled={missing}>{q.yes}</button>
      </div>
    </form>
  </div>
{/if}
