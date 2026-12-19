// A project's overview, on one screen: what waits for the user, the work
// in it drawn as each conversation's way with the machines it stands on
// (`hub-view.ts`); what it keeps, as its record has it; and its history
// (`world-history.md`), a shelf beside a sheet (`../history/browser`). Each
// is a view of the page, chosen above it. Its "⋯" shares it and hands it
// on, where the reader may (`../app/project-acts.ts`). What it keeps stands
// side by side where there is room, each column scrolling on its own. Like
// the front page, every line is the World's record, nothing summarised.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { factRow } from "../design/fact-row";
import { redrawKeepingFocus } from "../app/focus";
import type { Address } from "../world/events";
import type { MapView, ProjectRecord, ResidentNow, WorldWho, Writer } from "../world/world";
import type { HomeWords } from "../home/words";
import type { ProjectWords } from "./words";
import { agentName } from "../world/names";
import { HistoryBrowser, type BrowserOptions } from "../history/browser";
import { hubOf, routeOf, type Station } from "./hub-model";
import { ProjectPlans } from "./plans";
import type { PlanAccount } from "../world/plan";
import { waiting } from "../app/waiting";
import { hubPicture, type HubViewOptions } from "./hub-view";
import "./hub.css";
import { morph } from "../app/morph";

export interface ProjectOptions {
  words: ProjectWords;
  home: HomeWords;
  /** Who a conversation is with, where it has no name of its own. */
  someone(r: ResidentNow): string;
  town: string;
  head(title: string, actions?: string): string;
  /** What the actions here are called. */
  newTalk: string;
  edit: string;
  begin(town: string): void;
  /** Opens the form for the next version of its record. */
  revise(town: string, record: ProjectRecord): void;
  link(address: Address): string;
  /** The project's "⋯": whether it has anything for the reader, opening
   *  it, and whose the project is where it is another's. */
  more?: { label: string; shown(town: string): boolean; open(town: string, name: string, anchor: HTMLElement): void; sharedBy(town: string): string | null };
  /** What the view of its history is called. */
  notes: string;
  /** The view it opens on, where the address asks for one. */
  asked?: View | undefined;
  /** A machine's own page. */
  machineLink(machine: string): string;
  devices: HubViewOptions["devices"];
  planAccount?: (address: Address) => PlanAccount | null;
}

type Tab = "instructions" | "description" | "places";
/** The page's views: the work now, drawn; what the project keeps; and its
 *  history. */
export type View = "now" | "reference" | "notes";

/** The view a project was last read in on this device: the work now,
 *  unless another was asked for. */
function storedView(town: string): View {
  try {
    const kept = localStorage.getItem(`project-view:${town}`);
    return kept === "reference" || kept === "notes" ? kept : "now";
  } catch {
    return "now";
  }
}

function keepView(town: string, view: View): void {
  try {
    if (view !== "now") localStorage.setItem(`project-view:${town}`, view);
    else localStorage.removeItem(`project-view:${town}`);
  } catch {
    // Not kept: the project opens on its work now next time.
  }
}

export class ProjectPage {
  readonly element: HTMLElement;
  private title: HTMLElement;
  private intro: HTMLElement;
  private tabs: HTMLElement;
  private board: HTMLElement;
  /** Where its history stands, in place of the board. */
  private notesPlace: HTMLElement;
  /** Its history, while it is offered. */
  private notes: HistoryBrowser | null = null;
  /** The view asked for; the work now is shown in the history's place
   *  while there is none. */
  private view: View;
  private record: ProjectRecord | null = null;
  private drawn = "";
  private reference: MapView | null = null;
  private shared: string | null = null;
  private readonly watching: ProjectPlans | null;
  private unavailable: ReadonlySet<string> = new Set();
  private last: { map: MapView; who: WorldWho; now: Date } | null = null;
  /** Each conversation's plan as last read, by `resident@machine`. */
  private plans: ReadonlyMap<string, Station[] | null> = new Map();

  constructor(private readonly options: ProjectOptions) {
    this.element = document.createElement("div");
    this.element.className = "project-page";
    this.element.innerHTML = `
      ${options.head(
        `<h1 class="page-title"></h1>`,
        `<button class="text-button revise" type="button" disabled>${glyph("edit", 16)}<span>${escape(options.edit)}</span></button><button class="text-button begin-here" type="button">${glyph("plus", 16)}<span>${escape(options.newTalk)}</span></button>${options.more ? `<button class="icon-button project-more" type="button" aria-haspopup="menu" aria-expanded="false" aria-label="${escape(options.more.label)}" title="${escape(options.more.label)}" hidden>${glyph("more", 18)}</button>` : ""}`,
      )}
      <header class="project-intro"></header>
      <div class="tabs page-choices segmented" role="tablist"><button class="tab segment" type="button" role="tab" data-view="now">${escape(options.words.nowTab)}</button><button class="tab segment" type="button" role="tab" data-view="reference">${escape(options.words.referenceTab)}</button><button class="tab segment" type="button" role="tab" data-view="notes" hidden>${escape(options.notes)}</button></div>
      <div class="project-board" role="tabpanel"></div>
      <div class="project-notes" role="tabpanel" hidden></div>`;
    this.title = this.element.querySelector<HTMLElement>(".page-title")!;
    this.title.textContent = options.town;
    this.intro = this.element.querySelector<HTMLElement>(".project-intro")!;
    this.tabs = this.element.querySelector<HTMLElement>(".tabs")!;
    this.board = this.element.querySelector<HTMLElement>(".project-board")!;
    this.board.innerHTML = `<div class="ph-now">${waiting({label: options.words.overview,shape:"rows", rows:3})}</div><div class="ph-reference"></div>`;
    this.watching = options.planAccount ? new ProjectPlans(this.board, options.planAccount, (plans, missing) => {
      this.plans = plans;
      this.unavailable = missing;
      this.paint();
    }) : null;
    this.notesPlace = this.element.querySelector<HTMLElement>(".project-notes")!;
    this.view = options.asked ?? storedView(options.town);
    if (options.asked) keepView(options.town, options.asked);
    this.element.querySelector(".begin-here")!.addEventListener("click", () => options.begin(options.town));
    this.element.querySelector(".project-more")?.addEventListener("click", (event) => {
      options.more?.open(options.town, this.record?.name ?? options.town, event.currentTarget as HTMLElement);
    });
    this.element.querySelector(".revise")!.addEventListener("click", () => {
      if (this.record) options.revise(options.town, this.record);
    });
    this.tabs.addEventListener("keydown", (event) => {
      if (!["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
      const tabs = [...this.tabs.querySelectorAll<HTMLButtonElement>("button[data-view]:not([hidden])")];
      const at = tabs.findIndex((button) => button.getAttribute("aria-selected") === "true");
      const next = event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1 :
        (at + (event.key === "ArrowLeft" ? -1 : 1) + tabs.length) % tabs.length;
      event.preventDefault();
      tabs[next]?.click();
      tabs[next]?.focus();
    });
    this.tabs.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-view]");
      if (!button) return;
      this.view = button.dataset.view as View;
      keepView(options.town, this.view);
      this.choose();
    });
    // A conversation pointed at lights the machines its work stands on.
    const light = (event: Event, on: boolean) => {
      const row = (event.target as HTMLElement).closest<HTMLElement>(".ph-row");
      if (!row) return;
      const machines = (row.dataset.machines ?? "").split(" ");
      for (const place of this.board.querySelectorAll<HTMLElement>(".ph-place")) place.classList.toggle("lit", on && machines.includes(place.dataset.machine ?? ""));
    };
    this.board.addEventListener("click", (event) => {
      const target = event.target as HTMLElement;
      if (target.closest("a") || event.defaultPrevented) return;
      target.closest(".ph-row")?.querySelector<HTMLAnchorElement>(".ph-conversation")?.click();
    });
    this.board.addEventListener("pointerover", (event) => light(event, true));
    this.board.addEventListener("pointerout", (event) => light(event, false));
    this.board.addEventListener("focusin", (event) => light(event, true));
    this.board.addEventListener("focusout", (event) => light(event, false));
    this.choose();
  }

  /** The project's history, shown on a view of its own while it is
   *  offered: `browser`, how it is read and written; null once it is not. */
  showNotes(browser: BrowserOptions | null): void {
    if (!browser === !this.notes) return;
    this.notes?.leave();
    this.notes = browser ? new HistoryBrowser(browser) : null;
    this.notesPlace.replaceChildren(...(this.notes ? [this.notes.element] : []));
    this.tabs.querySelector<HTMLElement>("[data-view='notes']")!.hidden = !this.notes;
    this.choose();
  }

  leave(): void {
    this.watching?.close();
    this.notes?.leave();
    this.notes = null;
  }

  /** The plans of its conversations, read again. */
  showPlans(plans: ReadonlyMap<string, string | null>): void {
    this.plans = new Map([...plans].map(([key,source]) => [key, routeOf(source)]));
    this.paint();
  }

  update(map: MapView, who: WorldWho, now: Date): void {
    this.last = { map, who, now };
    this.record = map.record;
    this.element.querySelector<HTMLButtonElement>(".revise")!.disabled = false;
    const more = this.element.querySelector<HTMLButtonElement>(".project-more");
    if (more) more.hidden = !this.options.more?.shown(map.town);
    if (this.title.textContent !== map.record.name) this.title.textContent = map.record.name;
    this.paint();
  }

  reached(): void {
    this.intro.replaceChildren();
  }

  private paint(): void {
    const showing = this.board.dataset.view === "now" && !this.board.hidden;
    if (!this.last || !showing) {
      this.watching?.sync(false);
      if (this.last && this.board.dataset.view === "reference") this.showReference(this.last.map);
      return;
    }
    const {map, who, now} = this.last;
    const residents = who.machines.flatMap((machine) => machine.kind === "answered" ? machine.reply.residents : []);
    const jobs = who.machines.flatMap((machine) => machine.kind === "answered" ? machine.reply.jobs : []);
    const hub = hubOf(residents, jobs, map.record.machines, this.plans);
    const board = hubPicture(hub, map.town, this.hubView(now));
    if (board !== this.drawn) {
      this.drawn = board;
      const target = this.board.querySelector<HTMLElement>(".ph-now")!;
      redrawKeepingFocus(target, () => morph(target, board));
    }
    this.watching?.sync(true);
  }

  private showReference(map: MapView): void {
    const { words } = this.options;
    const record = map.record;
    const sharedBy = this.options.more?.sharedBy(map.town) ?? null;
    if (this.reference === map && this.shared === sharedBy) return;
    this.reference = map;
    this.shared = sharedBy;
    const facts = `<p class="project-facts">${factRow(
      [...record.machines, words.opened(this.writer(map.opened.by), map.opened.on, words.day(new Date(map.opened.at))), ...(sharedBy ? [sharedBy] : [])].map(escape),
    )}</p>`;
    const sections: [Tab, string, string][] = [
      [
        "instructions",
        words.instructions,
        record.what.trim()
          ? `<p class="project-instructions">${escape(record.what.trim())}</p>`
          : `<p class="quiet">${escape(words.noInstructions)}</p>`,
      ],
      [
        "description",
        words.standing,
        record.description?.trim()
          ? `<p class="project-instructions">${escape(record.description.trim())}</p>`
          : `<p class="quiet">${escape(words.noStanding)}</p>`,
      ],
      ["places", words.places, record.places.length ? this.places(map) : `<p class="quiet">${escape(words.noPlaces)}</p>`],
    ];
    const section = ([tab, title, body]: [Tab, string, string]) =>
      `<section class="home-section" data-tab="${tab}"><h2 class="section-title">${escape(title)}</h2>${body}</section>`;
    // What the project keeps: what it asks of everyone working in it on one
    // side, where its things are on the other.
    const first: Tab[] = ["instructions", "description"];
    const reference = `${facts}<div class="board-column">${sections
      .filter(([tab]) => first.includes(tab))
      .map(section)
      .join("")}</div><div class="board-column">${sections
      .filter(([tab]) => !first.includes(tab))
      .map(section)
      .join("")}</div>`;
    const target = this.board.querySelector<HTMLElement>(".ph-reference")!;
    redrawKeepingFocus(target, () => morph(target, reference));
  }

  private hubView(now: Date): HubViewOptions {
    const { words, home, someone, link, machineLink } = this.options;
    return { words, home, someone, link, machineLink, now, devices: this.options.devices, incomplete: this.unavailable };
  }

  /** The project could not be asked: said under its name, with what was
   *  last shown left as it was. */
  unreachable(why: string): void {
    this.intro.innerHTML = `<p class="project-facts unreachable">${escape(this.options.home.unreachable(why))}</p>`;
    this.drawn = "";
  }

  private choose(): void {
    const view = this.view === "notes" && !this.notes ? "now" : this.view;
    this.board.dataset.view = view;
    this.board.hidden = view === "notes";
    this.notesPlace.hidden = view !== "notes";
    for (const button of this.tabs.querySelectorAll<HTMLElement>("[data-view]")) {
      const chosen = button.dataset.view === view;
      button.classList.toggle("chosen", chosen);
      button.setAttribute("aria-selected", String(chosen));
      button.tabIndex = chosen ? 0 : -1;
    }
    this.paint();
    if (view === "notes") this.notes?.shown();
  }

  private writer(writer: Writer): string {
    if (writer.kind === "user") return this.options.words.you;
    if (writer.kind === "resident") return `${writer.address.resident} ${writer.address.machine}`;
    if (writer.kind === "page") return writer.page.page;
    if (writer.kind === "elsewhere") return this.options.words.elsewhere(writer.page);
    return agentName(writer.agent);
  }

  private places(map: MapView): string {
    return `<ul class="places">${map.record.places
      .map(
        (place) =>
          `<li class="place-line"><span class="place-what">${escape(place.what)}</span><span class="place-where"><span class="place-machine">${escape(place.machine)}</span><code>${escape(place.path)}</code></span></li>`,
      )
      .join("")}</ul>`;
  }
}
