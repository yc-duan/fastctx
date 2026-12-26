import { msOf, onMotion, reducedMotion } from "../motion";

export interface Glide {
  progress(): number;
  stop(): void;
}

/** Animate the outgoing block, never a saved scrollTop. The owner of the
 * viewport uses this same clock with the current, untransformed layout. */
export function glideSent(
  block: HTMLElement | null,
  end: HTMLElement,
  rise: number,
  draw: () => void,
  done: () => void,
): Glide | null {
  // A newly queued message moves the composer, not a transcript bubble.
  const clock = block ?? end;
  if (reducedMotion() || typeof clock.animate !== "function") return null;
  const style = getComputedStyle(clock);
  const duration = msOf(style.getPropertyValue(block ? "--glide" : "--settle"));
  if (duration <= 0) return null;
  const animation = clock.animate(rise ? [{ transform: `translateY(${rise}px)` }, { transform: "none" }] : [], {
    duration,
    fill: "both",
    easing: style.getPropertyValue("--glide-easing").trim() || "ease",
  });
  // Drive both effects from the same rendered frame. A compositor-only
  // transform can get ahead of a busy main thread during reconciliation.
  animation.pause();
  animation.currentTime = 0;
  let start: number | undefined;
  let frame = 0;
  let over = false;
  const stop = () => {
    if (over) return;
    over = true;
    cancelAnimationFrame(frame);
    unlisten();
    animation.oncancel = null;
    animation.cancel();
  };
  const finish = () => {
    if (over) return;
    stop();
    done();
  };
  const unlisten = onMotion(() => { if (reducedMotion()) finish(); });
  const step = (time: number) => {
    if (over) return;
    start ??= time;
    if (!end.isConnected || animation.playState === "idle" || time - start >= duration) return finish();
    animation.currentTime = time - start;
    draw();
    frame = requestAnimationFrame(step);
  };
  frame = requestAnimationFrame(step);
  animation.oncancel = finish;
  return {
    progress: () => animation.effect?.getComputedTiming().progress ?? 0,
    stop,
  };
}

/** In history, only the portion already in view can arrive. Do not add
 * any transformed overflow or move the transcript to reveal it. */
export function showInPlace(block: HTMLElement, scroller: HTMLElement): void {
  if (reducedMotion() || typeof block.animate !== "function") return;
  const rect = block.getBoundingClientRect();
  const view = scroller.getBoundingClientRect();
  if (rect.top >= view.bottom || rect.bottom <= view.top) return;
  const duration = msOf(getComputedStyle(block).getPropertyValue("--enter"));
  if (duration > 0) block.animate([{ opacity: 0 }, { opacity: 1 }], { duration, easing: "ease-out" });
}
