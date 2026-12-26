// Outstanding requests and work on the selected network.

import type { VersionMismatch } from "../world/renewal";
import type { WorldNow } from "../world/bridge";
import { agentGlyph, glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { redrawKeepingFocus } from "../app/focus";
import type { Address } from "../world/events";
import type { Asked, ResidentNow, RunningJob } from "../world/world";
import { ownerResident } from "../world/world";
import { addressOf, residentAt } from "../app/store";
import { assistantsOf, machinesOf } from "../app/reach";
import { pair } from "../app/world-index";
import { keyOf, waited, workOf, type Worker } from "./model";
import type { HomeWords } from "./words";
import { agentName, titleOf } from "../world/names";
import { morph } from "../app/morph";
import { t } from "../labels";

export interface HomeOptions {
  words: HomeWords;
  link(address: Address): string;
  head: string;
  newTalk(): void;
  drawing: HTMLElement;
  openJob(job: RunningJob): void;
  stopJob?(job: string, machine: string): Promise<void>;
  updates?(): void;
}

type Glyph = Parameters<typeof glyph>[0];

const ASK_GLYPHS: Record<Asked["what"], Glyph> = {
  answer: "ask",
  command: "terminal",
  change: "edit",
  tool: "tool",
  plan: "tasks",
  form: "page",
  other: "ask",
};

const firstPage = { waiting: 4, workers: 8, jobs: 8 };
type Section = keyof typeof firstPage;

const jobKey = (job: RunningJob) => JSON.stringify([job.machine, job.job, job.started_at]);

export class HomePage {
  readonly element: HTMLElement;
  private world: WorldNow | null = null;
  private work: ReturnType<typeof workOf> | null = null;
  private now = new Date();
  private drawn = "";
  private readonly board: HTMLElement;
  private readonly projects = new Map<string, string>();
  private readonly machines = new Map<string, "desktop" | "laptop" | "server">();
  private readonly assisting = new Map<string, string>();
  private readonly others = new Map<string, string>();
  private readonly running = new Map<string, RunningJob>();
  private readonly stopping = new Set<string>();
  private readonly notStopped = new Map<string, string>();
  private confirming: string | null = null;
  private limits = { ...firstPage };
  private timer: number;

  constructor(private readonly options: HomeOptions) {
    this.element = document.createElement("div");
    this.element.className = "front-page";
    this.element.innerHTML = `${options.head}<div class="front-body scroller"><div class="front-map"></div><div class="front-board arriving"></div></div>`;
    const title = document.createElement("h1");
    title.className = "page-title";
    title.textContent = options.words.world;
    this.element.querySelector(".page-head-title")!.append(title);
    this.element.querySelector(".front-map")!.append(options.drawing);
    this.board = this.element.querySelector<HTMLElement>(".front-board")!;
    const body = this.element.querySelector<HTMLElement>(".front-body")!;
    body.addEventListener("scroll", () => this.element.classList.toggle("scrolled", body.scrollTop > 4), { passive: true });
    this.board.addEventListener("click", (event) => {
      const target = event.target as Element;
      if (target.closest(".front-begin")) return options.newTalk();
      if (target.closest("[data-front-updates]")) return options.updates?.();
      const more = target.closest<HTMLElement>("[data-more]")?.dataset.more as Section | undefined;
      if (more) {
        const first = this.limits[more];
        this.limits[more] += 32;
        this.redraw();
        this.board.querySelector<HTMLElement>(`[data-key="${more}"] li:nth-child(${first + 1}) :is(a, button)`)?.focus({ preventScroll: true });
        return;
      }
      const key = target.closest<HTMLElement>("[data-running]")?.dataset.running;
      if (key) {
        const job = this.running.get(key);
        if (job) options.openJob(job);
        return;
      }
      const stop = target.closest<HTMLElement>("[data-job]");
      if (stop) void this.stopJob(stop);
    });
    this.timer = window.setTimeout(() => this.board.classList.remove("arriving"), 1600);
  }

  showDrawing(shown: boolean): void {
    this.element.querySelector<HTMLElement>(".front-map")!.hidden = !shown;
  }

  dispose(): void {
    clearTimeout(this.timer);
    this.world = null;
    this.work = null;
  }

  update(world: WorldNow, now: Date): void {
    if (world !== this.world) {
      if (this.world?.accounts.hubs[0]?.hub !== world.accounts.hubs[0]?.hub) {
        this.limits = { ...firstPage };
        this.confirming = null;
      }
      this.world = world;
      this.work = workOf(world);
      this.running.clear();
      for (const job of this.work.jobs) this.running.set(jobKey(job), job);
      if (this.confirming && !this.running.has(this.confirming)) this.confirming = null;
      for (const key of this.notStopped.keys()) if (!this.running.has(key)) this.notStopped.delete(key);
      this.others.clear();
      for (const other of world.who.others ?? []) this.others.set(pair(other.machine, other.id), other.accounts.join(", "));
      this.projects.clear();
      for (const town of world.towns) this.projects.set(town.town, town.record.name);
      this.machines.clear();
      for (const node of machinesOf(world)) this.machines.set(node.written, node.facts.Ok?.form ?? "desktop");
      this.assisting.clear();
      for (const one of assistantsOf(world)) this.assisting.set(one.written, one.owner ?? "");
    }
    this.now = now;
    this.redraw();
  }

  private redraw(): void {
    if (!this.work) return;
    const { waiting, workers, jobs, missing } = this.work;
    const { words } = this.options;
    const left = this.section("waiting", words.waiting, "front-cards", waiting, (r) => this.ask(r))
      + this.section("workers", words.now, "front-rows", workers, (item) => this.row(item));
    const right = this.section("jobs", words.jobs, "front-jobs", jobs, (job) => this.job(job));
    const status = missing ? `<p class="front-quiet front-status">${t(`有 ${missing} 台机器的工作状态暂不可用`, `Work status unavailable on ${missing} ${missing === 1 ? "machine" : "machines"}`)}</p>` : "";
    const column = (id: string, content: string) => content ? `<div data-key="${id}" class="front-column">${content}</div>` : "";
    const empty = left || right ? "" : `<div class="front-quiet front-calm">${missing ? "" : escape(words.nobodyWorking)}<button type="button" class="front-begin">${glyph("plus", 16)}${escape(words.begin)}</button></div>`;
    this.draw(status + column("talks", left) + column("commands", right) + empty, !!left && !!right);
  }

  private section<T>(id: Section, title: string, list: string, rows: readonly T[], row: (item: T) => string): string {
    if (!rows.length) return "";
    const limit = this.limits[id];
    const more = rows.length > limit ? `<button type="button" class="front-more" data-more="${id}">${t("显示更多", "Show more")}${glyph("chevron", 16)}</button>` : "";
    return `<section class="front-part" data-key="${id}"><h2 class="front-title">${escape(title)}<span class="front-count">${rows.length}</span></h2><ul class="${list}">${rows.slice(0, limit).map(row).join("")}</ul>${more}</section>`;
  }

  unreachable(why: string, old: VersionMismatch | null): void {
    this.world = null;
    this.work = null;
    this.running.clear();
    this.confirming = null;
    this.showDrawing(false);
    const { words } = this.options;
    const html = old
      ? `<div class="front-column"><p class="front-trouble">${escape(words.oldWorld(old.node_version, old.client_version))}</p><button class="front-begin-link" type="button" data-front-updates>${escape(words.renewThere)}</button></div>`
      : `<div class="front-column"><p class="front-trouble" title="${escape(why)}">${escape(words.unreachable(why))}</p><a class="front-begin-link" href="#/login">${escape(words.setUp)}</a></div>`;
    this.draw(html, false);
  }

  private draw(html: string, two: boolean): void {
    if (html === this.drawn) return;
    this.drawn = html;
    redrawKeepingFocus(this.board, () => {
      this.board.classList.toggle("two", two);
      morph(this.board, html);
    });
  }

  private knownAt(address: Address): ResidentNow | null {
    return residentAt(this.world, address);
  }

  /** What it is called: its conversation's name, or who it is. */
  private name(r: ResidentNow): string {
    return titleOf(r) ?? this.someone(r);
  }

  private nameOf(address: Address): string {
    const known = this.knownAt(address);
    return known ? this.name(known) : `${address.resident} ${this.machineName(address.machine)}`;
  }

  /** What a pointer resting on a conversation's name is told beyond the name
   *  it sees: who it is and where, the project it is in, and whose it was
   *  called by. */
  private about(r: ResidentNow | undefined, name: string): string {
    if (!r) return name;
    const { words } = this.options;
    const who = this.someone(r);
    const project = r.town ? (this.projects.get(r.town) ?? r.town) : "";
    const called = r.about.origin.kind === "colleague" ? words.colleagueOf(this.nameOf(r.about.origin.asked_by)) : "";
    return [name, who === name ? "" : who, project, called].filter(Boolean).join("\n");
  }

  /** The agent's mark: its own where it has one, another's in general. */
  private agent(r: ResidentNow | undefined): string {
    const agent = r?.about.host.agent;
    const title = agent ? agentName(agent) : "";
    return `<span class="front-agent" title="${escape(title)}">${agentGlyph(agent ?? "", 16)}</span>`;
  }

  /** Who it is: the agent on its machine, or for one assisting the user,
   *  whose agent, never the machine. */
  private someone(r: ResidentNow): string {
    const { words } = this.options;
    const agent = agentName(r.about.host.agent);
    const owner = this.assisting.get(r.about.machine);
    return owner !== undefined ? words.someoneAssisting(agent, owner) : words.someone(agent, r.about.machine);
  }

  /** An assistant is attributed to its owner without revealing the host. */
  private machineName(machine: string): string {
    const owner = this.assisting.get(machine);
    return owner === undefined ? machine : this.options.words.assistAgents(owner);
  }

  private device(machine: string): string {
    const form = this.assisting.has(machine) ? "colleague" : this.machines.get(machine) ?? "desktop";
    return `<span class="front-device" title="${escape(this.machineName(machine))}">${glyph(form, 16)}</span>`;
  }

  /** A moment, as short as it can be said from now. */
  private when(at: Date): string {
    const { words } = this.options;
    if (at.toDateString() === this.now.toDateString()) return words.clock(at);
    const before = new Date(this.now);
    before.setDate(before.getDate() - 1);
    return words.earlier(at, at.toDateString() === before.toDateString());
  }

  // What waits for the reader --------------------------------------------

  private ask(r: ResidentNow): string {
    const { words } = this.options;
    const address = addressOf(r);
    const name = this.name(r);
    const asked = r.now?.asked;
    const since = waited(r);
    const waitedFor = words.lasted(Math.max(0, this.now.getTime() - Date.parse(since)));
    const what = asked
      ? `<span class="front-ask${asked.what === "command" ? " code" : ""}"><span class="front-ask-glyph" aria-hidden="true">${glyph(ASK_GLYPHS[asked.what], 16)}</span><span class="spoken">${escape(words.asks[asked.what])}</span><span class="front-ask-text">${escape(asked.text)}</span></span>`
      : `<span class="front-ask quiet"><span class="front-ask-glyph" aria-hidden="true">${glyph("ask", 16)}</span><span class="front-ask-text">${escape(words.waitsUnsaid)}</span></span>`;
    return `<li class="front-card" data-key="${escape(keyOf(address))}">
      <a class="front-card-link" href="${escape(this.options.link(address))}">
        <span class="front-card-head">${this.agent(r)}<span class="front-name" title="${escape(this.about(r, name))}">${escape(name)}</span>${this.device(r.about.machine)}<span class="front-for" title="${escape(this.when(new Date(since)))}">${escape(waitedFor)}</span></span>
        ${what}
      </a>
    </li>`;
  }

  private row({ resident: r, called }: Worker): string {
    const { words } = this.options;
    const name = this.name(r);
    const trouble = r.now?.trouble;
    const lasted = r.turn_queued ? t("排队中", "Queued") : words.lasted(Math.max(0, this.now.getTime() - Date.parse(r.now!.since)));
    const hint = trouble ? `${trouble.text}\n${words.ago(this.now.getTime() - Date.parse(trouble.at))}` : "";
    const address = addressOf(r);
    const machine = this.machineName(address.machine);
    const project = r.town && this.projects.get(r.town);
    const detail = [machine, project].filter(Boolean).join("　");
    return `<li data-key="${escape(keyOf(address))}"${called ? ' class="front-called"' : ""}>
      <a class="front-row" href="${escape(this.options.link(address))}" title="${escape([this.about(r, name), hint].filter(Boolean).join("\n"))}">
        ${this.agent(r)}<span class="front-name">${escape(name)}</span><span class="front-for">${escape(lasted)}</span>
        ${r.turn_queued ? glyph("clock", 14) : `<span class="front-pulse${trouble ? " troubled" : ""}"></span>`}<span class="front-detail">${escape(detail)}</span>
      </a></li>`;
  }

  /** A command's stop: asked once more, then done; why it did not go is
   *  said in its place. */
  private async stopJob(button: HTMLElement): Promise<void> {
    const key = button.dataset.job!;
    const job = this.running.get(key);
    if (!job) return;
    const act = button.dataset.act;
    if (act === "ask") this.confirming = key;
    if (act === "cancel") this.confirming = null;
    this.notStopped.delete(key);
    if (act === "stop" && this.confirming === key && this.options.stopJob && !this.stopping.has(key)) {
      this.stopping.add(key);
      this.redraw();
      try {
        await this.options.stopJob(job.job, job.machine);
        if (this.confirming === key) this.confirming = null;
      } catch (error) {
        if (this.running.has(key)) this.notStopped.set(key, error instanceof Error ? error.message : String(error));
      } finally {
        this.stopping.delete(key);
      }
    }
    this.redraw();
    if (act === "ask") this.board.querySelector(".front-jobs .jobs-confirm")?.scrollIntoView({ block: "nearest" });
  }

  private job(job: RunningJob): string {
    const { words } = this.options;
    const owner = ownerResident(job.owner);
    const known = owner && this.knownAt(owner);
    const whose = this.others.get(pair(job.machine, job.job));
    const by = whose ? words.forAccounts(whose) : known ? this.name(known) : "page" in job.owner ? words.aPage(job.owner.page.page) : "";
    const machine = this.machineName(job.machine);
    const lasted = words.lasted(Math.max(0, this.now.getTime() - Date.parse(job.started_at)));
    const first = job.command.trimStart().split("\n", 1)[0] || job.job;
    const about = [job.command, by && !whose ? words.startedBy(by) : by].filter(Boolean).join("\n");
    const id = jobKey(job);
    const key = escape(id);
    const stop = this.options.stopJob
      ? `<button class="icon-button front-job-stop" type="button" data-job="${key}" data-act="ask" aria-label="${escape(words.stopJob)} ${escape(job.job)}" title="${escape(words.stopJob)}">${glyph("stop", 14)}</button>`
      : "";
    const why = this.notStopped.get(id);
    const busy = this.stopping.has(id) ? " disabled" : "";
    const asking =
      this.confirming === id
        ? `<div class="jobs-confirm"><span role="status">${escape(why ? `${words.jobNotStopped} ${why}` : busy ? t("正在停止…", "Stopping…") : words.stopJobAsk)}</span><button class="ask-button" type="button" data-job="${key}" data-act="cancel"${busy}>${escape(words.cancel)}</button><button class="ask-button ask-primary" type="button" data-job="${key}" data-act="stop"${busy}>${escape(words.stopJob)}</button></div>`
        : "";
    return `<li data-key="${key}"><div class="front-job-line"><button type="button" aria-haspopup="dialog" class="front-job" data-running="${key}" title="${escape(about)}">
      <span class="front-job-glyph" aria-hidden="true">${glyph("terminal", 16)}</span><span class="front-command">${escape(first)}</span>
      <span class="front-job-meta">${escape([machine, by].filter(Boolean).join("　"))}</span><span class="front-for">${escape(lasted)}</span>
    </button>${stop}</div>${asking}</li>`;
  }
}
