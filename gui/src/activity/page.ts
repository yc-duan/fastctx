// The activity page groups file changes by conversation or by computer.

import { ActsMenu } from "../app/acts-menu";
import { ActivityFeed, type Reading } from "./feed";
import { readStatus } from "./status";
import { agentGlyph, glyph } from "../conversation/glyphs";
import type { DiffRow } from "../conversation/diff";
import { escape } from "../conversation/prose";
import type { Page } from "../app/shell";
import { waiting } from "../app/waiting";
import { FirstReading } from "../app/first-reading";
import { updateGroups } from "./update-groups";
import type { BookAnswer, BookQuery } from "../world/book";
import type { RowsOf } from "../files/book";
import { changeLine, diffLines, figures, fileRow, sessionName, type Named } from "../files/changed";
import { byMachine, byTalk, fileKey, type ChangedFile, type FileChange, type MachineGroup, type TalkGroup } from "../files/model";
import type { ViewTab } from "../files/view";
import type { FilesWords } from "../files/words";
import type { ActivityWords, Grouping, Span } from "./words";
import "../files/files.css";
import "./activity.css";

const SPANS: readonly Span[] = ["day", "week", "month", "quarter"];
const SPAN_DAYS: Record<Span, number> = { day: 1, week: 7, month: 30, quarter: 90 };
const GROUPINGS: readonly Grouping[] = ["talk", "machine"];
const KEPT_SPAN = "activity.span";
const KEPT_GROUPING = "activity.grouping";
/** The files a group lists, and the groups the page lists, before the rest
 *  are asked for. */
const FEW = 12;
const GROUPS = 40;
/** The changes an opened file shows, the latest, and the lines of each. */
const LISTED = 5;
const LINES = 120;

export interface BookMachine {
  /** None for this computer. */
  written: string | null;
  name: string;
  online: boolean;
}

export interface ActivityOptions {
  words: ActivityWords;
  files: FilesWords;
  head(title: string, actions?: string): string;
  machines(): BookMachine[];
  read(machine: string | null, query: BookQuery): Promise<BookAnswer>;
  /** What a session (`resident@machine`) is called here and where it is
   *  opened, where this device knows it as a conversation. */
  named?: Named;
  /** The lines of one change, where its machine kept them. */
  rows?: RowsOf;
  /** Where a file is opened among its machine's folders. */
  link(machine: string, path: string | null, tab: ViewTab | null): string;
  /** The other machines whose books' numbers their hubs tell, and a way to
   *  hear which of them moved (`app/numbers.ts`): each is read again as its
   *  number moves; the rest now and then. None for the specimen. */
  books?: { reader(): string; told(): Set<string>; follow(moved: (machines: string[]) => void): () => void };
  /** The page's own clock, for the specimen. */
  now?(): number;
  /** Makes a Codex session the user opened on their own on this computer a
   *  conversation of Fastctx's; none where the workbench is not open. */
  bringIn?: ((resident: string) => Promise<void>) | undefined;
}

export class ActivityPage implements Page {
  readonly element = document.createElement("section");
  /** The Codex sessions of this computer's own, as the book names them,
   *  that the World holds not; and those being brought in now. */
  private readonly imported = new Set<string>();
  private bringFailed = "";
  private readonly bringing = new Set<string>();
  readonly title: string;
  private span: Span = kept(KEPT_SPAN, SPANS, "week");
  private grouping: Grouping = kept(KEPT_GROUPING, GROUPINGS, "talk");
  private readonly groupMenu = new ActsMenu();
  private readonly feed: ActivityFeed;
  private reading: Reading = { changes: [], outside: new Set(), loading: 0, waiting: [], failed: [], incomplete: [], more: false };

  private readonly opened = new Set<string>();
  private readonly visibleFiles = new Map<string, number>();
  private visibleGroups = GROUPS;
  /** The lines of the changes read, by the changes' ids. */
  private readonly lines = new Map<string, DiffRow[] | null | "reading">();
  private readonly changeFolds = new Map<string, boolean>();
  /** The files as last drawn, by what their rows are opened by. */
  private drawnFiles = new Map<string, ChangedFile>();
  /** A file the address asks to be opened, in a development build: for
   *  looking at an opened file without a hand to press it. */
  private wanted = import.meta.env.DEV ? new URLSearchParams(location.search).get("open") : null;
  /** What the page shows, as last written. */
  private readonly first = new FirstReading(() => this.draw());
  private written = "";
  private shown = "";
  private readonly body: HTMLElement;
  private epoch = 0;
  private left = false;

  constructor(private readonly options: ActivityOptions) {
    const { words } = options;
    this.title = words.title;
    this.element.className = "page ay-page";
    this.element.innerHTML = `${options.head(
      `<h1 class="page-title">${escape(words.title)}</h1>`,
      `<button class="ay-pick" type="button" aria-haspopup="menu"><span></span>${glyph("chevron", 13)}</button>`,
    )}<div class="ay-tools"><div class="segmented ay-groupings" role="radiogroup" aria-label="${escape(words.groupingLabel)}"></div><div class="segmented ay-spans" role="radiogroup" aria-label="${escape(words.spanLabel)}"></div></div><div class="ay-body scroller"></div>`;
    this.body = this.element.querySelector<HTMLElement>(".ay-body")!;
    this.drawSwitches();
    const pick = this.element.querySelector<HTMLButtonElement>(".ay-pick")!;
    pick.onclick = () => this.groupMenu.open(pick, words.groupingLabel,
      GROUPINGS.map((act) => ({ act, label: words.groupings[act], checked: act === this.grouping })),
      (act) => this.switchGroup(act as Grouping));
    this.element.addEventListener("click", (event) => this.pressed(event));
    this.element.addEventListener("keydown", (event) => {
      const target = event.target as HTMLElement;
      if ((event.key === "Enter" || event.key === " ") && target.matches("[role='button']")) {
        event.preventDefault();
        target.click();
      }
    });
    this.feed = new ActivityFeed(options, () => SPAN_DAYS[this.span], (reading, reset) => {
      this.reading = reading;
      if (reset) {
        this.first.reset();
        this.epoch++;
        this.visibleGroups = GROUPS;
        this.visibleFiles.clear();
        this.opened.clear();
        this.changeFolds.clear();
        this.lines.clear();
        this.imported.clear();
        this.bringing.clear();
        this.bringFailed = "";
      }
      this.draw(reset);
    });
    this.feed.start();
  }

  leave(): void {
    this.left = true;
    this.groupMenu.close();
    this.feed.stop();
    this.first.stop();
  }

  private now(): number {
    return this.options.now?.() ?? Date.now();
  }

  private switchGroup(grouping: Grouping): void {
    if (grouping === this.grouping) return;
    this.grouping = grouping;
    keep(KEPT_GROUPING, grouping);
    this.drawSwitches();
    this.opened.clear();
    this.visibleFiles.clear();
    this.visibleGroups = GROUPS;
    this.draw(true);
  }

  private drawSwitches(): void {
    const { words } = this.options;
    const segment = (name: string, value: string, chosen: boolean, said: string) => `<button type="button" class="segment${chosen ? " chosen" : ""}" role="radio" aria-checked="${chosen}" data-${name}="${value}">${escape(said)}</button>`;
    this.element.querySelector(".ay-pick")!.setAttribute("aria-label", `${words.groupingLabel}  ${words.groupings[this.grouping]}`);
    this.element.querySelector<HTMLElement>(".ay-pick span")!.textContent = (words.shortGroups ?? words.groupings)[this.grouping];
    this.element.querySelector<HTMLElement>(".ay-spans")!.innerHTML = SPANS.map((span) => segment("span", span, span === this.span, words.spans[span])).join("");
    this.element.querySelector<HTMLElement>(".ay-groupings")!.innerHTML = GROUPINGS.map((grouping) => segment("grouping", grouping, grouping === this.grouping, words.groupings[grouping])).join("");
  }

  /** A reset forgets the previous scope immediately. Subsequent arrivals
   *  update only the sections whose files or status have changed. */
  private draw(anew = false): void {
    const { words, files } = this.options;
    const { changes, loading, failed, waiting: offline, incomplete, more } = this.reading;
    if (this.first.hold(loading > 0)) {
      if (!this.body.querySelector(".wait-block")) {
        this.body.innerHTML = `<div class="ay-sheet"><div class="ay-overview"></div><div class="ay-results">${waiting({ label: words.reading, shape: "rows", rows: 5 })}</div></div>`;
        this.body.scrollTop = 0;
        this.written = this.shown = "";
        this.drawnFiles.clear();
      }
      return;
    }
    const groups: (TalkGroup | MachineGroup)[] = this.grouping === "talk" ? byTalk(changes) : byMachine(changes);
    this.drawnFiles = new Map(groups.flatMap((group) => group.files.map((file): [string, ChangedFile] => [`${group.key}\n${file.key}`, file])));
    if (this.wanted) {
      const asked = [...this.drawnFiles].find(([, file]) => file.name === this.wanted);
      if (asked) {
        this.opened.add(asked[0]);
        this.wanted = null;
      }
    }
    const unique = new Set<string>();
    let added = 0, removed = 0;
    for (const change of changes) {
      unique.add(fileKey(change.machine, change.path));
      added += change.added;
      removed += change.removed;
    }
    const shown = groups.slice(0, this.visibleGroups);
    const rest = groups.length > shown.length ? `<button type="button" class="text-button ay-rest" data-groups>${escape(words.moreGroups(groups.length - shown.length))}</button>` : "";
    const status = readStatus(this.reading, words, this.bringFailed);
    const older = more ? `<button type="button" class="text-button ay-rest" data-older>${escape(words.earlier)}</button>` : "";
    const partial = !!(more || failed.length || incomplete.length || offline.length || loading);
    const summary = unique.size ? `<p class="ay-summary"><b>${escape(partial ? words.loaded(unique.size) : files.changed(unique.size))}</b>${figures(added, removed)}</p>` : "";
    const content = unique.size
      ? `${shown.map((group) => this.group(group)).join("")}${rest}`
      : loading ? waiting({label:words.reading, shape:"rows", rows:4})
      : `<div class="ay-quiet"><p>${escape(partial ? words.noData : words.quiet)}</p></div>`;
    const overview = summary + status;
    if (overview === this.written && content + older === this.shown && !anew) return;
    const kept = this.body.scrollTop;
    const details = !anew && this.body.querySelector<HTMLDetailsElement>(".ay-sources")?.open;
    const focused = document.activeElement as HTMLElement | null;
    const anchor = focused && this.body.contains(focused) ? focused.getAttribute("data-file") : null;
    if (!this.body.firstElementChild) {
      this.body.innerHTML = '<div class="ay-sheet"><div class="ay-overview"></div><div class="ay-results"></div></div>';
    }
    if (overview !== this.written || anew) {
      this.body.querySelector(".ay-overview")!.innerHTML = overview;
      this.written = overview;
    }
    if (content + older !== this.shown || anew) {
      updateGroups(this.body.querySelector<HTMLElement>(".ay-results")!, content + older);
      this.shown = content + older;
    }
    if (details) this.body.querySelector(".ay-sources")?.setAttribute("open", "");
    if (anchor) this.body.querySelector<HTMLElement>(`[data-file="${CSS.escape(anchor)}"]`)?.focus({preventScroll:true});
    this.body.scrollTop = anew ? 0 : kept;
    // An opened file's changes not yet read are read now.
    for (const key of this.opened) if (this.drawnFiles.has(key)) this.readLines(key);
  }

  /** A group's files under its name: a conversation's, or a machine's. */
  private group(group: TalkGroup | MachineGroup): string {
    const { words, files, named } = this.options;
    const talk = "machines" in group;
    let name: string;
    let location = "";
    if (talk) {
      const said = sessionName(group, files, named);
      const resident = group.session?.slice(0, group.session.lastIndexOf("@")) ?? "";
      const bring =
        this.options.bringIn && group.session && this.reading.outside.has(group.session) && !this.imported.has(group.session)
          ? `<button type="button" class="text-button ay-bring" data-bring="${escape(resident)}" title="${escape(words.bringInWhy)}"${this.bringing.has(resident) ? " disabled" : ""}>${escape(words.bringIn)}</button>`
          : "";
      const names = group.machines.join("、");
      name = `${group.agent ? agentGlyph(group.agent, 18) : glyph("agents", 18)}${said.link ? `<a class="ay-name" href="${escape(said.link)}">${escape(said.name)}</a>` : `<b class="ay-name">${escape(said.name)}</b>`}${bring}`;
      location = `<span class="ay-on" title="${escape(names)}">${glyph("machine", 14)}<span>${escape(names)}</span></span>`;
    } else {
      name = `${glyph("desktop", 18)}<a class="ay-name" href="${escape(this.options.link(group.machine, null, null))}" title="${escape(words.folders)}">${escape(group.machine)}</a>`;
    }
    const count = this.visibleFiles.get(group.key) ?? FEW;
    const all = group.files.length <= count + 1;
    const listed = all ? group.files : group.files.slice(0, count);
    const rows = listed.map((file) => this.file(group, file, talk)).join("");
    const rest = all ? "" : `<li class="cf-rest"><button type="button" class="text-button" data-whole="${escape(group.key)}">${escape(files.moreFiles(group.files.length - listed.length))}</button></li>`;
    return `<section class="ay-group" data-group-key="${escape(group.key)}">
      <header class="ay-group-head">${name}<div class="ay-meta">${location}<small>${escape(files.files(group.files.length))}</small></div>${figures(group.added, group.removed)}<time>${escape(files.stamp(group.last, this.now()))}</time></header>
      <ul class="cf-files">${rows}${rest}</ul>
    </section>`;
  }

  private file(group: TalkGroup | MachineGroup, file: ChangedFile, talk: boolean): string {
    const { files, named } = this.options;
    const key = `${group.key}\n${file.key}`;
    const open = this.opened.has(key);
    return fileRow(file, files, {
      attrs: `data-file="${escape(key)}"`,
      named,
      who: !talk,
      where: talk && (group as TalkGroup).machines.length > 1,
      open,
      fold: open ? this.fold(file, talk) : "",
    });
  }

  /** What an opened file shows: its latest changes, each under who made
   *  it and when, and the way to the file among its folders. */
  private fold(file: ChangedFile, talk: boolean): string {
    const { words, files, named } = this.options;
    const now = this.now();
    const listed = file.changes.slice(0, LISTED);
    const changes = listed
      .map((change, index) => {
        const line = changeLine(talk ? { ...change, session: null, agent: null, from: null } : change, files, named, now);
        // A change with no lines kept is its own line alone; any other
        // folds its lines away under that line, and opens them again.
        if (!change.rows) return `<section class="ay-change bare" data-change="${escape(change.id)}"><div class="ay-change-head">${line}</div></section>`;
        const open = this.changeOpen(change.id, index);
        return `<section class="ay-change${open ? " open" : ""}" data-change="${escape(change.id)}"><div class="ay-change-head" role="button" tabindex="0" aria-expanded="${open}">${line}${glyph("chevron", 16)}</div><div class="ay-change-fold"><div class="ay-change-body">${open ? this.linesOf(change, file.path) : ""}</div></div></section>`;
      })
      .join("");
    const earlier = file.changes.length > LISTED ? `<span>${escape(files.view.earlier(file.changes.length - LISTED))}</span>` : "";
    return `${changes}<p class="ay-fold-foot">${earlier}<a href="${escape(this.options.link(file.machine, file.path, file.how === "removed" ? "changes" : "content"))}">${escape(words.openFile)}</a><a href="${escape(this.options.link(file.machine, file.path, "changes"))}">${escape(words.allChanges)}</a></p>`;
  }

  /** Whether a change of an opened file shows its lines: as the user left
   *  it, else only the file's latest. */
  private changeOpen(id: string, index: number): boolean {
    return this.changeFolds.get(id) ?? index === 0;
  }

  /** A change's lines as they are held: drawn, being read, or not kept. */
  private linesOf(change: FileChange, path: string): string {
    const { files } = this.options;
    const held = this.lines.get(change.id);
    // What has no lines kept is its own line alone, as a list of changes.
    if (!change.rows) return "";
    if (held === undefined || held === "reading") return waiting({ label: files.view.reading, shape: "lines", rows: Math.min(6, Math.max(2, change.added + change.removed)) });
    if (held === null || !held.length) return `<p class="cf-note">${escape(change.uncounted ? files.view.uncounted : files.view.notKept)}</p>`;
    return diffLines(held, path, files, LINES);
  }

  /** Reads the lines of an opened file's changes that were not read yet,
   *  each drawn where it stands as it comes. */
  private readLines(key: string): void {
    const file = this.drawnFiles.get(key);
    if (!file) return;
    const epoch = this.epoch;
    for (const [index, change] of file.changes.slice(0, LISTED).entries()) {
      // Lines folded away are not read until they are opened.
      if (!change.rows || this.lines.has(change.id) || !this.changeOpen(change.id, index)) continue;
      this.lines.set(change.id, "reading");
      void change.rows().then((rows) => rows, () => null).then((rows) => {
        if (this.left || epoch !== this.epoch) return;
        this.lines.set(change.id, rows);
        if (this.lines.size > 400) this.lines.delete(this.lines.keys().next().value!);
        for (const body of this.body.querySelectorAll<HTMLElement>(".ay-change")) {
          if (body.dataset.change === change.id) body.querySelector<HTMLElement>(".ay-change-body")!.innerHTML = this.linesOf(change, file.path);
        }
        // What is shown is no longer what was written.
        this.written = "";
      });
    }
  }

  private pressed(event: MouseEvent): void {
    const target = event.target as HTMLElement;
    if (target.closest("[data-older]")) return this.feed.load(true);
    if (target.closest("[data-retry]")) return this.feed.load(false);
    const span = target.closest<HTMLElement>("[data-span]")?.dataset.span as Span | undefined;
    if (span) {
      if (span === this.span) return;
      this.span = span;
      keep(KEPT_SPAN, span);
      this.drawSwitches();
      this.feed.sync();
      return;
    }
    const grouping = target.closest<HTMLElement>("[data-grouping]")?.dataset.grouping as Grouping | undefined;
    if (grouping) return this.switchGroup(grouping);
    const bring = target.closest<HTMLElement>("[data-bring]")?.dataset.bring;
    if (bring && this.options.bringIn) {
      if (this.bringing.has(bring)) return;
      const epoch = this.epoch;
      this.bringFailed = "";
      this.bringing.add(bring);
      this.draw();
      void this.options.bringIn(bring).then(
        () => {
          if (this.left || epoch !== this.epoch) return;
          this.imported.add(`${bring}@${this.options.machines().find((machine) => machine.written === null)?.name ?? ""}`);
          this.bringing.delete(bring);
          this.draw();
        },
        (error: unknown) => {
          if (this.left || epoch !== this.epoch) return;
          this.bringing.delete(bring);
          this.bringFailed = error instanceof Error ? error.message : String(error);
          this.draw();
        },
      );
      return;
    }
    const whole = target.closest<HTMLElement>("[data-whole]")?.dataset.whole;
    if (whole !== undefined) {
      this.visibleFiles.set(whole, (this.visibleFiles.get(whole) ?? FEW) + 100);
      this.draw();
      return;
    }
    if (target.closest("[data-groups]")) {
      this.visibleGroups += GROUPS;
      this.draw();
      return;
    }
    // A link goes where it says; the row is not pressed.
    if (target.closest("a")) return;
    // A change's own line folds its lines away, or opens them, where it
    // stands; opened, its lines are read if they were not yet.
    const head = target.closest<HTMLElement>(".ay-change-head[role='button']");
    if (head) {
      const section = head.parentElement!;
      const id = section.dataset.change!;
      const key = section.closest(".cf-file")?.querySelector<HTMLElement>("[data-file]")?.dataset.file ?? "";
      const file = this.drawnFiles.get(key);
      const open = !section.classList.contains("open");
      this.changeFolds.set(id, open);
      head.setAttribute("aria-expanded", String(open));
      const change = file?.changes.find((one) => one.id === id);
      if (open && file && change) {
        section.querySelector<HTMLElement>(".ay-change-body")!.innerHTML = this.linesOf(change, file.path);
        this.readLines(key);
      }
      // Measured shut before it opens, so it is seen to open.
      void section.offsetHeight;
      section.classList.toggle("open", open);
      this.written = "";
      return;
    }
    const row = target.closest<HTMLElement>("[data-file]");
    if (!row) return;
    const key = row.dataset.file!;
    const file = this.drawnFiles.get(key);
    if (!file) return;
    const open = !this.opened.has(key);
    if (open) this.opened.add(key);
    else this.opened.delete(key);
    row.setAttribute("aria-expanded", String(open));
    const item = row.parentElement!;
    const inner = item.querySelector<HTMLElement>(".cf-fold-inner")!;
    if (open && !inner.innerHTML.trim()) {
      inner.innerHTML = this.fold(file, this.grouping === "talk");
      this.readLines(key);
    }
    // Measured shut before it opens, so it is seen to open.
    void item.offsetHeight;
    item.classList.toggle("open", open);
    // What is shown is no longer what was written: the next reading that
    // differs draws it with the file as it stands now.
    this.written = "";
  }
}

function kept<T extends string>(key: string, among: readonly T[], otherwise: T): T {
  try {
    const value = localStorage.getItem(key) as T | null;
    return value && among.includes(value) ? value : otherwise;
  } catch {
    return otherwise;
  }
}

function keep(key: string, value: string): void {
  try {
    localStorage.setItem(key, value);
  } catch {
    // Kept for this visit only.
  }
}
