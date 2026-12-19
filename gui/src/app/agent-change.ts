// Preview the login's files before the user approves the change.
// The same sheet handles the earlier file lists and newer disclosures.

import { t } from "../labels";
import { followState, LOGINS } from "../world/topics";
import { agentMark, glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { connect as connectFilm } from "../film/connect";
import { Film } from "../film/film";
import type { Change, ChangePreview, ChangeStep, LoginChange, Step } from "../world/logins";
import { changeProblem, plannedSteps, resultOf, review } from "./change-result";
import { discloseCards, drawDisclosed, moved, toggleDisclosed } from "./disclose";
import { Sheet } from "./confirm";
import { detailOf } from "./problem";
import { waiting } from "./waiting";
import { displaySteps, summary, working } from "./change-stages";
import { EarlierPreview } from "./change-legacy";
import type { AgentChangeWords } from "./agent-change-words";
export { zhAgentChange, enAgentChange, type AgentChangeWords } from "./agent-change-words";

export interface AgentChangeTarget {
  agent: string;
  /** How the window names the agent; Codex's and Claude Code's own names
   *  where absent. */
  title?: string;
  machine: string;
  dir: string;
  /** How the slip names the login. */
  who: string;
  /** The programs that use this login: a name each, what it is and where
   *  on hover, and whether it comes inside another program. */
  programs: { name: string; detail: string; within: boolean }[];
  /** Whether the login is on this computer. */
  here: boolean;
  into: boolean;
  /** What the user changed of the World's tools in it is rewritten. */
  takeBack?: boolean;
  /** The workbench in it opened (`true`) or closed with the change. */
  workbench?: boolean;
  /** Current workbench state. Absent for tools-only hosts. */
  active?: boolean;
  home: string | null;
}

export interface AgentChangeSeams {
  preview(target: AgentChangeTarget): Promise<ChangePreview>;
  /** `expected` is the fingerprint of the change shown: the node refuses
   *  it when the files moved on since. */
  change(target: AgentChangeTarget, raise: boolean, expected?: string): Promise<LoginChange>;
  /** The change as the login's node records it while it runs. */
  progress(target: AgentChangeTarget): Promise<LoginChange | null>;
  /** The change ended (done or not): the page reads the record again. */
  ended(): void;
  check(machine: string): void;
  talk(target: AgentChangeTarget): void;
  /** The workbench was opened or closed in the login. */
  benched?(open: boolean): void;
  /** How the login's machine is reached, as `progress` reads it: written
   *  in full where several networks have a machine of that name. */
  written?(target: AgentChangeTarget): string;
}

interface Asking {
  at: "asking";
  preview: ChangePreview | null;
  problem: string | null;
  raise: boolean;
  /** The files moved on since the change was shown, and it was worked out
   *  again. */
  moved: boolean;
}

/** `told`: the change as it was shown, when it was told as cards; they
 *  stay as the record of what is done. */
type Running = { at: "running"; planned: Step[]; steps: ChangeStep[]; told: ChangePreview | null };
type Ended = { at: "ended"; planned: Step[]; change: LoginChange | null; problem: string | null; told: ChangePreview | null };
type State = Asking | Running | Ended;

const asking = (moved = false): Asking => ({ at: "asking", preview: null, problem: null, raise: false, moved });

const agentName = (target: AgentChangeTarget) => target.title ?? (target.agent === "codex" ? "Codex" : "Claude Code");

/** How long between reads of a running change's steps: the node records
 *  each step as it is done, and a step usually takes a fraction of a
 *  second, so the ticks follow within that. */
const FOLLOW_MS = 400;

export class AgentChangeSheet {
  private readonly sheet = new Sheet("agent-change-sheet", true);
  private earlier: EarlierPreview | null = null;
  private target: AgentChangeTarget | null = null;
  private stopProgress: (() => void) | null = null;
  private state: State = asking();
  /** Told as cards: the cards' files unfolded, and whether what connecting
   *  is shows. */
  private unfolded = new Set<string>();
  private about = false;
  /** The film of what connecting is, while it shows. */
  private film: Film | null = null;

  constructor(
    private readonly words: AgentChangeWords,
    private readonly seams: AgentChangeSeams,
  ) {
    this.sheet.body.addEventListener("click", (event) => {
      const act = (event.target as HTMLElement).closest<HTMLElement>("[data-change]")?.dataset.change;
      if (!act) return;
      event.preventDefault();
      if (act === "file" && this.earlier) {
        const index = Number((event.target as HTMLElement).closest<HTMLElement>("[data-file]")?.dataset.file);
        this.earlier.toggle(this.sheet.body, index);
      } else if (act === "dc-file") {
        toggleDisclosed(event.target as HTMLElement, this.unfolded);
        this.drawDisclosure();
      } else if (act === "dc-what") {
        this.about = !this.about;
        this.showAbout();
      } else if (act === "review" && this.target && this.state.at !== "running") {
        this.open(this.target);
      } else if (this.target && this.state.at === "ended" && act === "check") {
        this.seams.check(this.target.machine);
      } else if (this.target && this.state.at === "ended" && act === "bench") {
        this.open({ ...this.target, workbench: true, takeBack: false });
      } else if (this.target && this.state.at === "ended" && act === "talk") {
        this.sheet.close();
        this.seams.talk(this.target);
      } else if (act === "go") void this.go();
      else if (act === "cancel" || act === "close") this.sheet.close();
    });
    this.sheet.body.addEventListener("change", (event) => {
      const box = event.target as HTMLInputElement;
      if (box.dataset.raise !== undefined && this.state.at === "asking") this.state.raise = box.checked;
    });
    this.sheet.dialog.addEventListener("close", () => {
      if (!this.sheet.dialog.open) this.dispose();
    });
  }

  dispose(): void {
    this.stopProgress?.();
    this.stopProgress = null;
    this.target = null;
    this.earlier = null;
    this.stopFilm();
    this.sheet.busy = false;
    if (this.sheet.dialog.open) this.sheet.dialog.close();
    this.sheet.body.replaceChildren();
  }

  open(target: AgentChangeTarget): void {
    if (!this.sheet.dialog.open) {
      // Reserve the reading area before the preview arrives and keep it
      // through any follow-up action in the same dialog.
      const detailed = target.workbench === undefined && (target.agent === "codex" || target.agent === "claude");
      this.sheet.dialog.classList.toggle("dc-detailed", detailed);
    }
    this.stopFilm();
    this.target = target;
    this.unfolded = new Set();
    this.about = false;
    this.ask(target, false);
    this.sheet.anew();
    this.sheet.show();
  }

  /** Works the change out and shows it; `moved` says the files moved on
   *  since it was last shown. */
  private ask(target: AgentChangeTarget, moved: boolean): void {
    const request = asking(moved);
    this.state = request;
    this.draw();
    this.seams.preview(target).then(
      (preview) => {
        if (this.target !== target || this.state !== request) return;
        this.state.preview = preview;
        this.draw();
      },
      (error: unknown) => {
        if (this.target !== target || this.state !== request) return;
        this.state.problem = detailOf(error);
        this.draw();
      },
    );
  }

  private async go(): Promise<void> {
    const target = this.target;
    if (!target || this.state.at !== "asking") return;
    const preview = this.state.preview;
    const told = this.carded() ? preview : null;
    if (!preview) return;
    // Told as cards, a limit the user set is raised on its card, and the
    // one button agrees to it with the rest.
    const raise = this.state.raise || !!told?.output_limit;
    const planned = plannedSteps(target, preview.commands ?? []);
    this.state = { at: "running", planned, steps: [], told };
    this.sheet.busy = true;
    this.draw();
    const running = this.state;
    const stopFollowing = followState(LOGINS, async () => {
      const change = await this.seams.progress(target);
      if (this.state === running && this.target === target && change?.into === target.into && !change.end) {
        this.state.steps = change.steps;
        this.drawSteps();
      }
    }, FOLLOW_MS, target.here ? null : (this.seams.written?.(target) ?? target.machine));
    this.stopProgress = stopFollowing;
    try {
      const change = await this.seams.change(target, raise, told?.fingerprint);
      if (this.state !== running || this.target !== target) return;
      this.state = { at: "ended", planned, change, problem: change.end?.end === "failed" ? change.end.reason : null, told };
      // Taking a login out closes the workbench in it as well.
      if (change.end?.end === "done") {
        const bench = change.end.workbench ?? target.workbench ?? (target.into ? undefined : false);
        if (bench !== undefined && (target.workbench !== undefined || !target.into || bench !== target.active)) {
          this.seams.benched?.(bench);
        }
      }
    } catch (error) {
      if (this.state !== running || this.target !== target) return;
      this.state = { at: "ended", planned, change: null, problem: detailOf(error), told };
    } finally {
      if (this.stopProgress === stopFollowing) {
        this.stopProgress = null;
        stopFollowing();
        this.sheet.busy = false;
        this.seams.ended();
      }
    }
    // The files moved on since the change was shown: nothing was done, and
    // it is worked out again for the user to look at.
    if (!this.target) return;
    if (told && this.state.problem && moved(this.state.problem)) {
      this.unfolded.clear();
      this.ask(target, true);
      return;
    }
    this.draw();
  }

  private draw(): void {
    const target = this.target;
    if (!target) return;
    const { words } = this;
    const state = this.state;
    if (state.at !== "asking") {
      this.drawSteps();
      return;
    }
    const cards = this.carded();
    const said = words.disclose;
    const title = cards
      ? target.workbench !== undefined
        ? (target.workbench ? said.benchOpen : said.benchClose)(agentName(target))
        : target.into && target.takeBack
          ? t(`恢复 ${agentName(target)} 接入`, `Restore ${agentName(target)} integration`)
          : (target.into ? said.connect : said.remove)(agentName(target))
      : target.into
        ? words.applyTitle(target.who, target.machine)
        : words.removeTitle(target.who, target.machine);
    const what = `<button class="icon-button dc-what" type="button" data-change="dc-what" aria-pressed="${this.about}" aria-label="${escape(said.what)}" title="${escape(said.what)}">${glyph("help", 18)}</button>`;
    const head =
      cards && state.at === "asking"
        ? `<header class="sheet-head"><h2 class="sheet-title">${escape(title)}</h2><div class="sheet-head-end">${target.workbench === undefined ? what : ""}<button class="icon-button sheet-close" type="button" aria-label="${escape(words.close)}">${glyph("close", 18)}</button></div></header>`
        : this.sheet.head(title, words.close);
    this.sheet.body.innerHTML = `${head}<div class="agent-change">${this.contents(target, state)}</div>`;
    this.drawSteps();
    this.drawDisclosure();
    this.placeFilm();
  }

  /** Whether the window is told as cards. A node that works the change out
   *  as cards says so with its fingerprint; until it is worked out, it is. */
  private carded(): boolean {
    const state = this.state;
    if (state.at !== "asking") return state.told !== null;
    return !state.preview || state.preview.fingerprint !== undefined;
  }

  /** The cards' unfolded files, drawn once each. */
  private drawDisclosure(): void {
    const state = this.state;
    const preview = state.at === "asking" ? state.preview : state.told;
    if (!preview || !this.carded()) return;
    drawDisclosed(this.sheet.body, preview, this.unfolded, this.words.disclose, this.words.lines);
  }

  /** What connecting is, under the window's head while asked for: its
   *  film goes in once drawn (`placeFilm`). */
  private aboutPanel(opening: boolean): string {
    return `<div class="dc-about${opening ? " opening" : ""}"><div class="dc-about-inner"></div></div>`;
  }

  /** The film of what connecting is, in its panel while that shows: drawn
   *  again, the window takes it as it was, playing where it had got to. */
  private placeFilm(): void {
    const target = this.target;
    const inner = this.sheet.body.querySelector<HTMLElement>(".dc-about-inner");
    if (!inner || !target) return this.stopFilm();
    const said = this.words.disclose;
    this.film ??= new Film((shape) => connectFilm(said.film(agentName(target)), agentMark(target.agent), shape), said.about(agentName(target)));
    if (this.film.element.parentElement !== inner) inner.append(this.film.element);
  }

  private stopFilm(): void {
    this.film?.destroy();
    this.film = null;
  }

  /** What connecting is shown or put away, the cards left as they are. */
  private showAbout(): void {
    const target = this.target;
    if (!target) return;
    this.sheet.body.querySelector(".dc-what")?.setAttribute("aria-pressed", String(this.about));
    const shown = this.sheet.body.querySelector(".dc-about");
    const scroller = this.sheet.body.querySelector<HTMLElement>(".dc-scroll");
    if (!this.about) shown?.remove();
    else if (!shown && scroller) {
      // It opens at the top of what scrolls, which comes to it.
      scroller.insertAdjacentHTML("afterbegin", this.aboutPanel(true));
      scroller.scrollTop = 0;
    }
    this.placeFilm();
  }

  /** The cards of a change, a limit the user set on its card; and the
   *  sentences under them, which stay as the cards scroll: the World's
   *  lines they changed put back, sessions already open. */
  private cards(target: AgentChangeTarget, preview: ChangePreview): { list: string; notes: string } {
    const said = this.words.disclose;
    const limit = target.into ? preview.output_limit : undefined;
    const also: Partial<Record<Change, string>> = {};
    if (limit) also.limits = said.raised(limit.current, limit.requested);
    if (target.into && target.takeBack && target.agent === "codex") {
      also.legacy = t("接管前会将 Codex 配置、说明和旧版记录备份到 Fastctx 的 kept 目录。",
        "The Codex configuration, instructions and old registration will be backed up in the Fastctx kept folder before updating.");
    }
    // Codex asks before each call of a tool that changes things, and where
    // it may ask no one refuses it: the run tool, its only hands, is let be.
    if (target.into && target.agent === "codex" && target.workbench === undefined) also.tools = said.unasked;
    const notes = target.workbench !== undefined ? [] : [...(target.takeBack ? [said.takeBack] : []), said.sessions(target.agent, agentName(target), target.into)];
    return {
      list: discloseCards(preview, said, this.unfolded, also, target.workbench),
      notes: notes.length ? `<ul class="dc-notes">${notes.map((line) => `<li>${escape(line)}</li>`).join("")}</ul>` : "",
    };
  }

  /** The reading column survives execution intact, including expanded
   * files and their selection. Only the receipt and actions change. */
  private contents(target: AgentChangeTarget, state: Asking): string {
    const { words } = this;
    const said = words.disclose;
    const { preview, problem } = state;
    const cards = preview && this.carded() ? this.cards(target, preview) : null;
    this.earlier = preview && !cards ? new EarlierPreview(preview, words) : null;
    const undo = target.workbench !== undefined ? (target.workbench ? said.benchUndo : said.benchUndone)
      : target.into ? said.undo : said.undone;
    const action = target.workbench !== undefined ? (target.workbench ? said.benchGo : said.benchStop)
      : target.into && target.takeBack ? t("恢复接入", "Restore") : target.into ? said.apply : said.take;
    const message = cards?.list ?? this.earlier?.contents(target, agentName(target)) ??
      (problem ? changeProblem(words.previewFailed, problem) : waiting({ label: words.reading, shape: "lines", rows: 3 }));
    return `<div class="dc" lang="${words.lines.english ? "en" : "zh"}">
      <p class="dc-where" title="${escape(target.dir)}">${escape(said.where(target.machine, target.who))}</p>
      <ol class="dc-stage-stages" aria-label="${words.lines.english ? "Steps" : "执行步骤"}"></ol>
      <div class="dc-scroll" tabindex="0">
        <div class="dc-stage-outcome"></div>
        ${this.about ? this.aboutPanel(false) : ""}
        ${state.moved ? `<p class="dc-moved" role="alert">${escape(said.moved)}</p>` : ""}
        ${message}
        ${cards?.notes ?? ""}
        ${preview && undo ? `<p class="dc-undo">${escape(undo)}</p>` : ""}
      </div>
      <footer class="dc-foot dc-actions">
        <div class="dc-stage-report" role="status">${preview ? escape(summary(preview, words.lines.english)) : ""}</div>
        <div class="dc-stage-buttons">
          <button class="text-button" type="button" data-change="cancel">${escape(words.cancel)}</button>
          ${problem ? review(words) : `<button class="${target.into ? "sheet-go" : "removal-button"}" type="button" data-change="go"${preview ? "" : " disabled"}>${escape(action)}</button>`}
        </div>
      </footer>
    </div>`;
  }

  private drawSteps(): void {
    const { target, state, sheet, words } = this;
    if (!target) return;
    const host = sheet.body.querySelector<HTMLElement>(".dc-stage-stages");
    if (!host) return;
    const preview = state.at === "asking" ? state.preview : state.told;
    const plan = state.at === "asking" ? plannedSteps(target, preview?.commands ?? []) : state.planned;
    const observed = state.at === "asking" ? [] : state.at === "running" ? state.steps : state.change?.steps ?? [];
    displaySteps(host, target, plan, observed, preview, state.at, words);
    if (state.at === "asking") return;
    const report = sheet.body.querySelector<HTMLElement>(".dc-stage-report")!;
    const buttons = sheet.body.querySelector<HTMLElement>(".dc-stage-buttons")!;
    const close = sheet.body.querySelector<HTMLButtonElement>(".sheet-close")!;
    close.disabled = state.at === "running";
    sheet.body.querySelectorAll<HTMLInputElement>("[data-raise]").forEach((box) => { box.disabled = true; });
    if (state.at === "running") {
      report.textContent = working(state.steps, words);
      for (const button of buttons.querySelectorAll<HTMLButtonElement>("button")) button.disabled = true;
      const go = buttons.querySelector<HTMLButtonElement>('[data-change="go"]');
      if (go) go.setAttribute("aria-busy", "true");
      return;
    }
    const result = resultOf(target, words, state.change, state.problem);
    const kept = state.change?.end?.end === "done" ? state.change.end.kept ?? [] : [];
    const untouched = kept.length ? `<ul class="agent-change-kept">${kept.map((one) =>
      `<li><span>${escape(words.kept)}</span><code>${escape(one.location)}</code><span>${escape(one.reason)}</span></li>`).join("")}</ul>` : "";
    const outcome = sheet.body.querySelector<HTMLElement>(".dc-stage-outcome")!;
    outcome.innerHTML = result.note + untouched;
    if (result.note || untouched) sheet.body.querySelector(".dc-scroll")!.scrollTop = 0;
    report.innerHTML = result.stamp;
    buttons.innerHTML = result.actions;
    if (!sheet.body.contains(document.activeElement)) {
      buttons.querySelector<HTMLElement>(".sheet-go, .text-button:last-child")?.focus({ preventScroll: true });
    }
  }
}
