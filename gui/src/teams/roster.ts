// A single scrolling list, shared by the sidebar, team card and detached
// card. The search and filter stay mounted while rows move underneath.
import { ActsMenu } from "../app/acts-menu";
import { redrawKeepingFocus } from "../app/focus";
import { morph } from "../app/morph";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { composing } from "../typing";
import { anchored, matches, revealAt, states, windowOf, type Facet, type Matches, type TeamModel } from "./model";
import type { TeamWords } from "./words";
import "../app/talk-menu.css";
import "./roster.css";

interface Options<T> extends TeamModel<T> {
  words: TeamWords;
  label: string;
  filterAt: number;
  render(item: T): string;
  held?(): boolean;
  painted?(visible: T[]): void;
}

const STEP = 54;

export class Roster<T> {
  readonly element = document.createElement("div");
  private readonly input: HTMLInputElement;
  private readonly filter: HTMLButtonElement;
  private readonly controls: HTMLElement;
  private readonly empty: HTMLElement;
  private readonly scroll: HTMLElement;
  private readonly track: HTMLElement;
  private readonly size: ResizeObserver;
  private menu: ActsMenu | null = null;
  private items: readonly T[] = [];
  private result: Matches<T>;
  private facet: Facet = "all";
  private painted = "";
  private range = "";
  private frame = 0;
  private pending: string | null = null;

  constructor(private readonly opts: Options<T>) {
    const { words } = opts;
    this.result = matches([], opts, "", "all");
    this.element.className = "roster";
    this.element.style.setProperty("--roster-step", STEP + "px");
    this.element.innerHTML = `<div class="roster-controls" hidden>
      <label class="roster-find">${glyph("search", 16)}<input type="search" autocomplete="off" spellcheck="false" aria-label="${escape(words.find)}" placeholder="${escape(words.find)}"></label>
      <button type="button" class="roster-filter" aria-haspopup="menu" aria-expanded="false"><span></span>${glyph("chevron", 14)}</button>
    </div>
    <div class="roster-scroll"><div class="roster-track" role="list" aria-label="${escape(opts.label)}"></div>
      <div class="roster-empty" hidden><span role="status">${escape(words.none)}</span><button type="button">${escape(words.reset)}</button></div>
    </div>`;
    this.input = this.element.querySelector("input")!;
    this.filter = this.element.querySelector<HTMLButtonElement>(".roster-filter")!;
    this.controls = this.element.querySelector<HTMLElement>(".roster-controls")!;
    this.empty = this.element.querySelector<HTMLElement>(".roster-empty")!;
    this.scroll = this.element.querySelector<HTMLElement>(".roster-scroll")!;
    this.track = this.element.querySelector<HTMLElement>(".roster-track")!;
    this.empty.querySelector("button")!.onclick = () => this.clear();
    this.input.addEventListener("input", () => this.filterRows(true));
    this.filter.onclick = () => this.choose();
    this.element.addEventListener("keydown", (event) => this.keydown(event));
    this.scroll.addEventListener("scroll", () => {
      if (!this.frame) this.frame = requestAnimationFrame(() => {
        this.frame = 0;
        this.draw();
      });
    }, { passive: true });
    this.size = new ResizeObserver(() => {
      if (!this.scroll.clientHeight) return;
      if (this.pending !== null) this.reveal(this.pending);
      this.draw();
    });
    this.size.observe(this.scroll);
  }

  show(items: readonly T[]): void {
    if (items === this.items) return this.repaint();
    this.items = items;
    this.filterRows(false);
  }

  /** The time or selected conversation changed, not the set or its order. */
  repaint(): void {
    this.range = "";
    this.draw();
  }

  reset(): void {
    this.menu?.close();
    this.facet = "all";
    this.input.value = "";
    this.pending = null;
    this.items = [];
    this.filterRows(true);
  }

  focusSearch(): void {
    this.input.focus({ preventScroll: true });
  }

  reveal(id: string, focus = false): void {
    if (!this.scroll.clientHeight) {
      this.pending = id;
      return;
    }
    this.pending = null;
    const find = () => this.result.rows.findIndex((item) => this.opts.key(item) === id);
    let at = find();
    if (at < 0 && this.filtered() && this.items.some((item) => this.opts.key(item) === id)) {
      this.clear();
      at = find();
    }
    if (at >= 0) this.go(at, focus);
  }

  leave(): void {
    this.size.disconnect();
    this.menu?.close();
    cancelAnimationFrame(this.frame);
  }

  private filtered(): boolean {
    return !!this.input.value || this.facet !== "all";
  }

  private clear(): void {
    this.facet = "all";
    this.input.value = "";
    this.filterRows(true);
  }

  private title(state: Facet): string {
    return this.opts.words.states[state] + "  " + this.result.counts[state];
  }

  private choose(): void {
    const facets: Facet[] = ["all", ...states.filter((state) => state === this.facet || this.result.counts[state] > 0)];
    const entries = facets.map((f) => ({ act: f, label: this.title(f), checked: f === this.facet }));
    this.menu ??= new ActsMenu();
    this.menu.open(this.filter, this.opts.words.filter, entries, (state) => {
      this.facet = state as Facet;
      this.filterRows(true);
    });
  }

  private filterRows(reset: boolean): void {
    if (reset) this.pending = null;
    if (this.opts.held?.()) return;
    const previous = this.result.rows;
    this.result = matches(this.items, this.opts, this.input.value, this.facet);
    const { rows } = this.result;
    const top = reset ? 0 : anchored(previous, rows, this.opts.key, this.scroll.scrollTop, STEP);
    this.controls.hidden = !this.filtered() && this.items.length < this.opts.filterAt && !this.controls.contains(document.activeElement);
    const label = this.title(this.facet);
    if (this.filter.title !== label) {
      this.filter.querySelector("span")!.textContent = label;
      this.filter.setAttribute("aria-label", this.opts.words.filter + ": " + label);
      this.filter.title = label;
    }
    this.filter.classList.toggle("selected", this.facet !== "all");
    this.empty.hidden = rows.length > 0 || !this.filtered();
    this.track.style.height = rows.length * STEP + "px";
    if (this.scroll.scrollTop !== top) this.scroll.scrollTop = top;
    this.repaint();
  }

  private draw(): void {
    if (this.opts.held?.()) return;
    const { rows } = this.result;
    const { first, end } = windowOf(rows.length, this.scroll.scrollTop, this.scroll.clientHeight, STEP);
    const range = first + ":" + end;
    if (range === this.range) return;
    this.range = range;
    const visible = rows.slice(first, end);
    const html = visible.map((item, index) => {
      const i = first + index;
      const key = escape(this.opts.key(item));
      return `<div role="listitem" data-key="${key}" aria-posinset="${i + 1}" aria-setsize="${rows.length}" style="top:${i * STEP}px">${this.opts.render(item)}</div>`;
    }).join("");
    if (this.painted !== html) {
      this.painted = html;
      redrawKeepingFocus(this.track, () => morph(this.track, html));
      this.opts.painted?.(visible);
    }
  }

  private go(index: number, focus: boolean): void {
    const top = revealAt(index, this.scroll.scrollTop, this.scroll.clientHeight, STEP);
    if (this.scroll.scrollTop !== top) this.scroll.scrollTop = top;
    this.draw();
    if (focus) {
      const entry = this.track.querySelector<HTMLElement>(`[aria-posinset="${index + 1}"]`);
      entry?.querySelector<HTMLElement>("a,button")?.focus({ preventScroll: true });
    }
  }

  private keydown(event: KeyboardEvent): void {
    if (event.metaKey || event.altKey || event.ctrlKey || composing(event) || this.opts.held?.()) return;
    if (event.key === "Escape" && this.filtered()) {
      event.preventDefault();
      event.stopPropagation();
      this.clear();
      return;
    }
    const length = this.result.rows.length;
    if (!length) return;
    const target = event.target as HTMLElement;
    const row = target.closest<HTMLElement>("[aria-posinset]");
    if (!row && (target !== this.input || event.key !== "ArrowDown")) return;
    const current = row ? Number(row.getAttribute("aria-posinset")) - 1 : -1;
    const step = Math.max(1, Math.floor(this.scroll.clientHeight / STEP));
    const keys: Record<string, number> = {
      ArrowDown: current + 1, ArrowUp: current - 1, PageDown: current + step, PageUp: current - step, Home: 0, End: length - 1,
    };
    if (!Object.hasOwn(keys, event.key)) return;
    event.preventDefault();
    event.stopPropagation();
    if (keys[event.key] < 0 && !this.controls.hidden) this.focusSearch();
    else this.go(Math.min(length - 1, Math.max(0, keys[event.key])), true);
  }
}
