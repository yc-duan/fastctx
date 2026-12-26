// Each helper opens where it works: a colleague in its own conversation,
// a native agent at the call that sent it. Filtering never changes the
// surrounding conversation, including when this card is in its own window.
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { Roster } from "../teams/roster";
import type { TeamState } from "../teams/model";
import type { SidePage } from "./pane";
import type { CollabNode, NodeState } from "./types";
import type { CollabWords, GoalWords } from "./words";

export const going = (state: NodeState) => state === "working" || state === "waiting";

function stateOf(node: CollabNode): TeamState {
  if (node.state === "waiting" || node.state === "working" || node.state === "queued") return node.state;
  if (node.state === "unknown") return "offline";
  if (node.state === "failed" || node.state === "stopped" || node.goal === "blocked") return "issue";
  return "quiet";
}

function order(a: CollabNode, b: CollabNode): number {
  const first = Number(going(b.state)) - Number(going(a.state));
  if (first) return first;
  const time = going(a.state) ? (a.began ?? Infinity) - (b.began ?? Infinity)
    : (b.ended ?? b.began ?? 0) - (a.ended ?? a.began ?? 0);
  if (time) return time;
  if (a.id !== b.id) return a.id < b.id ? -1 : 1;
  return (a.machine ?? "").localeCompare(b.machine ?? "");
}

export class CollabPage implements SidePage {
  readonly element: HTMLElement;
  private readonly roster: Roster<CollabNode>;
  private readonly observer: IntersectionObserver;
  private visible: CollabNode[] = [];
  private timer: number | null = null;
  private seen = false;

  constructor(
    private readonly words: CollabWords,
    private readonly goals: GoalWords,
    private readonly pressed: (node: CollabNode) => void,
    private readonly kinds: readonly CollabNode["kind"][],
  ) {
    this.roster = new Roster<CollabNode>({
      label: kinds.includes("subagent") ? words.groups.agents : words.groups.colleagues,
      words: words.team, filterAt: 8,
      key: (n) => JSON.stringify([n.kind, n.machine, n.id]),
      state: stateOf,
      terms: (n) => [n.name, n.task, n.assignment, n.id, n.model, n.location ?? n.machine, words.states[n.state],
        n.goal && words.team.goals[n.goal]].filter(Boolean).join(" "),
      render: (n) => this.entry(n, Date.now()),
      painted: (visible) => {
        this.visible = visible;
        this.tick();
      },
    });
    this.element = this.roster.element;
    this.element.classList.add("cp-page");
    this.element.addEventListener("click", (event) => {
      const row = (event.target as HTMLElement).closest<HTMLElement>(".cp-entry")?.dataset;
      const node = row && this.visible.find((n) => n.kind === row.kind && n.id === row.id && (n.machine ?? "") === row.home);
      if (node) this.pressed(node);
    });
    this.observer = new IntersectionObserver((entries) => {
      this.seen = entries.some((entry) => entry.isIntersecting);
      if (this.seen) this.second();
      this.tick();
    });
    this.observer.observe(this.element);
  }

  show(nodes: CollabNode[]): void {
    const selected = nodes.filter((node) => this.kinds.includes(node.kind));
    if (!selected.length) this.roster.reset();
    else this.roster.show(selected.sort(order));
  }

  dispose(): void {
    this.observer.disconnect();
    this.seen = false;
    this.tick();
    this.roster.leave();
  }

  /** One row: how it stands, its task, how long it worked; and under the
   *  task who it is and what it does, or what it spent. */
  private entry(node: CollabNode, now: number): string {
    const words = this.words;
    const took = workedFor(node, now);
    // A state no mark tells plainly is said: waiting on the user, stopped;
    // a colleague's goal says why it stopped, where it did.
    const stated = node.goal === "blocked" || node.goal === "paused";
    const state = node.state === "waiting" || node.state === "queued" || node.state === "unknown" || (node.state === "stopped" && !stated)
      ? `<span class="cp-said ${node.state}">${escape(words.states[node.state])}</span>` : "";
    const meta = [
      // A colleague and a side conversation go by their model's name; one
      // of the host's agents by its task alone.
      node.kind === "subagent" ? "" : `<span class="cp-who" dir="auto">${escape([node.name, node.location].filter(Boolean).join("　"))}</span>`,
      state,
      going(node.state) && node.doing ? `<span class="cp-doing">${escape(node.doing)}</span>` : "",
      !going(node.state) && node.tokens ? `<span>${escape(words.tokens(node.tokens))}</span>` : "",
      node.goal ? `<span class="cp-goal ${node.goal}">${glyph("goal", 12)}${escape(words.goal[node.goal])}</span>` : "",
    ].join("");
    const under = meta ? `<span class="cp-meta">${meta}</span>` : "";
    return `<button class="cp-entry ${node.state}" type="button" data-kind="${node.kind}" data-id="${escape(node.id)}" data-home="${escape(node.machine ?? "")}" title="${escape(pointedAt(node, took, now, words, this.goals))}"><span class="cp-state" role="img" aria-label="${escape(words.states[node.state])}">${stateMark(node.state)}</span><span class="cp-task">${escape(node.task || node.name)}</span><span class="cp-took">${took === null ? "" : escape(words.took(took))}</span>${under}</button>`;
  }

  private tick(): void {
    const live = this.seen && this.visible.some((node) => going(node.state));
    if (live && this.timer === null) this.timer = window.setInterval(() => this.second(), 1000);
    if (!live && this.timer !== null) {
      window.clearInterval(this.timer);
      this.timer = null;
    }
  }

  private second(): void {
    const now = Date.now();
    const cells = this.element.querySelectorAll<HTMLElement>(".cp-took");
    this.visible.forEach((node, index) => {
      if (!going(node.state)) return;
      const took = workedFor(node, now);
      const cell = cells[index];
      if (cell && took !== null) cell.textContent = this.words.took(took);
    });
  }
}

/** How it stands, drawn before its task: a breathing dot while it works, a
 *  clay one while it waits on the user, a tick, a cross, a stroke. */
function stateMark(state: NodeState): string {
  if (state === "working") return '<span class="cp-pulse"></span>';
  if (state === "waiting") return '<span class="cp-dot"></span>';
  if (state === "queued") return glyph("clock", 14);
  if (state === "done") return glyph("check", 14);
  if (state === "failed") return glyph("cross", 14);
  if (state === "stopped") return '<span class="cp-stopped"></span>';
  return '<span class="cp-dot faint"></span>';
}

/** How long one worked: to now while it works. */
function workedFor(node: CollabNode, now: number): number | null {
  if (node.state === "queued" || node.state === "unknown") return null;
  if (typeof node.began === "number") {
    if (typeof node.ended === "number") return Math.max(0, node.ended - node.began);
    if (going(node.state)) return Math.max(0, now - node.began);
  }
  return node.took > 0 ? node.took : null;
}

/** What pointing at one says: who it is, how it stands, and the rest. */
function pointedAt(node: CollabNode, took: number | null, now: number, words: CollabWords, goals: GoalWords): string {
  const facts = [words.states[node.state], took === null ? "" : words.took(took), node.steps ? words.steps(node.steps) : "", node.tokens ? words.tokens(node.tokens) : ""];
  // A colleague goes by its model's name already.
  const model = node.kind === "colleague" ? "" : (node.model ?? "");
  const began = typeof node.began === "number" ? words.began(goals.at(node.began, now)) : "";
  return [node.name, model, facts.filter(Boolean).join(words.separator), began, node.location ?? node.machine ?? "", node.why ?? "", node.task].filter(Boolean).join("\n");
}
