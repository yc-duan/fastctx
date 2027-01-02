import { pageHidden } from "../world/visibility";

// Scroll coordinates belong to the mounted DOM. Only a visible row is
// reusable after the page leaves the desk or the WebView goes to sleep.
export interface ReadingPlace { key: string; offset: number }

export class ReadingVisit {
  private pending = true;
  private parked = false;
  private covered = false;
  private hidden = pageHidden();
  private closed = false;
  private queued = false;
  private saved: ReadingPlace | null = null;

  constructor(
    private readonly box: HTMLElement,
    private readonly remember: () => ReadingPlace | null,
    private readonly draw: () => void,
  ) {
    document.addEventListener("visibilitychange", this.visibility);
    document.addEventListener("fastctx-visibility", this.visibility);
    window.addEventListener("pagehide", this.hide);
    window.addEventListener("pageshow", this.visibility);
  }

  private hide = (): void => {
    this.hidden = true;
    this.defer();
  };

  private visibility = (): void => {
    this.hidden = pageHidden();
    if (this.hidden) this.defer();
    else this.arrive();
  };

  get away(): boolean { return this.closed || this.parked || this.covered || this.hidden; }
  get waiting(): boolean { return this.pending; }
  get place(): ReadingPlace | null { return this.saved; }

  park(on: boolean): void {
    this.parked = on;
    if (on) this.defer();
    else this.arrive();
  }

  cover(on: boolean): void {
    if (this.covered === on) return;
    this.covered = on;
    if (on) this.defer();
    else this.arrive();
  }

  private defer(): void {
    if (!this.pending) {
      this.saved = this.remember();
      this.pending = true;
    }
  }

  // The shell attaches its page synchronously after showing the desk.
  // Restore before the first paint, or from ResizeObserver if still hidden.
  arrive(): void {
    if (this.away || !this.pending || this.queued) return;
    this.queued = true;
    queueMicrotask(() => {
      this.queued = false;
      if (this.pending && !this.away && this.box.isConnected && this.box.clientHeight) this.draw();
    });
  }

  take(): ReadingPlace | null {
    this.pending = false;
    const place = this.saved;
    this.saved = null;
    return place;
  }

  close(): void {
    this.closed = true;
    document.removeEventListener("visibilitychange", this.visibility);
    document.removeEventListener("fastctx-visibility", this.visibility);
    window.removeEventListener("pageshow", this.visibility);
    window.removeEventListener("pagehide", this.hide);
  }
}
