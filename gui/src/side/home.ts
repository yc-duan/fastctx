// The conversation's tools share one work surface. Overview and focus
// change the layout of the same pages, never their data subscriptions.
import { ActsMenu } from "../app/acts-menu";
import { inEditor } from "../world/editor";
import { arrive } from "../app/arrive";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { figures } from "../files/changed";
import { tally, type ChangedFile } from "../files/model";
import type { FilesWords } from "../files/words";
import type { PlanShape } from "../plan/shape";
import { arrangeCards } from "./arrange";
import { ONLY, onBoards } from "./board";
import { type Bounds, carryCard } from "./card-carry";
import { cardMenu } from "./card-menu";
import { rememberCards, restoreCards, type CardPlace } from "./card-place";
import { CardPointer } from "./card-pointer";
import { CardSizes } from "./card-sizes";
import { stateWord, workedNow } from "./goal-bar";
import { OverviewCard } from "./overview-card";
import type { SidePage } from "./pane";
import type { RecordIssue } from "./record-watch";
import { cardFolded, cardHidden, cardNames, cardOrder, foldCard, onCardsChosen, type Card } from "./shown";
import { CardSwitcher, type View } from "./switcher";
import type { CollabNode, GoalShown } from "./types";
import type { SideWords } from "./words";
import "./overview.css";

export interface HomeSeams {
  away(card: Card): boolean;
  front(card: Card): void;
  back(card: Card): void;
  pull?: ((card: Card, from: Bounds) => void) | undefined;
}

const counts = () => ({ total: 0, working: 0, waiting: 0, queued: 0 });

export class SideHome implements SidePage {
  readonly element = document.createElement("section");
  private readonly stack = document.createElement("div");
  private readonly none = document.createElement("div");
  private readonly objective = document.createElement("button");
  private readonly cards = new Map<Card, OverviewCard>();
  private readonly pointer = new CardPointer(() => this.arrange());
  private readonly sizes: CardSizes | null = null;
  private readonly switcher: CardSwitcher | null = null;
  private readonly stops: (() => void)[] = [];
  private menu: ActsMenu | null = null;
  private goals = false;
  private current: View = ONLY ?? "home";
  private overviewPlace: CardPlace | null = null;
  private returnTo: HTMLElement | null = null;
  private bookmark: [HTMLElement, number][] = [];

  constructor(
    private readonly words: SideWords,
    private readonly seams: HomeSeams,
    private readonly pages: Partial<Record<Card, SidePage>>,
    private readonly fileWords: FilesWords | null,
  ) {
    this.element.className = "sh-page";
    this.stack.className = "sh-stack";
    const names = cardNames(words);
    for (const id of cardOrder()) {
      if (ONLY && ONLY !== id) continue;
      const page = pages[id];
      if (!page) continue;
      const card = new OverviewCard(id, names[id], words, id === "goal" ? undefined : page.element,
        !!ONLY, !ONLY && id !== "goal" && !!seams.pull);
      this.cards.set(id, card);
      this.stack.append(card.element);
      if (id === "goal") {
        this.objective.className = "sh-open";
        this.objective.type = "button";
        this.objective.onclick = () => this.focus("goal");
        page.element.hidden = true;
        card.body.append(page.element);
        card.content.append(this.objective);
      }
      if (!ONLY) this.wire(card);
    }
    this.none.className = "sh-none";
    this.none.innerHTML = `<p></p>${ONLY ? "" : `<button class="text-button" type="button">${glyph("tune", 16)}${escape(words.home.layout)}</button>`}`;
    this.none.querySelector("button")?.addEventListener("click", () => arrangeCards(words));
    this.stack.append(this.none);
    if (!ONLY) {
      this.switcher = new CardSwitcher(words, (id) => this.focus(id));
      this.element.append(this.switcher.element);
      this.sizes = new CardSizes(this.stack, this.cards, this.pointer, (id) => arrangeCards(this.words, id));
      this.element.addEventListener("contextmenu", (event) => this.options(event));
      this.stops.push(onCardsChosen((change, id) => {
        if (change === "size") this.sizes?.refresh();
        else {
          if (change === "show" && id === this.current && cardHidden(id)) this.back();
          this.arrange();
        }
      }));
      this.stops.push(onBoards(() => this.arrange()));
    }
    this.element.append(this.stack);
    this.arrange();
  }

  private wire(card: OverviewCard): void {
    const { id, head, top } = card;
    head.onclick = () => {
      if (card.away) this.seams.front(id);
      else if (this.current !== "home") this.back();
      else foldCard(id, !cardFolded(id));
    };
    top.addEventListener("pointerdown", (event) => {
      if (this.current !== "home" || !(event.target as Element).closest(".sh-head")) return;
      carryCard(event, this.pointer, this.stack, card, card.away || id === "goal" ? undefined : this.seams.pull);
    });
    card.zoom?.addEventListener("click", () => this.focus(id));
    top.querySelector(".sh-pull")?.addEventListener("click", () => this.seams.pull?.(id, card.element.getBoundingClientRect()));
    top.querySelector(".sh-back")?.addEventListener("click", () => this.seams.back(id));
  }

  private options(event: MouseEvent): void {
    const target = event.target as HTMLElement;
    if (target.closest(".sh-grip")) {
      event.preventDefault();
      return;
    }
    if (event.defaultPrevented || getSelection()?.toString() || target.closest("a, input, textarea, [contenteditable]")) return;
    event.preventDefault();
    const section = target.closest<HTMLElement>(".sh-card");
    const id = section?.dataset.of as Card | undefined;
    const pull = this.seams.pull;
    const canPull = id && id !== "goal" && section && pull && !section.classList.contains("sh-away") && (inEditor() || !this.element.closest(".sp-over"));
    this.menu ??= new ActsMenu();
    cardMenu(this.menu, [event.clientX, event.clientY], this.words, {
      card: id, pull: canPull ? () => pull(id, section.getBoundingClientRect()) : undefined,
    });
  }

  inactive(): void { this.pointer.cancel(); }

  dispose(): void {
    this.inactive();
    this.menu?.close();
    this.sizes?.dispose();
    for (const stop of this.stops.splice(0)) stop();
  }

  shown(): void {
    if (this.current !== "home") this.pages[this.current]?.shown?.();
    else this.sizes?.refresh();
  }

  back(): boolean {
    if (this.current === "home" || ONLY) return false;
    this.focus("home");
    return true;
  }

  // The full-height page can temporarily have less scroll range than
  // its card. Keep the overview's reading positions out of that clamp.
  focus(id: View): void {
    if (ONLY || this.current === id) return;
    if (id !== "home") {
      const card = this.cards.get(id);
      if (!card || !this.accessible(card)) return;
      if (this.seams.away(id)) return this.seams.front(id);
    }
    this.pointer.cancel();
    const active = this.element.contains(document.activeElement);
    const previous = this.current;
    if (this.current === "home") {
      this.overviewPlace = rememberCards(this.stack);
      this.returnTo = document.activeElement instanceof HTMLElement && this.stack.contains(document.activeElement) ? document.activeElement : null;
      this.bookmark = [...this.stack.querySelectorAll<HTMLElement>(".pb-page,.sh-goal,.roster-scroll,.sf-changes,.sf-folders")]
        .filter((el) => el.clientHeight > 0)
        .map((el) => [el, el.scrollTop]);
    }
    this.sizes?.clear();
    this.current = id;
    this.arrange();
    if (id === "home") {
      const saved = this.bookmark;
      this.bookmark = [];
      queueMicrotask(() => {
        if (this.current !== "home") return;
        restoreCards(this.stack, this.overviewPlace);
        this.overviewPlace = null;
        for (const [el, pos] of saved) if (el.clientHeight) el.scrollTop = pos;
      });
      if (active) {
        if (this.returnTo?.offsetHeight) this.returnTo.focus({ preventScroll: true });
        else this.switcher?.focus(id);
      }
      this.returnTo = null;
    } else {
      this.stack.scrollTop = 0;
      this.pages[id]?.shown?.();
      this.switcher?.focus(id);
    }
    const order: View[] = ["home", ...cardOrder()];
    arrive(this.stack, order.indexOf(id) < order.indexOf(previous) ? "left" : "right");
  }

  private accessible(card: OverviewCard): boolean {
    if (card.id === "goal") return this.goals;
    return card.id === "files" || card.present || this.seams.away(card.id);
  }

  private arrange(): void {
    // Keep the slots under the user's hand until release. Their content
    // can still update, including clearing a page when access is revoked.
    if (this.pointer.held) return;
    const single = this.current !== "home";
    if (!single) this.sizes?.before();
    const links: Card[] = [];
    let count = 0;
    let place = 0;
    let hidden = false;
    for (const id of cardOrder()) {
      const card = this.cards.get(id);
      if (!card) continue;
      const here = this.stack.children[place++];
      if (here !== card.element) this.stack.insertBefore(card.element, here ?? null);
      const away = !ONLY && this.seams.away(id);
      const eligible = this.accessible(card);
      if (single && this.current === id && !ONLY && (!eligible || away)) {
        this.back();
        return;
      }
      const hide = !ONLY && cardHidden(id);
      if (hide && (card.present || away)) hidden = true;
      if (eligible && (!hide || id === this.current)) links.push(id);
      const show = single ? id === this.current : !hide && (card.present || away);
      if (card.element.hidden === show) card.element.hidden = !show;
      if (show || card.away !== away) card.place(away, single, !!ONLY);
      if (!show) continue;
      count++;
      if (id === "goal") {
        card.content.hidden = single;
        this.pages.goal!.element.hidden = !single;
      }
    }
    this.stack.classList.toggle("sh-focused", single);
    this.stack.classList.toggle("sh-board", !!ONLY);
    this.none.hidden = count > 0;
    if (!count) this.none.querySelector("p")!.textContent = hidden ? this.words.home.hidden : this.words.home.none;
    this.switcher?.show(links, this.current);
    if (!single) this.sizes?.refresh();
  }

  issue(kind: "plan" | "goal", issue: RecordIssue | null): void {
    this.cards.get(kind)?.problem(issue);
    this.arrange();
  }

  allowGoal(enabled: boolean): void {
    this.goals = enabled;
    this.arrange();
  }

  goal(goal: GoalShown | null): void {
    const card = this.cards.get("goal");
    if (!card) return;
    const present = card.present;
    const { goal: words } = this.words;
    const state = goal ? `${stateWord(goal, words)}　${words.worked(workedNow(goal, Date.now()))}` : "";
    if (this.objective.textContent !== (goal?.objective ?? "")) this.objective.textContent = goal?.objective ?? "";
    this.objective.hidden = !goal;
    card.update(!!goal, escape(state), goal?.status === "blocked");
    if (present !== card.present) this.arrange();
  }

  plan(source: string | null, shape: PlanShape | null): void {
    const card = this.cards.get("plan");
    if (!card) return;
    const here = shape?.stops.findIndex((stop) => stop.where === "here") ?? -1;
    const walked = shape?.stops.filter((stop) => stop.where === "walked").length ?? 0;
    let count = "";
    if (shape && (here >= 0 || walked)) count = this.words.planCount(here >= 0 ? here + 1 : walked, shape.stops.length);
    else if (shape?.checks.length) count = this.words.planCount(shape.checks.filter((check) => check.done).length, shape.checks.length);
    const asks = shape?.asks.length ? this.words.collab.states.waiting : "";
    card.update(!!source?.trim(), escape(count) + (asks ? `<span class="sh-waits">${escape(asks)}</span>` : ""));
    this.arrange();
  }

  files(files: ChangedFile[]): void {
    const card = this.cards.get("files");
    if (!card || !this.fileWords) return;
    const sum = tally(files);
    card.update(files.length > 0, figures(sum.added, sum.removed) || escape(this.fileWords.files(sum.files)));
    this.arrange();
  }

  team(nodes: CollabNode[]): void {
    const groups = { colleagues: counts(), agents: counts() };
    for (const node of nodes) {
      const group = node.kind === "subagent" ? groups.agents : groups.colleagues;
      group.total++;
      if (node.state === "working") group.working++;
      if (node.state === "waiting") group.waiting++;
      if (node.state === "queued") group.queued++;
    }
    const { collab } = this.words;
    for (const id of ["colleagues", "agents"] as const) {
      const { total, working, waiting, queued } = groups[id];
      const state = [String(total), waiting ? `${waiting} ${collab.team.states.waiting}` : "",
        working ? collab.atWork(working) : "", queued ? `${queued} ${collab.team.states.queued}` : ""];
      this.cards.get(id)?.update(!!total, escape(state.filter(Boolean).join("　")), !!waiting);
    }
    this.arrange();
  }
}
