import { after } from "../../world/again";
import type { Block } from "../../conversation/model";
import type { BriefPage, CardDelivery } from "../../world/background";
import { firstTime, withBrief, type BriefBlock } from "./place";

/** Card versions belong to the current private reader only. The live page
 * can overlap previously read pages and may contain a later drawing. */
export class CardHistory {
  private items = new Map<number, { block: BriefBlock; revision: number }>();
  private ordered: BriefBlock[] = [];
  private delivery: CardDelivery | undefined;
  private before: number | null = null;
  private reading = false;
  private generation = 0;
  private stamp = 0;
  private repaint: (() => void) | undefined;
  private cancelRetry: (() => void) | undefined;
  private failures = 0;

  clear(): boolean {
    const changed = this.items.size > 0;
    ++this.generation;
    this.delivery = this.repaint = undefined;
    this.reading = false;
    this.cancelRetry?.();
    this.cancelRetry = undefined;
    this.failures = 0;
    this.before = null;
    this.items.clear();
    this.ordered = [];
    return changed;
  }

  accept(delivery: CardDelivery | null, repaint: () => void): boolean {
    if (!delivery) return this.clear();
    const page = delivery.page;
    const replaced = !this.delivery || page.settings !== this.delivery.page.settings;
    const changed = replaced && this.clear();
    this.delivery = delivery;
    this.repaint = repaint;
    if (replaced || !this.items.size || (page.cards.length && !page.cards.some((c) => this.items.has(c.version)))) {
      this.before = page.before;
    }
    return this.merge(page) || changed || this.before !== null;
  }

  private merge(page: BriefPage): boolean {
    let changed = false;
    for (const card of page.cards) {
      const time = Date.parse(card.published);
      if (!Number.isFinite(time) || !card.brief) continue;
      const kept = this.items.get(card.version);
      const earliest = kept ? Math.min(time, kept.block.time) : time;
      if (kept && kept.block.time === earliest && (card.revision < kept.revision ||
          (card.revision === kept.revision && !!card.brief.picture === !!kept.block.brief.picture))) continue;
      const revision = kept ? Math.max(kept.revision, card.revision) : card.revision;
      const brief = kept && card.revision < kept.revision ? kept.block.brief : card.brief;
      const block: BriefBlock = { kind: "brief", key: `plan-brief:${card.version}`, stamp: ++this.stamp, brief, time: earliest };
      this.items.set(card.version, { block, revision });
      changed = true;
    }
    if (changed) {
      this.ordered = Array.from(this.items.values(), (item) => item.block).sort((a, b) => a.time - b.time || a.key.localeCompare(b.key));
    }
    return changed;
  }

  place(source: Block[]): Block[] {
    if (source.length && this.before !== null && this.delivery?.older && !this.reading && !this.cancelRetry) {
      const first = firstTime(source);
      if (first !== null && (!this.ordered.length || first <= this.ordered[0]!.time || source[0]?.kind !== "gap")) {
        void this.more(this.delivery, this.before, this.generation);
      }
    }
    return withBrief(source, this.ordered);
  }

  private async more(delivery: CardDelivery, before: number, generation: number): Promise<void> {
    this.reading = true;
    try {
      const page = await delivery.older!(before);
      if (generation !== this.generation || this.before !== before) return;
      if (page.settings !== this.delivery?.page.settings) {
        this.before = null;
        return;
      }
      this.failures = 0;
      this.before = page.before;
      this.merge(page);
    } catch {
      if (generation !== this.generation) return;
      this.cancelRetry = after(++this.failures, () => {
        this.cancelRetry = undefined;
        if (generation === this.generation) this.repaint?.();
      });
    } finally {
      if (generation === this.generation) {
        this.reading = false;
        if (!this.cancelRetry) this.repaint?.();
      }
    }
  }
}
