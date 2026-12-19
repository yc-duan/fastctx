// One command sent to many machines. Open a tile on that step alone.
import type { StepEnd } from "../../world/run-facts";
import { glyph } from "../glyphs";
import { escape } from "../prose";
import { handOnAtEdge } from "../../scroll-handoff";
import type { DeedWords, FanDeed } from "./types";

/** Whether a command sent elsewhere did not end well: it exited other
 *  than 0, was stopped, or did not run through. */
export function troubled(end: StepEnd | null | undefined): boolean {
  return !!end && !(end.kind === "exited" && end.code === 0);
}

export function fanCard(deed: FanDeed, words: DeedWords, inspect: (step: string) => void): HTMLElement {
  const holder = document.createElement("div");
  holder.className = "dd-card dd-fan";
  const order = [...deed.steps].sort((a, b) => Number(troubled(b.end)) - Number(troubled(a.end)));
  holder.innerHTML = `<div class="fan"><div class="fan-grid">${order
    .map((step) => {
      const state = step.ended === undefined ? " going" : troubled(step.end) ? " troubled" : "";
      const mark = step.ended === undefined ? `<span class="pulse" aria-hidden="true"></span>` : glyph("machine", 14);
      const how = step.end ? words.ended(step.end) : "";
      return `<button class="fan-tile${state}" type="button" aria-haspopup="dialog" data-fan="${escape(step.id)}" title="${escape([step.to, how].filter(Boolean).join("\n"))}">${mark}<span class="fan-name">${escape(step.to)}</span></button>`;
    })
    .join("")}</div></div>`;
  holder.addEventListener("click", (event) => {
    const tile = (event.target as HTMLElement).closest<HTMLElement>("[data-fan]");
    if (!tile) return;
    event.stopPropagation();
    inspect(tile.dataset.fan!);
  });
  handOnAtEdge(holder.querySelector<HTMLElement>(".fan-grid")!);
  return holder;
}

/** A command sent to a machine: the command, its last lines, and how it
 *  ended where it did not end well. */
export function sentHtml(command: string, tail: string | null, end: StepEnd | null, words: DeedWords): string {
  const ending = troubled(end) && end ? `<span class="dd-wrong">${escape(words.ended(end))}</span>` : "";
  return `<div class="dd-sent"><div class="dd-plain">${glyph("command", 14)}<span>${escape(command)}</span></div>${tail ? `<pre class="dd-said-text" aria-label="${escape(words.lastLines)}">${escape(tail)}</pre>` : ""}${ending}</div>`;
}
