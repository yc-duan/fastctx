import { msOf, reducedMotion } from "../motion";
import type { LineViewport } from "./viewport";

// Chromium latches a touch to its first scroller. Pass only the unused
// vertical distance to the next one; leave horizontal pans and pinch to it.
export function chainTouch(viewport: LineViewport): () => void {
  const element = viewport.element;
  let pointer: number | null = null;
  let x = 0;
  let y = 0;
  let time = 0;
  let speed = 0;
  let vertical = false;
  let momentum: AbortController | undefined;
  const move = (delta: number): void => viewport.chain(viewport.scrollBy(delta));

  const down = (event: PointerEvent): void => {
    if (event.pointerType !== "touch" || !event.isPrimary) return;
    momentum?.abort();
    pointer = event.pointerId;
    x = event.clientX;
    y = event.clientY;
    time = event.timeStamp;
    speed = 0;
    vertical = false;
    element.setPointerCapture(pointer);
  };
  const drag = (event: PointerEvent): void => {
    if (pointer !== event.pointerId) return;
    const delta = y - event.clientY;
    if (!vertical && (Math.abs(delta) < 3 || Math.abs(event.clientX - x) > Math.abs(delta))) return;
    vertical = true;
    event.preventDefault();
    // A single coalesced sample with a tiny time delta isn't a fling.
    const dt = event.timeStamp - time;
    const sample = Math.min(4, Math.max(-4, delta / Math.max(8, dt)));
    speed = dt > 80 || speed * sample <= 0 ? sample : 0.5 * (sample + speed);
    move(delta);
    y = event.clientY;
    time = event.timeStamp;
  };
  const up = (event: PointerEvent): void => {
    if (pointer !== event.pointerId) return;
    pointer = null;
    if (!vertical || reducedMotion() || event.type === "pointercancel" || event.timeStamp - time > 80) return;
    const duration = msOf(getComputedStyle(element).getPropertyValue("--fold"));
    const distance = speed * duration / 3;
    if (duration <= 0 || Math.abs(distance) < 1) return;
    // The next contact may be on another tool, the transcript or a dialog.
    // Listen only during the fling, not once per mounted line viewport.
    const motion = momentum = new AbortController();
    const stop = () => motion.abort();
    const options = { signal: motion.signal, capture: true, passive: true };
    for (const type of ["pointerdown", "wheel", "keydown", "blur", "pagehide"]) {
      window.addEventListener(type, stop, options);
    }
    const started = performance.now();
    let last = 0;
    const tick = (now: number): void => {
      if (!element.isConnected || !element.clientHeight || document.hidden) return stop();
      const progress = Math.min(1, Math.max(0, now - started) / duration);
      const offset = distance * (1 - (1 - progress) ** 3);
      move(offset - last);
      last = offset;
      if (progress < 1) request = requestAnimationFrame(tick);
      else stop();
    };
    let request = requestAnimationFrame(tick);
    motion.signal.addEventListener("abort", () => {
      cancelAnimationFrame(request);
      momentum = undefined;
    }, { once: true });
  };
  element.addEventListener("pointerdown", down);
  element.addEventListener("pointermove", drag);
  element.addEventListener("pointerup", up);
  element.addEventListener("pointercancel", up);
  return () => {
    momentum?.abort();
    element.removeEventListener("pointerdown", down);
    element.removeEventListener("pointermove", drag);
    element.removeEventListener("pointerup", up);
    element.removeEventListener("pointercancel", up);
  };
}
