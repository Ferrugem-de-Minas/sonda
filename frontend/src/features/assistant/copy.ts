/** Copies a text and says so. */
import { tr } from '../../lib/i18n';
import { ui } from '../../state/ui.svelte';

export async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text);
    ui.notify(tr('Copiado.', 'Copied.'), 'ok');
  } catch {
    ui.notify(tr('Não consegui copiar.', "Couldn't copy."), 'error');
  }
}
