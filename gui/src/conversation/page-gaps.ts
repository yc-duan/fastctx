import type { Block, Gap } from "./model";
import type { Into } from "./conversation";

/** Auto-loading and a reader's explicit request use the same cursor.
 *  A jump across many screens should never scan from the opposite end. */
export function readGap(start: number, end: number, top: number, height: number): { side: "start" | "end"; into?: Into } {
  const middle = top + height / 2;
  const side = Math.abs(end - middle) <= Math.abs(start - middle) ? "end" : "start";
  if (start >= top - height || end <= top + height * 2) return { side };
  const above = top - start;
  return { side, into: { fraction: above / (end - start), above, height: end - start } };
}

// Reserve space for rendered rows as well as both spacers. Beyond a
// browser's layout limit scrollTop can reach its end with the last row
// still outside the addressable range.
const GAP_PIXELS = 8_000_000;
const EXTRA_PAGES = 3;

/** Missing parts share one scroll range. Only estimates are compressed;
 *  rendered rows continue to use their measured pixel heights. */
export class PageGaps {
  private sizes = new Map<string, number>();
  private epoch = "";
  private requested = new Set<string>();

  measure(blocks: readonly Block[], each: number, minimum: number): void {
    this.sizes.clear();
    let total = 0;
    for (const block of blocks) {
      if (block.kind !== "gap" || !block.paged) continue;
      const estimate = (block.measured ?? 0) + (block.unmeasured ?? 0) * each;
      this.sizes.set(block.key, estimate);
      total += estimate;
    }
    const ratio = total > GAP_PIXELS ? GAP_PIXELS / total : 1;
    for (const [key, raw] of this.sizes) this.sizes.set(key, Math.max(minimum, Math.round(raw * ratio)));
  }

  height(gap: Gap, minimum: number): number {
    return this.sizes.get(gap.key) ?? minimum;
  }

  /** A page of tools can yield no messages in the chat view. Read back
   *  far enough to fill the viewport, without scanning a long run on open. */
  fill(epoch: string, key: string): boolean {
    if (this.epoch !== epoch) {
      this.epoch = epoch;
      this.requested.clear();
    }
    if (!this.requested.has(key) && this.requested.size >= EXTRA_PAGES) return false;
    this.requested.add(key);
    return true;
  }
}
