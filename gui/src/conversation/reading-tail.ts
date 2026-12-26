import { layoutScroll, recordScroll } from "../layout-scroll";
import { glideSent, showInPlace, type Glide } from "./sent-glide";

type Place = { key: string; offset: number };
interface Transcript {
  anchor(): Place | null;
  elementOf(key: string): HTMLElement | null;
}
interface FrameStart {
  place: Place | null;
  height: number;
  remaining: number;
}
interface Arrival {
  start: FrameStart;
  motion: Glide;
  travel: number;
}

/** The arrow, tail-follow and the send animation are one decision. In
 * history the virtual list owns the reader's row. At the tail, only the
 * distance left to glide is animated, never the height of unloaded pages. */
export class ReadingTail {
  private pending: FrameStart | null = null;
  private arrival: Arrival | null = null;
  private extra = 0;
  private previous: { height: number; top: number; end: number } | null = null;
  private attached = true;

  constructor(
    private readonly box: HTMLElement,
    private readonly end: HTMLElement,
    private readonly arrow: HTMLButtonElement,
    private readonly transcript: Transcript,
  ) {}

  get following(): boolean { return this.attached; }

  /** The previous screen must remain mounted while a tall bubble slides in. */
  get departure(): string | undefined {
    return (this.pending ?? this.arrival?.start)?.place?.key;
  }

  /** Called before removing a draft, tray or queue row. Several sends may
   * share a render, in which case they share a single starting position. */
  capture(): void {
    const { box } = this;
    if (this.pending || !box.clientHeight) return;
    const remaining = Math.max(0, this.end.offsetTop - box.clientHeight) - box.scrollTop;
    // Away from the tail the virtual list already maintains its own anchor.
    if (!this.attached && remaining > box.clientHeight) return;
    this.pending = {
      place: this.transcript.anchor(),
      height: box.clientHeight,
      remaining,
    };
  }

  /** Resolve the same line in the new coordinate system. A page becoming
   * available above it can change its absolute offset by millions of pixels. */
  private position(start: FrameStart): number | null {
    const { box } = this;
    const { place } = start;
    const row = place && this.transcript.elementOf(place.key);
    if (!place || !row) return null;
    const oldTop = box.scrollTop + row.getBoundingClientRect().top - box.getBoundingClientRect().top + place.offset;
    return Math.max(0, oldTop);
  }

  /** Consume the capture on this render, even if an early receipt overtook
   * the outgoing state or the user is reading well above the new block. */
  rendered(block: HTMLElement | null): void {
    const start = this.pending;
    this.pending = null;
    if (start && this.box.clientHeight) {
      const released = this.box.clientHeight - start.height;
      const height = block?.getBoundingClientRect().height ?? 0;
      const from = this.position(start);
      if (!this.attached) {
        if (from !== null) this.keepReading(from);
        else this.place();
        if (block) showInPlace(block, this.box);
        return;
      }
      const limit = Math.max(0, this.end.offsetTop - this.box.clientHeight);
      const travel = from === null ? Math.min(limit, Math.max(0, start.remaining + height - released)) : limit - from;
      if (block || Math.abs(travel) > 1) {
        this.stop();
        const rise = Math.max(0, Math.round(height - Math.max(0, travel)));
        const motion = glideSent(block, this.end, rise, () => this.place(), () => {
          this.arrival = null;
          this.place();
        });
        if (motion) this.arrival = { start, motion, travel };
      }
    }
    this.place();
  }

  /** ResizeObservers and the animation clock use the same position, even
   * when the list or the input changes size between two animation frames. */
  place(): void {
    const { box, end, arrival } = this;
    if (!box.clientHeight) return;
    if (!this.attached) {
      const last = this.previous;
      // A keyboard, tray or multiline draft can shrink outside a transcript
      // render. Restore only a browser clamp, never a scroll by the reader.
      if (last && box.clientHeight > last.height && box.scrollTop < last.top
        && Math.abs(end.offsetTop - last.end) <= 1 && box.scrollTop + box.clientHeight >= box.scrollHeight - 1) {
        this.keepReading(last.top);
      } else this.remember();
      return;
    }
    if (!arrival) {
      this.reserve(0);
      layoutScroll(box, box.scrollHeight);
      return;
    }
    const bottom = end.offsetTop - box.clientHeight;
    const limit = Math.max(0, bottom);
    const from = this.position(arrival.start);
    if (from !== null) arrival.travel = limit - from;
    const left = Math.round(arrival.travel * (1 - arrival.motion.progress()));
    const at = Math.max(0, limit - left);
    this.reserve(at > 0 ? Math.max(0, at - bottom) : 0);
    layoutScroll(box, at);
  }

  /** A queue row or status line can free more room than the new content
   * fills. Preserve only the otherwise clamped part of a visible row;
   * never create a scrollable page of empty space beyond the reader. */
  private keepReading(target: number): void {
    const { box } = this;
    const bottom = this.end.offsetTop - box.clientHeight;
    // Keep the signed bottom: a short conversation may now fit the pane.
    const needed = target > 0 ? Math.max(0, Math.round(target - bottom)) : 0;
    this.reserve(Math.min(needed, Math.floor(box.clientHeight * 0.75)));
    if (Math.abs(target - box.scrollTop) > 0.5) layoutScroll(box, target);
    this.remember();
  }

  private reserve(px: number): void {
    if (this.extra === px) return;
    this.extra = px;
    this.end.style.height = px ? `${px}px` : "";
  }

  private remember(): void {
    const { box } = this;
    if (this.attached || !box.clientHeight) return;
    const end = this.end.offsetTop;
    const top = box.scrollTop;
    const height = box.clientHeight;
    if (this.extra) this.reserve(Math.min(this.extra, Math.max(0, Math.round(top + height - end))));
    this.previous = { top, height, end };
  }

  pause(): void {
    this.stop();
    this.attached = false;
    this.arrow.hidden = false;
    this.remember();
  }

  follow(): void {
    this.stop();
    this.attached = true;
    this.arrow.hidden = true;
    this.previous = null;
    this.reserve(0);
    recordScroll(this.box);
  }

  stop(): void {
    this.pending = null;
    this.arrival?.motion.stop();
    this.arrival = null;
  }
}
