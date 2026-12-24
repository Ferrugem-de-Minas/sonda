/** Where the person is looking at in a diagram: moving, zooming and the way there. */
import type { Rect } from './geometry';

export interface View {
  x: number;
  y: number;
  k: number;
}
export const zoomLimit = (k: number) => Math.min(2.5, Math.max(0.1, k));

const reduced = typeof matchMedia !== 'undefined' && matchMedia('(prefers-reduced-motion: reduce)').matches;

export class Camera {
  size = $state({ w: 800, h: 600 });
  view = $state<View>({ x: 40, y: 40, k: 1 });
  /** Panning or zooming right now: boxes and lines skip hover work. */
  moving = $state(false);
  animating = $state(false);

  // Pointer and wheel events can come several times a frame; the view
  // changes once per frame, with the latest value.
  private next: View | null = null;
  private frame = 0;
  private timer: ReturnType<typeof setTimeout> | undefined;
  private anim = 0;

  /** The view as it will be on the next frame. */
  get current() {
    return this.next ?? this.view;
  }

  set(v: View) {
    this.next = v;
    this.moving = true;
    clearTimeout(this.timer);
    this.timer = setTimeout(() => (this.moving = false), 180);
    if (!this.frame)
      this.frame = requestAnimationFrame(() => {
        this.frame = 0;
        if (this.next) this.view = this.next;
        this.next = null;
      });
  }

  goTo(target: View, animate: boolean) {
    this.stop();
    this.next = null;
    if (!animate || reduced) {
      this.view = target;
      return;
    }
    const from = { ...this.view };
    const t0 = performance.now();
    this.animating = true;
    const step = (now: number) => {
      const t = Math.min(1, (now - t0) / 260);
      const e = 1 - Math.pow(1 - t, 3);
      this.view = { x: from.x + (target.x - from.x) * e, y: from.y + (target.y - from.y) * e, k: from.k + (target.k - from.k) * e };
      if (t < 1) this.anim = requestAnimationFrame(step);
      else this.animating = false;
    };
    this.anim = requestAnimationFrame(step);
  }
  stop() {
    cancelAnimationFrame(this.anim);
  }

  fit(b: Rect, animate: boolean) {
    const { w, h } = this.size;
    const k = Math.min(1.2, Math.max(0.15, Math.min((w - 80) / (b.x2 - b.x1), (h - 80) / (b.y2 - b.y1))));
    this.goTo({ k, x: (w - (b.x2 - b.x1) * k) / 2 - b.x1 * k, y: (h - (b.y2 - b.y1) * k) / 2 - b.y1 * k }, animate);
  }
  /** Keeps the point under the pointer still. */
  zoom(factor: number, cx = this.size.w / 2, cy = this.size.h / 2) {
    const v = this.current;
    const k = zoomLimit(v.k * factor);
    const f = k / v.k;
    this.set({ k, x: cx - (cx - v.x) * f, y: cy - (cy - v.y) * f });
  }
  /** Puts a point of the diagram in the middle. */
  center(x: number, y: number, k: number, animate = true) {
    this.goTo({ k, x: this.size.w / 2 - x * k, y: this.size.h / 2 - y * k }, animate);
  }
  world(p: { x: number; y: number }) {
    return { x: (p.x - this.view.x) / this.view.k, y: (p.y - this.view.y) / this.view.k };
  }
}
