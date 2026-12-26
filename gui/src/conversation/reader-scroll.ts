// Native scroll events can include both a layout correction and a reader's
// gesture. Upward intent must win before the next render. Follow again only
// at the actual lower edge, never because a resize made the view shorter.

import { atLayoutPosition, recordScroll } from "../layout-scroll";
import { cancelHandoff } from "../scroll-handoff";

interface Reader {
  available(): boolean;
  following(): boolean;
  release?(): void;
  moved(): void;
  pause(): void;
  follow(): void;
  latest(): void;
  draw?(): void;
}

/** Scroll offsets can be fractional even though both heights are integral. */
export function remaining(box: Element): number {
  return Math.max(0, box.scrollHeight - box.clientHeight - box.scrollTop);
}

const EDGE = 1;

function scrollsWithin(target: EventTarget | null, region: HTMLElement, down: boolean): boolean {
  for (let at = target instanceof Element ? target : null; at && at !== region; at = at.parentElement) {
    if (at.scrollHeight <= at.clientHeight || (down ? remaining(at) : at.scrollTop) <= 0.5) continue;
    if (/auto|scroll/.test(getComputedStyle(at).overflowY)) return true;
  }
  return false;
}

export class ReaderScroll {
  private drag: AbortController | null = null;
  private steering: AbortController | null = null;
  private towardEnd = false;
  private lastLayout = -Infinity;
  private height = 0;
  private content = 0;
  revision = 0;

  constructor(private readonly box: HTMLElement, private readonly reader: Reader) {
    recordScroll(box);
    const passive = { passive: true };
    for (const kind of ["wheel", "touchstart", "pointerdown", "keydown"] as const) {
      box.addEventListener(kind, () => reader.release?.(), { capture: true, passive: true });
    }
    box.addEventListener("wheel", (event) => {
      if (event.ctrlKey || event.shiftKey || !event.deltaY || Math.abs(event.deltaX) > Math.abs(event.deltaY)) return;
      // An edge handoff has already consumed this wheel event.
      if (!event.defaultPrevented) cancelHandoff(box);
      this.gesture(event.target, event.deltaY > 0);
    }, passive);
    let touch: Touch | undefined;
    box.addEventListener("touchstart", (event) => {
      cancelHandoff(box);
      touch = event.touches.length === 1 && reader.available() ? event.touches[0] : undefined;
    }, passive);
    box.addEventListener("touchmove", (event) => {
      const point = event.touches[0];
      if (!point || event.touches.length !== 1) { touch = undefined; return; }
      if (!touch) return;
      const dy = point.clientY - touch.clientY;
      if (Math.abs(dy) < 4) return;
      const dx = point.clientX - touch.clientX;
      touch = point;
      if (Math.abs(dy) >= Math.abs(dx)) this.gesture(event.target, dy < 0);
    }, passive);
    box.addEventListener("keydown", (event) => {
      cancelHandoff(box);
      const target = event.target as Element;
      if (event.defaultPrevented || target.closest("input, textarea, select, [contenteditable]")) return;
      if (event.key === " " && target.closest("button, a")) return;
      if (event.key === "End") {
        // Native End aims at the old scrollHeight, which can change as
        // intervening virtual rows are measured during the scroll.
        if (event.shiftKey || !reader.available() || scrollsWithin(target, box, true)) return;
        event.preventDefault();
        reader.latest();
        return;
      }
      if (["PageUp", "ArrowUp", "Home"].includes(event.key)) this.gesture(target, false);
      if (["PageDown", "ArrowDown"].includes(event.key)) this.gesture(target, true);
      if (event.key === " ") this.gesture(target, !event.shiftKey);
    });
    box.addEventListener("pointerdown", (event) => this.pressed(event), { capture: true, passive: true });
    box.addEventListener("scroll", () => this.scrolled(), passive);
  }

  get dragging(): boolean { return !!this.drag || !!this.steering; }

  /** Native movement may already be visible before its event is dispatched. */
  sync(): void {
    if (!atLayoutPosition(this.box)) this.scrolled();
  }

  /** A stream or the keyboard can change the scroll range without firing
   * a scroll event. Later native scrolling must use the new dimensions. */
  resized(): void {
    this.height = this.box.clientHeight;
    this.content = this.box.scrollHeight;
  }

  /** Disclosing a row or jumping to a hit supersedes earlier momentum
   * and any layout scroll event that has not been delivered yet. */
  select(): void {
    cancelHandoff(this.box);
    this.towardEnd = false;
    this.revision++;
    recordScroll(this.box);
  }

  /** Reattachment can reset scrollTop before any scroll event. It is not
   * upward intent, even when the pane has exactly its previous size. */
  rebase(): void {
    this.reset();
    recordScroll(this.box);
    this.resized();
  }

  reset(): void {
    cancelHandoff(this.box);
    this.drag?.abort();
    this.steering?.abort();
    this.drag = this.steering = null;
    this.towardEnd = false;
  }

  private gesture(target: EventTarget | null, down: boolean): void {
    this.steering?.abort();
    this.steering = null;
    if (!this.reader.available() || scrollsWithin(target, this.box, down)) return;
    this.towardEnd = down;
    // A downward gesture at the boundary may generate no scroll event.
    if (down && remaining(this.box) <= EDGE) {
      this.reachedEnd();
      return;
    }
    if (this.box.scrollHeight > this.box.clientHeight) this.read();
  }

  private read(): void {
    this.revision++;
    this.reader.pause();
    const now = performance.now();
    if (now - this.lastLayout > 200) this.reader.moved();
    this.lastLayout = now;
  }

  private reachedEnd(): void {
    this.towardEnd = false;
    if (!this.reader.following()) this.reader.follow();
  }

  private scrolled(): void {
    const { box, reader } = this;
    const { scrollTop, scrollHeight, clientHeight } = box;
    if (!clientHeight) return;
    const resized = clientHeight !== this.height || scrollHeight !== this.content;
    const went = recordScroll(box);
    this.height = clientHeight;
    this.content = scrollHeight;
    if (!reader.available()) return;
    if (went && this.dragging) {
      this.towardEnd = went > 0;
      this.read();
    }
    const below = scrollHeight - clientHeight - scrollTop;
    if (went > 0 && below <= EDGE && (this.towardEnd || !resized)) {
      this.reachedEnd();
    } else if (went && !resized && !reader.following() && !this.dragging) {
      // Momentum continues after touchend. An earlier send must not pull
      // that movement back on the next frame.
      this.revision++;
      reader.pause();
    } else if (went < 0 && !resized && below > EDGE && reader.following()) {
      // Some system scroll bars and accessibility actions send no wheel.
      this.towardEnd = false;
      this.read();
    }
    reader.draw?.();
  }

  private pressed(event: PointerEvent): void {
    const middle = event.pointerType === "mouse" && event.button === 1;
    const start = middle && !this.steering;
    this.reset();
    if (start) {
      // The browser can keep scrolling after a middle click until another
      // press or a key anywhere in the window.
      const controller = this.steering = new AbortController();
      const options = { signal: controller.signal, capture: true };
      const end = () => this.reset();
      const from = this.box.scrollTop;
      window.addEventListener("blur", end, options);
      window.addEventListener("keydown", end, options);
      window.addEventListener("pointerdown", (e) => { if (!this.box.contains(e.target as Node)) end(); }, options);
      window.addEventListener("pointerup", (e) => {
        if (e.pointerId === event.pointerId && this.box.scrollTop !== from) end();
      }, { ...options, once: true });
      window.addEventListener("pointercancel", end, options);
    } else if (!middle && event.target === this.box && event.pointerType !== "touch" && event.button === 0) {
      const controller = this.drag = new AbortController();
      const end = (e: PointerEvent) => {
        if (e.pointerId !== event.pointerId) return;
        this.reset();
        if (remaining(this.box) <= EDGE) this.reachedEnd();
      };
      window.addEventListener("pointerup", end, { signal: controller.signal });
      window.addEventListener("pointercancel", end, { signal: controller.signal });
      if (this.reader.available() && this.box.scrollHeight > this.box.clientHeight) this.read();
    }
  }
}
