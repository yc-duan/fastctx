import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Collection, Overview } from "../world/memories";
import { activity, chapters, type Chapter } from "./activity";
import { agentCards } from "./agent-cards";
import { ActivityPages } from "./activity-pages";
import { controls, legacyMemory } from "./controls";
import { firstUse, migration, phase } from "./migration";
import { icon, type Words } from "./shared";
import { dreamPanel, overrides } from "./schedule";
import "./memory.css";
import "./desk.css";
import "./archive.css";

export function structure(t: Words): string {
  return `<div class="mem-account"></div>
    <div class="mem-alerts"><div class="mem-problem mem-error" role="alert"></div>
      <div class="mem-result" role="status"></div></div>
    <div class="mem-navigation">
      <nav class="mem-chapters segmented" role="tablist" aria-label="${t("记忆视图", "Memory views")}"></nav>
    </div>
    <div class="mem-introductory"></div>
    <div class="mem-process"></div>
    <section class="mem-options" id="mem-config">
      <div class="mem-controls"></div>
      <div class="mem-overrides"></div>
      <div class="mem-classic"></div>
      <div class="mem-classic-error mem-error" role="alert"></div>
    </section>
    <section class="mem-dream" id="mem-dream"></section>
    <section class="mem-agents" id="mem-agents"></section>
    <section class="mem-activity" id="mem-activity"></section>
    <section class="mem-book" id="mem-archive">
      <div class="mem-directory">
        <div class="mem-head mem-toolbar">
          <button type="button" data-mem="project" class="mem-project" aria-haspopup="menu" disabled></button>
          <span class="mem-count"></span>
          ${icon("add", "plus", t("添加记忆", "Add a memory"), true)}
          ${icon("book-menu", "more", t("管理记忆", "Manage memories"), true)}
        </div>
        <div class="mem-finding">
          <label class="mem-search">${glyph("search", 18)}<input type="search" placeholder="${t("搜索记忆", "Search memories")}" aria-label="${t("搜索记忆", "Search memories")}"></label>
          <button type="button" data-mem="filter" aria-haspopup="menu" class="mem-action"></button>
        </div>
        <div class="mem-scan" role="status"></div>
        <div class="mem-entries scroller"></div>
        <div class="mem-pages"></div>
      </div>
      <div class="mem-reader"></div>
    </section>`;
}

/** Keep focus, expanded usage and scroll position through status reports.
 *  An archive revocation must also remove the hidden chapter's contents. */
export class Desk {
  chapter: Chapter = "archive";
  readonly pages = new ActivityPages();
  private last = new Map<string, string>();

  constructor(
    private readonly root: HTMLElement,
    private readonly t: Words,
    private readonly supported: boolean,
  ) {}

  private put(selector: string, html: string): void {
    const pane = this.root.querySelector<HTMLElement>(selector)!;
    if (this.last.get(selector) === html) return;
    const expanded = new Set(Array.from(pane.querySelectorAll<HTMLDetailsElement>("details[open]"),
      (item) => item.dataset.keep ?? item.className));
    const focused = document.activeElement;
    const old = focused instanceof HTMLElement && pane.contains(focused) ? focused : null;
    const summary = old?.closest("summary")?.parentElement?.dataset.keep;
    const list = pane.querySelector<HTMLElement>(".ma-scroll");
    const strip = pane.querySelector<HTMLElement>(".ma-days");
    const top = list?.scrollTop ?? 0;
    const left = strip?.scrollLeft ?? 0;
    pane.innerHTML = html;
    this.last.set(selector, html);
    for (const item of pane.querySelectorAll("details")) {
      if (expanded.has(item.dataset.keep ?? item.className)) item.open = true;
      if (summary && summary === item.dataset.keep) item.querySelector("summary")?.focus({ preventScroll: true });
    }
    const next = pane.querySelector<HTMLElement>(".ma-scroll");
    if (next && next.dataset.position === list?.dataset.position) next.scrollTop = top;
    const days = pane.querySelector<HTMLElement>(".ma-days");
    if (days) {
      days.scrollLeft = left;
      const chosen = days.querySelector<HTMLElement>("[aria-current]");
      if (chosen && list?.dataset.position !== next?.dataset.position) {
        const rect = chosen.getBoundingClientRect();
        const edge = days.getBoundingClientRect();
        if (rect.left < edge.left) days.scrollLeft += rect.left - edge.left;
        else if (rect.right > edge.right) days.scrollLeft += rect.right - edge.right;
      }
    }
    if (old?.dataset.mem) {
      const same = Array.from(pane.querySelectorAll<HTMLElement>("[data-mem]")).find(
        (e) => e.dataset.mem === old.dataset.mem && e.dataset.go === old.dataset.go && e.dataset.id === old.dataset.id,
      );
      same?.focus({ preventScroll: true });
    }
  }

  turn(chapter: Chapter): void {
    this.chapter = chapter;
    this.root.dataset.chapter = chapter;
  }

  paint(view: Overview | null, book: Collection | null, offline: boolean, saving: boolean, online: string[]): void {
    const { t, root } = this;
    const kind = !this.supported ? "old" : phase(view);
    if (root.dataset.phase === "working" && kind === "library") this.turn("agents");
    root.dataset.phase = kind;
    root.dataset.chapter = this.chapter;
    const library = kind === "library";
    if (!view) this.pages.reset();
    const working = kind === "working";
    const intro = this.supported && !working && !library;
    this.put(".mem-introductory", intro ? firstUse(view, t, saving) : "");
    this.put(".mem-process", working ? migration(view!, t, offline, saving) : "");
    this.put(".mem-controls", kind === "old" ? legacyMemory(t) : working || (library && this.chapter === "config")
      ? controls(t, view, offline, saving) : "");
    this.put(".mem-dream", library && this.chapter === "dream" ? dreamPanel(view!, t, online, saving) : "");
    this.put(".mem-overrides", library && this.chapter === "config" ? overrides(view!, t, saving) : "");
    this.put(".mem-chapters", library ? chapters(t, this.chapter) : "");
    const nav = root.querySelector<HTMLElement>(".mem-navigation")!;
    nav.hidden = !library;
    this.put(".mem-agents", library && this.chapter === "agents" ? agentCards(view!, online, t) : "");
    this.put(".mem-activity", working || (library && this.chapter === "activity") ? activity(view!, book, t, working, offline, this.pages) : "");
    root.classList.toggle("shows-classic", kind === "old" || !!view?.intake?.used_classic);
    for (const chapter of ["archive", "agents", "activity", "dream", "config"]) {
      const panel = root.querySelector<HTMLElement>(`#mem-${chapter}`)!;
      panel.hidden = library ? chapter !== this.chapter : chapter === "archive" || chapter === "agents" || chapter === "dream";
      panel.classList.toggle("scroller", library && chapter !== "archive");
      if (library) {
        panel.setAttribute("role", "tabpanel");
        panel.setAttribute("aria-labelledby", `mem-tab-${chapter}`);
      } else {
        panel.removeAttribute("role");
        panel.removeAttribute("aria-labelledby");
      }
    }
  }

  message(text: string) {
    this.root.querySelector<HTMLElement>(".mem-result")!.innerHTML = escape(text);
  }
}
