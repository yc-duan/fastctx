// The goal's page in the panel beside a conversation (`world-goal.md`,
// 界面上), set in one voice like the plan: how it stands, drawn as a mark
// and said in a word, with how long it has been worked at or why it waits;
// the user's words in a field that is edited where it stands, saved as the
// goal's next version; the agent's account of it done or blocked; and what
// the goal's review last made of a stop; and the goals it had before.
// With no goal, or one done, the same field sets a new one, standing or
// not.

import { escape, render } from "../conversation/prose";
import { GoalEditor } from "./goal-editor";
import { stateWord, workedNow } from "./goal-bar";
import { drawPast, pastHtml } from "./goal-past";
import { goalMark } from "./marks";
import type { SidePage } from "./pane";
import type { CollabNode, GoalShown, PastGoal } from "./types";
import type { GoalWords } from "./words";

export interface GoalPageActs {
  /** Submit the draft against the latest version shown. */
  save(objective: string, seen: number | undefined, standing: boolean): Promise<boolean>;
  pause(): void;
  resume(): void;
  clear(): void;
  /** The conversation's earlier goals. */
  past(): Promise<PastGoal[]>;
  /** A colleague, opened beside the conversation. */
  open(node: CollabNode): void;
}

export class GoalPage implements SidePage {
  readonly element: HTMLElement;
  private goal: GoalShown | null = null;
  private readonly editor: GoalEditor;
  private historyRequest = 0;
  private revoked = false;
  private past: PastGoal[] = [];
  private team: CollabNode[] = [];
  private readonly expanded = new Set<string>();
  private pendingTeam: CollabNode[] | null = null;
  private updatePast = false;
  /** The goal the earlier ones were last asked after, to ask again once
   *  it is replaced or cleared. */
  private pastAfter: string | null | undefined;

  constructor(
    private readonly words: GoalWords,
    private readonly acts: GoalPageActs,
  ) {
    this.element = document.createElement("section");
    this.element.className = "gp-page scroller";
    this.editor = new GoalEditor(words, (text, seen, standing) => this.acts.save(text, seen, standing));
    this.element.innerHTML = '<div class="gp-state" hidden></div><div class="gp-details"></div><div class="gp-past-slot"></div>';
    this.element.querySelector(".gp-state")!.after(this.editor.element);
    this.element.addEventListener("click", (event) => {
      const act = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-act]")?.dataset.act;
      if (act === "pause") this.acts.pause();
      else if (act === "resume") this.acts.resume();
      else if (act === "clear") this.acts.clear();
      const target = event.target as HTMLElement;
      const opened = target.closest<HTMLButtonElement>("button.gh-goal");
      if (opened) {
        const said = opened.nextElementSibling as HTMLElement | null;
        const id = opened.dataset.earlier!;
        const open = !this.expanded.has(id);
        if (open) this.expanded.add(id);
        else this.expanded.delete(id);
        opened.setAttribute("aria-expanded", String(open));
        if (said) {
          if (open && !said.hasChildNodes()) said.innerHTML = render(this.past.find((goal) => goal.id === id)?.statement ?? "");
          said.hidden = !open;
        }
        this.drawInk();
      }
      const branch = target.closest<HTMLElement>(".gh-branch")?.dataset;
      const node = branch && this.team.find((one) => one.id === branch.node && (one.machine ?? "") === branch.home);
      if (node) this.acts.open(node);
    });
    new ResizeObserver(() => {
      this.editor.fit();
      this.drawInk();
    }).observe(this.element);
  }

  show(goal: GoalShown | null, revoked = false): void {
    this.revoked = revoked;
    this.goal = goal;
    if (revoked) {
      this.historyRequest++;
      this.past = [];
      this.pastAfter = undefined;
      this.expanded.clear();
      this.team = [];
      this.pendingTeam = null;
      this.updatePast = false;
      this.element.querySelector(".gp-past-slot")!.replaceChildren();
    } else if (this.visible()) this.askPast();
    this.editor.show(goal, revoked);
    this.draw();
  }

  shown(): void {
    if (!this.visible()) return;
    this.editor.fit();
    this.drawMark();
    this.tick();
    this.askPast();
    this.drawPast();
  }

  tick(): void {
    if (this.goal?.status !== "active" || !this.visible()) return;
    const when = this.element.querySelector(".gp-when");
    if (when) when.textContent = this.words.worked(workedNow(this.goal, Date.now()));
  }

  private visible(): boolean {
    return this.element.isConnected && !this.element.closest("[hidden]");
  }

  // A very large team must not create a second, invisible list on a
  // page the user has never visited.
  showTeam(nodes: CollabNode[]): void {
    if (this.revoked) return;
    this.pendingTeam = nodes;
    if (this.visible()) this.drawPast();
  }

  private askPast(): void {
    if (this.revoked || (this.goal?.id ?? null) === this.pastAfter) return;
    const request = ++this.historyRequest;
    const after = this.goal?.id ?? null;
    this.pastAfter = after;
    this.acts.past().then(
      (past) => {
        if (request !== this.historyRequest) return;
        this.past = past.filter((one) => one.id !== after);
        this.updatePast = true;
        if (this.visible()) this.drawPast();
      },
      (error: unknown) => {
        if (request !== this.historyRequest) return;
        this.pastAfter = undefined;
        console.error("the earlier goals could not be read", error);
      },
    );
  }

  /** The earlier goals, in their place at the foot of the page. */
  private drawPast(): void {
    if (this.revoked) return;
    if (this.pendingTeam) {
      const team = this.pendingTeam.filter((node) => node.kind === "colleague" && node.branchOf);
      this.pendingTeam = null;
      this.updatePast ||= team.length !== this.team.length || team.some((node, index) => {
        const old = this.team[index]!;
        return old.id !== node.id || old.machine !== node.machine || old.task !== node.task ||
          old.name !== node.name || old.goal !== node.goal || old.branchOf !== node.branchOf;
      });
      this.team = team;
    }
    if (!this.updatePast) return;
    this.updatePast = false;
    const slot = this.element.querySelector<HTMLElement>(".gp-past-slot")!;
    slot.innerHTML = pastHtml(this.past, this.team, this.words, Date.now(), this.expanded);
    requestAnimationFrame(() => this.drawInk());
  }

  private drawInk(): void {
    const slot = this.element.querySelector<HTMLElement>(".gp-past-slot");
    if (slot?.firstElementChild) drawPast(slot);
  }

  private draw(): void {
    const goal = this.goal;
    const words = this.words;
    const statement =
      goal?.statement && (goal.status === "complete" || goal.status === "blocked")
        ? `<section class="gp-part"><h2 class="gp-label">${escape(goal.status === "complete" ? words.done : words.blocked)}</h2><div class="prose gp-statement">${render(goal.statement)}</div></section>`
        : "";
    const review = goal?.review ? this.review(goal.review) : "";
    this.element.querySelector(".gp-details")!.innerHTML = statement + review;
    this.drawState();
  }

  /** The line of how it stands, with its acts. */
  private drawState(): void {
    const line = this.element.querySelector<HTMLElement>(".gp-state");
    const goal = this.goal;
    if (!line) return;
    line.hidden = !goal;
    if (!goal) {
      line.replaceChildren();
      return;
    }
    const words = this.words;
    const now = Date.now();
    const when =
      goal.status === "paused" && goal.paused
        ? words.paused(goal.paused.by, goal.paused.until === null ? null : words.at(goal.paused.until, now))
        : words.worked(workedNow(goal, now));
    // A goal done goes on where the user finds it not done.
    const turn = goal.status === "active" ? this.act("pause", words.pause) : this.act("resume", words.resume);
    const reason = goal.paused?.by === "unwoken" ? words.unwokenWhy : goal.paused?.reason;
    const why = goal.status === "paused" && reason ? ` title="${escape(reason)}"` : "";
    line.dataset.status = goal.status;
    line.innerHTML = `<span class="gp-mark" aria-hidden="true"></span><span class="gp-word">${escape(stateWord(goal, words))}</span><span class="gp-when"${why}>${escape(when)}</span><span class="gp-acts">${turn}${this.act("clear", words.clear)}</span>`;
    this.drawMark();
  }

  /** How it stands, as a hand would mark it: a drop of ink that breathes
   *  while it is worked at, two strokes while it waits, a bar where it is
   *  stopped, a tick in clay once it is done. */
  private drawMark(): void {
    const mark = this.element.querySelector<HTMLElement>(".gp-mark");
    const goal = this.goal;
    if (!mark || !goal) return;
    mark.innerHTML = goalMark(goal.status, `goal-${goal.version}-${goal.status}`);
  }

  private review(look: NonNullable<GoalShown["review"]>): string {
    const words = this.words;
    const at = words.reviewedAt(words.at(look.at, Date.now()));
    const said = look.sound
      ? look.reason
        ? `<p>${escape(look.reason)}</p>`
        : ""
      : `<dl class="gp-said">${[
          [words.looked, look.looked],
          [words.saw, look.saw],
          [words.thinks, look.thinks],
        ]
          .filter(([, text]) => text)
          .map(([label, text]) => `<dt>${escape(label!)}</dt><dd>${escape(text!)}</dd>`)
          .join("")}</dl>`;
    return `<section class="gp-part"><h2 class="gp-label">${escape(words.review)}<span class="gp-label-when">${escape(at)}</span></h2>${said}</section>`;
  }

  private act(name: string, label: string): string {
    return `<button class="gp-act" type="button" data-act="${name}">${escape(label)}</button>`;
  }
}
