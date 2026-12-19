import type { Block, Entry } from "../../conversation/model";
import type { Brief } from "../../world/background";

export interface BriefBlock {
  kind: "brief";
  key: string;
  stamp: number;
  time: number;
  brief: Brief;
}

function instant(row: Entry): number | undefined {
  return row.kind === "heard" ? row.time ?? row.startedAt : row.startedAt ?? (row.kind === "tool" || row.kind === "prose" ? row.began : undefined);
}

export function firstTime(blocks: Block[]): number | null {
  for (const row of blocks) {
    if (row.kind === "gap" || row.kind === "brief") continue;
    if (row.kind === "activity-group") {
      for (const entry of row.members) {
        const at = instant(entry);
        if (at !== undefined && Number.isFinite(at)) return at;
      }
    } else {
      const at = row.kind === "say" ? row.time : instant(row);
      if (at != null && Number.isFinite(at)) return at;
    }
  }
  return null;
}

/** Merge by first publication. Entry.at is an event offset, never a clock.
 * A card inside a folded group separates its earlier and later steps. The
 * host transcript and its item identities are untouched. */
export function withBrief(source: Block[], cards: readonly BriefBlock[]): Block[] {
  if (!cards.length || !source.length) return source;
  let cursor = 0;
  let gap = false;
  const out: Block[] = [];
  const insert = (at: number | undefined | null, before?: () => void) => {
    if (at == null || !Number.isFinite(at)) return;
    if (gap) {
      while (cursor < cards.length && cards[cursor]!.time < at) ++cursor;
      gap = false;
    }
    if (cursor >= cards.length || cards[cursor]!.time >= at) return;
    before?.();
    while (cursor < cards.length && cards[cursor]!.time < at) out.push(cards[cursor++]!);
  };
  for (const row of source) {
    if (row.kind === "gap") {
      gap = true;
      out.push(row);
    } else if (row.kind === "activity-group" && cursor < cards.length) {
      let start = 0;
      const emit = (end: number) => {
        if (end === start) return;
        const last = end === row.members.length;
        if (!start && last) out.push(row);
        else {
          const members = row.members.slice(start, end);
          out.push({
            ...row, members, key: start ? `${row.key}:from:${members[0]!.key}` : row.key,
            stamp: members.reduce((n, item) => Math.max(n, item.stamp), 0),
            partialBefore: !start && !!row.partialBefore, partialAfter: last && !!row.partialAfter,
            going: last && !!row.going,
          });
        }
        start = end;
      };
      for (let i = 0; i < row.members.length && cursor < cards.length; ++i) {
        insert(instant(row.members[i]!), () => emit(i));
      }
      emit(row.members.length);
    } else {
      if (row.kind !== "activity-group" && row.kind !== "brief") insert(row.kind === "say" ? row.time : instant(row));
      out.push(row);
    }
  }
  if (!gap) while (cursor < cards.length) out.push(cards[cursor++]!);
  return out;
}
