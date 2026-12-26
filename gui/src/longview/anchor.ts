import { onMotion, reducedMotion } from "../motion";
import { layoutScroll } from "../layout-scroll";

/** A fold owns only the displacement caused by its own height write.
 * Changes between frames belong to the reader or the surrounding list.
 * They must not be replayed as another scroll on the next animation tick. */
export class AnchorLayout {
  private locks = 0;
  private revision = 0;
  private previousAnchor = "";
  private previousBehavior = "";

  constructor(readonly scroller: HTMLElement) {}

  /** Let the motion finish, but give the reader full control of the view. */
  release(): void {
    this.revision++;
  }

  hold(anchor: HTMLElement): { change: (write: () => void) => number; release: () => void } {
    const { scroller, revision } = this;
    let fraction = 0;
    if (this.locks++ === 0) {
      this.previousAnchor = scroller.style.overflowAnchor;
      this.previousBehavior = scroller.style.scrollBehavior;
      scroller.style.overflowAnchor = "none";
      scroller.style.scrollBehavior = "auto";
    }
    return {
      change: (write) => {
        if (revision !== this.revision || !anchor.isConnected || !scroller.contains(anchor) || !scroller.clientHeight) {
          write();
          return 0;
        }
        // Screen coordinates include any clamping already done by the browser.
        const before = anchor.getBoundingClientRect().top;
        write();
        if (!anchor.isConnected) return 0;
        const delta = anchor.getBoundingClientRect().top - before + fraction;
        const step = Math.round(delta);
        if (!step) {
          fraction = delta;
          return fraction;
        }
        const from = scroller.scrollTop;
        layoutScroll(scroller, from + step);
        const rest = delta - (scroller.scrollTop - from);
        // At a physical edge, never carry a rejected movement into a later frame.
        fraction = Math.abs(rest) < 1 ? rest : 0;
        return fraction;
      },
      release: () => {
        if (--this.locks === 0) {
          scroller.style.overflowAnchor = this.previousAnchor;
          scroller.style.scrollBehavior = this.previousBehavior;
        }
      },
    };
  }

  destroy(): void {
    this.release();
  }
}

export interface FoldFrame { time: number; height: number; anchorError: number; }
export interface FoldMotion { cancelled: boolean; reduced: boolean; }

/** Animate only the clipping box. Keep the clicked element alive throughout
 * the transition. A reversal begins at the currently painted height. */
export class AnchoredHeight {
  private active: { animation: Animation; finish: (cancelled: boolean) => void; retarget: (height: number) => void } | null = null;

  constructor(readonly box: HTMLElement, private layout: AnchorLayout, private frame?: (frame: FoldFrame) => void) {}

  private motionChanged = (): void => { if (reducedMotion()) this.active?.finish(false); };

  /** Whether the box is on its way to a height now. */
  get moving(): boolean {
    return this.active !== null;
  }

  /** A source or viewport changed while opening. Keep the original completion
   * promise and anchor, and continue from the painted height to the new target. */
  resize(height: number, anchor: HTMLElement): void {
    if (this.active) { this.active.retarget(height); return; }
    const held = this.layout.hold(anchor);
    held.change(() => { this.box.style.height = `${Math.round(height)}px`; });
    held.release();
  }

  to(height: number, anchor: HTMLElement): Promise<FoldMotion> {
    this.active?.finish(true);
    // Chromium rounds scrollTop to CSS pixels even at high device scales:
    // the box moves in whole pixels, which leave no residual jump under the
    // pointer, never past where it goes, and ends at the exact height, the
    // one it keeps once nothing holds it.
    let from = this.box.getBoundingClientRect().height;
    const style = getComputedStyle(this.box);
    const token = style.getPropertyValue("--expand").trim();
    const duration = parseFloat(token) * (token.endsWith("ms") ? 1 : 1000);
    const reduced = reducedMotion();
    if (!Number.isFinite(duration)) throw new Error("--expand must be a CSS time");
    const held = this.layout.hold(anchor);
    const paint = (size: number, time: number): void => {
      const anchorError = held.change(() => { this.box.style.height = `${size}px`; });
      this.frame?.({ time, height: this.box.getBoundingClientRect().height, anchorError });
    };
    if (reduced || duration === 0 || Math.abs(height - from) < 0.01) {
      paint(height, performance.now());
      held.release();
      return Promise.resolve({ cancelled: false, reduced });
    }
    const animation = this.box.animate([], {
      duration, easing: style.getPropertyValue("--expand-easing").trim(), fill: "both",
    });
    // The motion's clock starts with its first frame: what opening the box
    // took (its rows made, laid out) is not spent from the motion.
    animation.pause();
    return new Promise((resolve) => {
      let request = 0;
      const unfollow = onMotion(this.motionChanged);
      const finish = (cancelled: boolean): void => {
        if (this.active?.animation !== animation) return;
        cancelAnimationFrame(request);
        const final = cancelled ? this.box.getBoundingClientRect().height : height;
        unfollow();
        animation.cancel();
        paint(final, performance.now());
        held.release();
        this.active = null;
        resolve({ cancelled, reduced: reduced || reducedMotion() });
      };
      const retarget = (target: number): void => {
        if (Math.abs(target - height) < 0.01) return;
        from = this.box.getBoundingClientRect().height;
        height = target;
        animation.currentTime = 0;
      };
      this.active = { animation, finish, retarget };
      const tick = (time: number): void => {
        if (animation.playState === "paused") animation.play();
        const progress = animation.effect?.getComputedTiming().progress ?? 0;
        const step = progress >= 1 ? height : Math.round(from + (height - from) * progress);
        paint(Math.min(Math.max(step, Math.min(from, height)), Math.max(from, height)), time);
        request = requestAnimationFrame(tick);
      };
      request = requestAnimationFrame(tick);
      animation.finished.then(() => finish(false), () => {});
    });
  }

  destroy(): void {
    this.active?.finish(true);
  }
}
