// A card owns its shell for the life of the conversation. Counts, placement
// and folding never re-create its editor, search field or scrolling page.
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { Sketch } from "../pen/sketch";
import { handOnAtEdge } from "../scroll-handoff";
import { cardFolded, type Card } from "./shown";
import type { RecordIssue } from "./record-watch";
import type { SideWords } from "./words";

let nextId = 0;
const gripInk = new Sketch("side-card-grip")
  .rule([1, 2], [37, 2], 1.4, "current")
  .rule([6, 6], [32, 6], 1.3, "current")
  .svg(38, 8, "sh-ink");

export class OverviewCard {
  readonly element = document.createElement("section");
  readonly top: HTMLElement;
  readonly body: HTMLElement;
  readonly grip: HTMLElement | null;
  readonly issue: HTMLElement;
  readonly content = document.createElement("div");
  readonly fold: HTMLElement;
  readonly head: HTMLButtonElement;
  readonly zoom: HTMLButtonElement | null;
  private readonly state: HTMLElement;
  private readonly pull: HTMLButtonElement | null;
  private readonly back: HTMLButtonElement | null;
  private status = "";
  private sync: RecordIssue | null = null;
  available = false;
  away = false;

  constructor(
    readonly id: Card,
    readonly name: string,
    private readonly words: SideWords,
    page: HTMLElement | undefined,
    board: boolean,
    detachable: boolean,
  ) {
    const root = this.element;
    const control = `sh-section-${++nextId}`;
    root.className = "sh-card";
    root.dataset.of = id;
    const mark = (kind: string, title: string, picture: string) =>
      `<button class="icon-button sh-mark sh-${kind}" type="button" title="${escape(title)}" aria-label="${escape(title)}">${picture}</button>`;
    root.innerHTML = `<div class="sh-top">
      <button class="sh-head" type="button" aria-controls="${control}" data-card="${id}">
        <span class="sh-turn">${glyph("chevron", 16)}</span>
        <span class="sh-name">${escape(name)}</span><span class="sh-state"></span>
      </button>
      ${!board ? mark("zoom", words.home.focus(name), glyph("expand", 16)) : ""}
      ${detachable ? mark("pull", words.board.out, glyph("dock-out", 16)) + mark("back", words.board.back, glyph("dock-right", 16)) : ""}
    </div>
    <div class="sh-fold open" id="${control}"><div class="sh-fold-inner">
      <div class="sh-body"><div class="sh-sync" hidden></div></div>
      ${board ? "" : `<div class="sh-edge"><div class="sh-grip no-pull" tabindex="0" role="separator" aria-orientation="horizontal"
        aria-controls="${control}" aria-label="${escape(words.home.height(name))}" title="${escape(words.home.resize(name))}">
        <span class="sh-measure" aria-hidden="true"></span>${gripInk}</div></div>`}
    </div></div>`;
    this.top = root.querySelector(".sh-top")!;
    this.head = root.querySelector(".sh-head")!;
    this.state = root.querySelector(".sh-state")!;
    this.zoom = root.querySelector(".sh-zoom");
    this.pull = root.querySelector(".sh-pull");
    this.back = root.querySelector(".sh-back");
    this.fold = root.querySelector(".sh-fold")!;
    this.body = root.querySelector(".sh-body")!;
    this.grip = root.querySelector(".sh-grip");
    this.issue = root.querySelector(".sh-sync")!;
    this.content.className = id === "plan" ? "sh-plan" : id === "goal" ? "sh-goal" : "sh-frame";
    if (page) this.content.append(page);
    this.body.append(this.content);
    for (const scroll of this.body.querySelectorAll<HTMLElement>(".sh-goal, .pb-page, .roster-scroll, .sf-changes, .sf-folders")) {
      handOnAtEdge(scroll);
    }
    if (board) {
      this.head.disabled = true;
      this.head.removeAttribute("aria-controls");
    }
  }

  update(available: boolean, status: string, waiting = false): void {
    this.available = available;
    if (status !== this.status) {
      this.status = status;
      if (!this.away) this.state.innerHTML = status;
    }
    this.state.classList.toggle("waiting", waiting);
    this.state.title = this.state.textContent ?? "";
  }

  problem(issue: RecordIssue | null): void {
    this.sync = issue;
    this.issue.hidden = !issue;
    if (!issue) {
      this.issue.replaceChildren();
      return;
    }
    if (!this.issue.firstChild) {
      this.issue.innerHTML = `<details><summary>${escape(this.words.syncFailed)}</summary><p></p></details>
        <button class="text-button" type="button">${escape(this.words.retry)}</button>`;
      this.issue.querySelector("button")!.onclick = () => this.sync?.retry();
    }
    this.issue.querySelector("p")!.textContent = issue.detail;
  }

  get present(): boolean { return this.available || !!this.sync; }

  place(away: boolean, single: boolean, board: boolean): void {
    if (away !== this.away) {
      this.away = away;
      this.element.classList.toggle("sh-away", away);
      this.state.innerHTML = away ? escape(this.words.home.away) : this.status;
      if (this.pull) this.pull.hidden = away;
      this.fold.hidden = away;
    }
    if (this.back) this.back.hidden = !away;
    if (this.zoom) this.zoom.hidden = away || single;
    if (board) return;
    const shut = !single && cardFolded(this.id);
    this.element.classList.toggle("shut", shut);
    this.fold.classList.toggle("open", !shut);
    this.fold.inert = shut || away;
    if (away || single) this.head.removeAttribute("aria-expanded");
    else this.head.setAttribute("aria-expanded", String(!shut));
    this.head.title = away ? this.words.board.front : single ? this.words.home.overview : "";
  }
}
