// Pinned rows use the normal links, menus and status marks. They never
// subscribe to another conversation or load its history.
import type { ResidentNow } from "../world/world";
import type { WorldNow } from "../world/bridge";
import type { TalkPins } from "./talk-pins";
import { families, key } from "./talk-families";
import { addressOf } from "./store";
import type { Place } from "./places";
import type { TalkMenuWords } from "./talk-menu-words";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import "./sidebar-pins.css";

const PAGE = 6;

/** Lift a requester together with its folder. If a child has a pin of
 *  its own it gets one independent row, not two identical links. */
export function splitPins(world: WorldNow | null, rows: ResidentNow[], pins: TalkPins) {
  const chosen = rows.filter((r) => pins.has(r)).sort((a, b) => pins.rank(a) - pins.rank(b));
  if (!chosen.length) return { pinned: [], ordinary: rows };
  const moved = new Set(chosen);
  const { byAddress } = families(world, rows);
  const pinned = chosen.map((row) => {
    const group = [row];
    for (const { row: member } of byAddress.get(key(addressOf(row)))?.children ?? []) {
      if (moved.has(member)) continue;
      moved.add(member);
      group.push(member);
    }
    return group;
  });
  return { pinned, ordinary: rows.filter((row) => !moved.has(row)) };
}

export class PinnedShelf {
  private page = 0;
  private selected = "";
  private first: string | undefined;

  press(target: HTMLElement): boolean {
    const step = target.closest<HTMLButtonElement>("button[data-pins-page]");
    if (!step || step.disabled) return false;
    this.page += Number(step.dataset.pinsPage);
    return true;
  }

  show(rows: ResidentNow[][], place: Place, words: TalkMenuWords, draw: (group: ResidentNow[]) => string): string {
    const next = place.kind === "talk" ? JSON.stringify(place.address) : "";
    const first = rows[0]?.[0]?.about.id;
    if (this.first !== first) this.page = 0;
    if (next !== this.selected && place.kind === "talk") {
      const index = rows.findIndex((group) => group.some((r) => r.about.id === place.address.resident && r.about.machine === place.address.machine));
      if (index >= 0) this.page = Math.floor(index / PAGE);
    }
    this.first = first;
    this.selected = next;
    if (!rows.length) return "";
    const pages = Math.ceil(rows.length / PAGE);
    this.page = Math.max(0, Math.min(pages - 1, this.page));
    const start = this.page * PAGE;
    const more = pages > 1 ? `<span class="pins-page">
      <button type="button" data-pins-page="-1" aria-label="${escape(words.earlierPins)}"${start ? "" : " disabled"}>${glyph("back", 16)}</button>
      <span aria-live="polite">${this.page + 1} / ${pages}</span>
      <button type="button" data-pins-page="1" aria-label="${escape(words.morePins)}"${this.page + 1 === pages ? " disabled" : ""}>${glyph("back", 16)}</button>
    </span>` : "";
    return `<section class="sidebar-group side-pins" data-key="pinned-talks">
      <h2 class="side-group-title">${glyph("pin", 16)}${escape(words.pinned)}${more}</h2>
      <ul class="talks">${rows.slice(start, start + PAGE).map(draw).join("")}</ul></section>`;
  }
}
