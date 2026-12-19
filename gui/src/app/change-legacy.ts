// The file-by-file preview used by earlier nodes. The surrounding sheet
// and its checks and receipts are shared with the current preview.
import { Sketch } from "../pen/sketch";
import { counts, parse } from "../conversation/diff";
import { diffPaint, memoryDiff } from "../conversation/diff-lines";
import { glyph } from "../conversation/glyphs";
import { LongText } from "../conversation/long-text";
import { escape } from "../conversation/prose";
import { AnchorLayout } from "../longview";
import type { ChangePreview } from "../world/logins";
import type { AgentChangeTarget, AgentChangeWords } from "./agent-change";
import { previewDiff, shortPath } from "./change-diff";
import { workbenchShown } from "./workbench-shown";

export class EarlierPreview {
  private readonly open = new Set<number>();

  constructor(private readonly preview: ChangePreview, private readonly words: AgentChangeWords) {}

  toggle(body: HTMLElement, index: number): void {
    if (this.open.has(index)) this.open.delete(index);
    else this.open.add(index);
    this.drawDetails(body);
  }

  contents(target: AgentChangeTarget, name: string): string {
    const { words, preview } = this;
    const tags = (names: string[]) => names.map((name) => `<span class="agent-change-tag">${escape(name)}</span>`).join("");
    const row = (name: string, what: string, inside: string) => `<div title="${escape(what)}"><dt>${escape(name)}</dt><dd>${inside}</dd></div>`;
    const rows = target.into
      ? [
          row(words.putIn, words.putInWhat, tags(words.putInTags)),
          row(words.turnOff, words.turnOffWhat(target.agent), tags(words.turnOffTags(target.agent))),
          row(words.leave, words.leaveWhat, tags(words.leaveTags)),
          ...(target.programs.length
            ? [
                row(
                  words.programs,
                  words.programsWhat,
                  target.programs
                    .map((program) => `<span class="agent-change-tag" title="${escape(program.detail)}">${glyph(program.within ? "desktop" : "terminal", 14)}${escape(program.name)}</span>`)
                    .join(""),
                ),
              ]
            : []),
        ]
      : [row(words.restore, words.restoreWhat, `<span class="agent-change-said">${escape(words.restoreWhat)}</span>`), row(words.kept, words.keepsWhat, `<span class="agent-change-said">${escape(words.keepsWhat)}</span>`)];
    const lines = [
      ...(target.takeBack ? [words.takeBack] : []),
      words.openSessions(target.agent, name, target.into),
      // Only the workbench opens Claude conversations of its own.
      ...(target.into && target.agent === "claude" && workbenchShown.on.peek() ? [words.permission] : []),
      ...(target.here ? [] : [words.elsewhere(target.machine)]),
    ];
    const head = `${handsDrawing(target.into)}
      <dl class="agent-change-rows">${rows.join("")}</dl>
      <ul class="agent-change-lines">${lines.map((line) => `<li>${escape(line)}</li>`).join("")}</ul>`;
    const limit = target.into && preview.output_limit;
    return `${head}
      ${limit ? `<label class="agent-change-raise"><input type="checkbox" data-raise><span>${escape(words.raise(limit))}</span></label>` : ""}
      <details class="agent-change-details"><summary>${escape(words.details)}</summary>${this.details(preview)}</details>`;
  }

  /** The files that would change, a line each: its short path and the
   *  lines added and removed; an opened one shows the change. */
  private details(preview: ChangePreview): string {
    const { words } = this;
    const open = this.open;
    const files = preview.files
      .map((file, index) => {
        const { added, removed } = counts(previewDiff(file, words.withheld).join("\n"));
        const mark = file.how === "created" ? "plus" : file.how === "removed" ? "minus" : "edit";
        const said = file.how === "created" ? words.created : file.how === "removed" ? words.removed : words.changed;
        return `<li class="agent-change-file${open.has(index) ? " open" : ""}" data-file="${index}">
          <button class="agent-change-file-line" type="button" data-change="file" aria-expanded="${open.has(index)}" title="${escape(said)}\n${escape(file.path)}">
            <span class="agent-change-file-mark">${glyph(mark, 14)}</span><span class="agent-change-path">${escape(shortPath(file.path))}</span>
            <span class="row-stats"><span class="add">+${added}</span><span class="del">−${removed}</span></span><span class="agent-change-chevron">${glyph("chevron", 14)}</span>
          </button>
          <div class="agent-change-diff"></div>
        </li>`;
      })
      .join("");
    const commands = (preview.commands ?? []).map((command) => `<li class="agent-change-command"><span class="agent-change-file-mark">${glyph("terminal", 14)}</span><code>${escape(command)}</code></li>`).join("");
    return `<ul class="agent-change-files">${files}${commands}</ul>`;
  }

  /** The change of each opened file, as a conversation shows a change; it
   *  scrolls with the details, in their own place on the card. */
  drawDetails(body: HTMLElement): void {
    const scroller = body.querySelector<HTMLElement>(".agent-change-details");
    const list = scroller?.querySelector<HTMLElement>(".agent-change-files");
    if (!scroller || !list) return;
    const layout = new AnchorLayout(body.querySelector<HTMLElement>(".dc-scroll") ?? scroller);
    const { words } = this;
    this.preview.files.forEach((file, index) => {
      const item = list.querySelector<HTMLElement>(`[data-file="${index}"]`);
      if (!item) return;
      const opened = this.open.has(index);
      item.classList.toggle("open", opened);
      item.querySelector(".agent-change-file-line")?.setAttribute("aria-expanded", String(opened));
      const holder = item.querySelector<HTMLElement>(".agent-change-diff")!;
      if (!opened) {
        holder.replaceChildren();
        return;
      }
      if (holder.childElementCount) return;
      const rows = parse(previewDiff(file, words.withheld).join("\n"));
      const lines = memoryDiff(rows);
      holder.append(new LongText({ ...lines, paint: diffPaint(file.path, words.lines.unchanged, false), kind: "diff" }, shortPath(file.path), layout, words.lines).element);
    });
  }

}

/** The agent's own hands, struck through, and the World's run beside them:
 *  drawn one way to connect, the other to remove. The interface's marks are
 *  drawn as the interface draws them; the strike, the way across and the
 *  ring round the World's are the pen's. */
function handsDrawing(into: boolean): string {
  const sheet = new Sketch(into ? "change-into" : "change-out").ring([125, 37], 22, 1.6, "clay");
  if (into)
    sheet.stroke(
      [
        [8, 70],
        [22, 52],
        [36, 30],
        [48, 8],
      ],
      2.2,
      "clay",
      0.1,
    );
  const [from, to] = into ? [58, 102] : [102, 58];
  const head = into ? -7 : 7;
  sheet
    .stroke(
      [
        [from, 38],
        [(from + to) / 2, 32.5],
        [to, 37],
      ],
      1.6,
      "graphite",
      0.08,
    )
    .stroke(
      [
        [to + head, 31],
        [to, 37],
        [to + head, 42],
      ],
      1.6,
      "graphite",
      0.2,
    );
  const own = `<g class="ach-own"><g transform="translate(14 14)">${glyph("terminal", 20)}</g><g transform="translate(14 40)">${glyph("image", 20)}</g></g>`;
  const run = `<g class="ach-run" transform="translate(112 24)">${glyph("terminal", 26)}</g>`;
  return sheet.svg(150, 76, "agent-change-drawing").replace("</svg>", `${own}${run}</svg>`);
}
