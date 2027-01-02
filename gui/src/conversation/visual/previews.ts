// A strip may come from several machines. Read what is visible first,
// and do not keep a screenful of originals for every visited picture.
import type { Picture } from "../pictures";

const COUNT = 200;
const SPACE = 10 * 1024 * 1024;

/** A single tool print is at most 304 CSS pixels wide. Use a small set of
 *  sizes shared with the native cache, rather than one per window width. */
export function previewSide(picture: Picture): number {
  if (picture.generatedWidth !== undefined || !picture.attachment || !("tool_image" in picture.attachment)) return 520;
  return devicePixelRatio <= 1 ? 320 : devicePixelRatio <= 1.5 ? 448 : 520;
}

export class Previews {
  private readonly pending = new Map<string, Promise<string>>();
  private readonly ready = new Map<string, string>();
  private size = 0;

  get(key: string): string | undefined {
    const value = this.ready.get(key);
    if (value !== undefined) {
      this.ready.delete(key);
      this.ready.set(key, value);
    }
    return value;
  }

  existing(key: string): Promise<string> | undefined {
    const source = this.get(key);
    return source === undefined ? this.pending.get(key) : Promise.resolve(source);
  }

  make(key: string, read: () => Promise<string>): Promise<string> {
    const known = this.existing(key);
    if (known) return known;
    const request = read();
    this.pending.set(key, request);
    void request.then(
      (source) => {
        if (this.pending.get(key) !== request) return;
        this.pending.delete(key);
        // Data URLs are ASCII. Do not evict the strip to keep one giant preview.
        if (source.length > SPACE / 3) return;
        this.size += key.length + source.length;
        this.ready.set(key, source);
        for (const [old, data] of this.ready) {
          if (this.size <= SPACE && this.ready.size <= COUNT) break;
          this.ready.delete(old);
          this.size -= old.length + data.length;
        }
      },
      () => {
        if (this.pending.get(key) === request) this.pending.delete(key);
      },
    );
    return request;
  }

  clear(): void {
    this.pending.clear();
    this.ready.clear();
    this.size = 0;
  }
}

/** Measure only the rows reported by the observer, before starting any
 *  reads. Scrolling can change the order while the previous batch loads. */
export function nearFirst(pending: Set<HTMLImageElement>, pane: Element | null): HTMLImageElement[] {
  if (pending.size < 2) return [...pending];
  const bounds = pane?.getBoundingClientRect();
  const top = Math.max(0, bounds?.top ?? 0);
  const bottom = Math.min(innerHeight, bounds?.bottom ?? innerHeight);
  return [...pending].map((image) => {
    const rect = image.getBoundingClientRect();
    const visible = Math.min(rect.bottom, bottom) - Math.max(rect.top, top);
    return { image, gap: Math.max(0, -visible) };
  }).sort((a, b) => a.gap - b.gap).map(({ image }) => image);
}
