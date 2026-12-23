/** Takes the focus when it appears. The `autofocus` attribute does nothing when something else already has it. */
export function focus(el: HTMLElement) {
  queueMicrotask(() => el.focus());
}
