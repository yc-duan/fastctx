// One owner from press to release. In particular, losing the capture,
// hiding a view or switching apps must not commit a partial gesture.
export class CardPointer {
  private stop: (() => void) | null = null;

  constructor(private readonly released: () => void) {}

  cancel(): void { this.stop?.(); }
  get held(): boolean { return !!this.stop; }

  start(
    event: PointerEvent, surface: HTMLElement, threshold: number,
    move: (event: PointerEvent) => void, end: (commit: boolean, moved: boolean) => void,
  ): void {
    if (this.held || event.button !== 0 || !event.isPrimary) return;
    const abort = new AbortController();
    const { signal } = abort;
    const id = event.pointerId;
    let moving = false;
    const finish = (commit: boolean) => {
      abort.abort();
      this.stop = null;
      if (surface.hasPointerCapture(id)) surface.releasePointerCapture(id);
      end(commit, moving);
      this.released();
    };
    const update = (at: PointerEvent) => {
      if (id !== at.pointerId || !this.stop) return;
      if (!surface.isConnected || !surface.getClientRects().length) return finish(false);
      if (!moving) {
        if (Math.hypot(at.clientY - event.clientY, at.clientX - event.clientX) < threshold) return;
        surface.setPointerCapture(id);
        moving = true;
      }
      move(at);
    };
    this.stop = () => finish(false);
    window.addEventListener("pointermove", update, { capture: true, signal });
    window.addEventListener("pointerup", (up) => {
      if (up.pointerId !== id) return;
      if (moving) update(up);
      if (this.stop) finish(surface.isConnected && !!surface.getClientRects().length);
    }, { capture: true, signal });
    window.addEventListener("pointercancel", (at) => {
      if (at.pointerId === id) finish(false);
    }, { capture: true, signal });
    surface.addEventListener("lostpointercapture", (at) => {
      if (at.target === surface && at.pointerId === id) finish(false);
    }, { signal });
    window.addEventListener("blur", this.stop, { signal });
    window.addEventListener("keydown", (key) => {
      if (key.key !== "Escape") return;
      key.preventDefault();
      key.stopPropagation();
      finish(false);
    }, { capture: true, signal });
  }
}
