/** The widths of the side bar and of the panel at the right, dragged by their edges and kept. */
import { ui } from '../../state/ui.svelte';

const kept = (key: string, first: number) => Number(localStorage.getItem(key) ?? first);
const between = (min: number, n: number, max: number) => Math.min(max, Math.max(min, n));

/** Calls back while the pointer moves, until it is let go. */
function follow(e: PointerEvent, onMove: (x: number) => void, onEnd: () => void) {
  e.preventDefault();
  const move = (ev: PointerEvent) => onMove(ev.clientX);
  const up = () => {
    window.removeEventListener('pointermove', move);
    window.removeEventListener('pointerup', up);
    onEnd();
  };
  window.addEventListener('pointermove', move);
  window.addEventListener('pointerup', up);
}

export class Widths {
  side = $state(kept('sonda.side', 280));
  private assistant = $state(kept('sonda.aiWidth', 420));
  private details = $state(kept('sonda.detailsWidth', 320));

  get panel() {
    return ui.shownPanel === 'details' ? this.details : this.assistant;
  }
  dragSide(e: PointerEvent) {
    follow(e, (x) => (this.side = between(200, x, 520)), () => localStorage.setItem('sonda.side', String(this.side)));
  }
  dragPanel(e: PointerEvent) {
    const which = ui.shownPanel === 'details' ? 'details' : 'assistant';
    const start = e.clientX;
    const width = this[which];
    follow(
      e,
      (x) => (this[which] = between(which === 'details' ? 260 : 320, width + start - x, 760)),
      () => localStorage.setItem(which === 'details' ? 'sonda.detailsWidth' : 'sonda.aiWidth', String(this[which])),
    );
  }
}
