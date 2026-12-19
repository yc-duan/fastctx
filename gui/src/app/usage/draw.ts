// Meter primitives shared by usage, network traffic and access codes.
import { bar as handBar, type BarPart } from "../../pen/bar";

/** One person's part of a ring, in their ink; a faded part is someone's
 *  other than the one looked at. */
export interface RingPart {
  share: number;
  ink: string;
  faded?: boolean;
}

/** A limit's bar (`pen/bar.ts`): a grey track filled along how much of it
 *  is used, in the pencil's ink, turning to caution near the end and past
 *  it. Given the parts of those who used it, each is its own stretch in its
 *  own colour, end to end, and what no part covers is graphite. What is no
 *  limit (`limit` false) keeps its inks to the end. It draws itself at the
 *  width it is shown at. */
export function meter(share: number | null, seed: string, parts: RingPart[] = [], limit = true): string {
  const level = share === null || !limit ? "" : share >= 1 ? " spent" : share >= 0.9 ? " high" : "";
  const laid: BarPart[] = [];
  if (share !== null && share >= 0.005) {
    const used = Math.min(1, share);
    const shown = parts.filter((part) => part.share >= 0.003);
    // Near the end, the warning says more than who used it.
    if (!shown.length || level) laid.push({ share: used, className: `ledger-arc${level}` });
    else {
      let from = 0;
      for (const part of shown) {
        const to = Math.min(used, from + part.share);
        laid.push({ share: to - from, fill: part.faded ? `color-mix(in srgb, ${part.ink} 34%, var(--bg))` : part.ink });
        from = to;
      }
      if (used - from >= 0.003) laid.push({ share: used - from, fill: "color-mix(in srgb, var(--pen-graphite) 55%, var(--bg))" });
    }
  }
  return handBar({ parts: laid, seed: `meter:${seed}` }, `ledger-meter-ink${share === null ? " unread" : ""}`);
}

/** A short bar, filled along `share` of it in one ink. */
export function bar(share: number, seed: string, ink = "var(--pen-graphite)"): string {
  return handBar({ parts: share > 0.005 ? [{ share: Math.min(1, share), fill: ink }] : [], seed: `bar:${seed}` }, "ledger-bar");
}

/** One bar of parts (`pen/bar.ts`), each in its ink and as long as its
 *  share, end to end. */
export function parts(shares: { value: number; ink: string; said: string }[], seed: string): string {
  const sum = shares.reduce((all, one) => all + one.value, 0) || 1;
  return handBar({ parts: shares.map((one) => ({ share: one.value / sum, fill: one.ink, said: one.said })), seed: `parts:${seed}`, thick: 10 }, "ledger-parts");
}
