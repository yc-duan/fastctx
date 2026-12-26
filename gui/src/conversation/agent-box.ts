// What one of the host's own agents did, opened under the row of the call
// that started it (`world-gui.md`, 对话): its own conversation, drawn as the
// page draws one, its steps and its words, in a box of its own that
// scrolls, following its end while it works unless the reader moved up in
// it. What it was asked heads it; what it took sits at its foot.
//
// An agent seen live from its start is drawn from what came as it
// happened (`agents.ts`). Any other is read from its own record, on the
// machine its conversation lives on, when the box opens, and read again
// as it takes more steps, until it ends.

import type { AgentActivity, AgentWindow, MachineName, SessionEvent } from "../world/events";
import type { Words } from "../words";
import type { AgentRun } from "./agents";
import { Conversation } from "./conversation";
import { ConversationView, type Context } from "./view";
import { detailOf } from "../app/problem";
import { layoutScroll } from "../layout-scroll";
import { ReaderScroll } from "./reader-scroll";
import { handOnAtEdge } from "../scroll-handoff";
import { sayWaiting } from "../app/waiting";

export interface AgentBoxContext {
  words: Words;
  english: boolean;
  here: MachineName;
  residentMachine: MachineName;
  lines?: Context["lines"];
  /** Reads an agent's own record; absent where it cannot be read. */
  record?: ((agent: string, window?: AgentWindow) => Promise<AgentActivity>) | undefined;
  /** The reader opened or moved in it: the page keeps still around it. */
  reading(): void;
}

/** How long a record read again waits after the last, as an agent not
 *  seen whole takes steps: a few of them at a time rather than each. */
const AGAIN = 1500;

export class AgentBox {
  readonly element: HTMLElement;
  private readonly scroller: HTMLElement;
  private readonly foot: HTMLElement;
  private readonly pages: HTMLElement;
  private latest = true;
  private fetching = false;
  private readonly note: HTMLElement;
  private readonly conversation = new Conversation();
  private readonly view: ConversationView;
  /** How many of the agent's live events are drawn, where they are. */
  private fed = 0;
  /** Drawn from its record, not from what came live. */
  private recorded: boolean;
  private following = true;
  private reading = 0;
  private again = 0;
  /** The steps and state the record was last read at. */
  private readAt = "";
  private frame = 0;
  private closed = false;
  private readonly reader: ReaderScroll;
  private readonly sizing: ResizeObserver;

  constructor(
    private run: AgentRun,
    private readonly context: AgentBoxContext,
  ) {
    this.element = document.createElement("div");
    this.element.className = "agent-box";
    this.element.innerHTML = `<div class="agent-scroll"><div class="agent-transcript conversation"></div></div><p class="agent-note" hidden></p><div class="agent-pages" hidden></div><p class="agent-foot" hidden></p>`;
    this.scroller = this.element.querySelector<HTMLElement>(".agent-scroll")!;
    handOnAtEdge(this.scroller);
    this.note = this.element.querySelector<HTMLElement>(".agent-note")!;
    this.foot = this.element.querySelector<HTMLElement>(".agent-foot")!;
    this.pages = this.element.querySelector<HTMLElement>(".agent-pages")!;
    this.view = new ConversationView(this.element.querySelector<HTMLElement>(".agent-transcript")!, this.conversation, {
      words: context.words,
      english: context.english,
      here: context.here,
      residentMachine: context.residentMachine,
      scroller: this.scroller,
      nested: true,
      reading: () => {
        this.reader.select();
        this.following = false;
        context.reading();
      },
      following: () => this.following,
      ...(context.lines ? { lines: context.lines } : {}),
    });
    this.reader = new ReaderScroll(this.scroller, {
      available: () => !this.closed && this.view.hasRows(),
      following: () => this.following,
      moved: () => this.view.readerMoved(),
      pause: () => {
        this.following = false;
        context.reading();
      },
      follow: () => {
        if (!this.view.atLatest()) return;
        this.following = true;
        if (this.view.followTail()) this.draw();
      },
      latest: () => {
        this.following = true;
        this.view.followTail();
        this.draw();
      },
    });
    this.sizing = new ResizeObserver(() => {
      if (!this.scroller.clientHeight || this.closed) return;
      if (this.following) layoutScroll(this.scroller, this.scroller.scrollHeight);
      this.reader.resized();
    });
    this.sizing.observe(this.scroller);
    this.sizing.observe(this.element.querySelector(".agent-transcript")!);
    run.held += 1;
    this.recorded = !run.whole && !!context.record;
    if (this.recorded) void this.read();
    else this.feed();
    this.drawFoot();
  }

  /** The agent moved: what it did since is drawn, its record read again
   *  where it is drawn from that. */
  update(run: AgentRun): void {
    // The conversation was read again: the agent is told anew, and what
    // came live of it before is gone from what is held.
    if (run !== this.run) {
      this.let(this.run);
      run.held += 1;
      this.fed = 0;
      if (!this.recorded && !run.whole && this.context.record) {
        this.recorded = true;
        this.run = run;
        void this.read();
        this.drawFoot();
        return;
      }
    }
    this.run = run;
    if (this.closed) return;
    if (this.recorded) {
      if (this.latest && !this.fetching && this.readAt !== readMark(run) && !this.again) this.again = window.setTimeout(() => void this.read(), AGAIN);
    } else if (!this.frame) {
      this.frame = requestAnimationFrame(() => {
        this.frame = 0;
        this.feed();
      });
    }
    this.drawFoot();
  }

  destroy(): void {
    this.closed = true;
    cancelAnimationFrame(this.frame);
    clearTimeout(this.again);
    this.sizing.disconnect();
    this.reader.reset();
    this.view.destroy();
    this.let(this.run);
  }

  /** The box no longer shows a run: what came of it live may go. */
  private let(run: AgentRun): void {
    run.held -= 1;
    run.release();
  }

  /** What came live and is not drawn yet. Its first words, where they did
   *  not come, are what it was asked. */
  private feed(): void {
    const events = this.run.events;
    if (this.fed === 0) {
      const asked = this.run.prompt;
      const heard = events.some((event) => event.event === "heard");
      const first: SessionEvent[] = asked && !heard ? [{ at: events[0]?.at ?? new Date(this.run.began ?? Date.now()).toISOString(), event: "heard", delivery: null, turn: null, from: null, text: asked }] : [];
      this.conversation.history([...first, ...events]);
      this.fed = events.length;
    } else if (this.fed < events.length) {
      this.conversation.extend(events.slice(this.fed));
      this.fed = events.length;
    }
    this.draw();
  }

  /** Its record, read from its conversation's machine. */
  private navigation(activity: AgentActivity): void {
    const en = this.context.english;
    const link = (label: string, page: AgentWindow) => {
      const button = document.createElement("button");
      button.type = "button";
      button.className = "text-button";
      button.textContent = label;
      button.onclick = () => {
        this.context.reading();
        void this.read(page);
      };
      this.pages.append(button);
    };
    this.pages.replaceChildren();
    if (activity.earlier) link(en ? "Earlier" : "更早", activity.earlier);
    if (activity.later) link(en ? "Later" : "更晚", activity.later);
    if (!this.latest) link(en ? "Latest" : "回到最新", { direction: "latest" });
    this.pages.hidden = !this.pages.childElementCount;
  }

  private async read(page?: AgentWindow): Promise<void> {
    clearTimeout(this.again);
    this.again = 0;
    const record = this.context.record;
    if (!record || this.closed) return;
    if (this.fetching) return;
    this.fetching = true;
    this.pages.inert = true;
    const reading = ++this.reading;
    const mark = readMark(this.run);
    const first = !this.readAt;
    if (first || page) this.say(this.context.words.agents.reading, "", true);
    try {
      const activity = await record(this.run.id, page);
      if (this.closed || reading !== this.reading) return;
      this.readAt = mark;
      this.latest = !page || page.direction === "latest";
      this.navigation(activity);
      const asked = activity.earlier ? null : this.run.prompt;
      const heard = activity.events.some((event) => event.event === "heard");
      const head: SessionEvent[] =
        asked && !heard ? [{ at: activity.events[0]?.at ?? new Date().toISOString(), event: "heard", delivery: null, turn: null, from: null, text: asked }] : [];
      this.conversation.history([...head, ...activity.events]);
      this.say(activity.unavailable ? this.context.words.agents.unreadable : null, activity.unavailable ?? "");
      if (page) this.following = page.direction !== "later";
      this.draw();
      if (page?.direction === "later") layoutScroll(this.scroller, 0);
      // It took more steps while it was read.
      if (this.latest && readMark(this.run) !== this.readAt && !this.again) this.again = window.setTimeout(() => void this.read(), AGAIN);
    } catch (error) {
      if (this.closed || reading !== this.reading) return;
      this.say(this.context.words.agents.unreadable, detailOf(error));
      if (page && this.latest) {
        this.latest = false;
        this.navigation({ events: [] });
      }
    } finally {
      this.fetching = false;
      this.pages.inert = false;
    }
  }

  private draw(): void {
    this.view.update(this.recorded);
    if (!this.conversation.blocks().length && !this.note.textContent) this.say(this.context.words.agents.nothing);
    else if (this.note.textContent === this.context.words.agents.nothing && this.conversation.blocks().length) this.say(null);
    if (this.following) layoutScroll(this.scroller, this.scroller.scrollHeight);
  }

  /** `waits`: what is said is awaited (`sayWaiting`). */
  private say(said: string | null, why = "", waits = false): void {
    this.note.hidden = !said;
    if (waits && said) sayWaiting(this.note, said);
    else this.note.textContent = said ?? "";
    this.note.title = why;
  }

  /** What it took, once it ended: its steps, how long, its tokens, its
   *  model; why, where it did not finish. */
  private drawFoot(): void {
    const run = this.run;
    const { words } = this.context;
    const said =
      run.going || run.state === "unknown"
        ? ""
        : [
            run.state === "failed" ? (run.reason ?? words.agents.failed) : run.state === "stopped" ? words.agents.stopped : "",
            words.agents.tools(run.tools ?? run.steps.length),
            run.duration !== null ? words.took(run.duration) : run.ended !== null && run.began !== null ? words.took(run.ended - run.began) : "",
            run.tokens !== null ? words.thinkingTokens(run.tokens) : "",
            run.model ?? "",
          ]
            .filter(Boolean)
            .join(" ");
    this.foot.hidden = !said;
    if (this.foot.textContent !== said) this.foot.textContent = said;
    this.foot.classList.toggle("wrong", run.state === "failed");
  }
}

/** What a record read again is read for: more steps, or another state. */
function readMark(run: AgentRun): string {
  return `${run.steps.length}|${run.steps.filter((step) => step.ended).length}|${run.state}`;
}
