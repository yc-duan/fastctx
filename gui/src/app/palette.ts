// The command palette, Ctrl+K: one place to go anywhere in the World and
// to do what is done often. Typing narrows the list to what contains the
// words typed, in order; the arrow keys choose and Enter goes.

import { leave, leaving, stay } from "./leave";
import { glyph } from "../conversation/glyphs";
import { onShade, watchShade } from "./shade-press";
import { escape } from "../conversation/prose";
import type { PaletteWords } from "./words";
import { composing } from "../typing";
import { inEditor } from "../world/editor";

export interface PaletteItem {
  group: string;
  label: string;
  /** Smaller text beside the label: where, what. */
  note?: string;
  /** Stable identifiers are searchable without crowding the visible row. */
  match?: string;
  run(): void;
}

export interface PaletteOptions {
  words: PaletteWords;
  beforeOpen(): void;
  /** Network and access state used to produce the available actions. */
  scope(): string;
  /** Everything that can be chosen now. */
  items(): PaletteItem[];
}

/** A page more than the visible results. Load another only when the reader
 *  approaches the end or steps past it with the keyboard. */
const BATCH = 60;

export class Palette {
  private readonly dialog: HTMLDialogElement;
  private readonly input: HTMLInputElement;
  private readonly list: HTMLElement;
  private shown: PaletteItem[] = [];
  private chosen = 0;
  private scope = "";
  private marked: HTMLElement | null = null;
  /** Half-open range currently rendered. Wrapping from the top does
   *  not require mounting every earlier colleague. */
  private first = 0;
  private drawn = 0;
  private catalog: { item: PaletteItem; text: string }[] = [];

  constructor(private readonly options: PaletteOptions) {
    const { words } = options;
    this.dialog = document.createElement("dialog");
    this.dialog.className = "sheet palette";
    this.dialog.setAttribute("aria-label", words.placeholder);
    this.dialog.innerHTML = `
      <div class="sheet-body palette-body">
        <div class="palette-search">${glyph("search", 18)}
        <input class="palette-input" type="text" autocomplete="off" spellcheck="false" placeholder="${escape(words.placeholder)}" aria-label="${escape(words.placeholder)}" role="combobox" aria-expanded="true" aria-controls="palette-list" aria-autocomplete="list" enterkeyhint="go">
        <button type="button" class="icon-button sheet-close" aria-label="${escape(words.close)}">${glyph("close",18)}</button></div>
        <ul class="palette-list" id="palette-list" role="listbox"></ul>
        <p class="palette-hint">${escape(words.hint)}</p>
      </div>`;
    document.body.append(this.dialog);
    this.input = this.dialog.querySelector<HTMLInputElement>(".palette-input")!;
    this.list = this.dialog.querySelector<HTMLElement>(".palette-list")!;
    this.dialog.querySelector(".sheet-close")!.addEventListener("click", () => this.close());
    this.list.addEventListener("scroll", () => {
      if (this.first && this.list.scrollTop < this.list.clientHeight) this.earlier();
      else if (this.drawn < this.shown.length && this.list.scrollHeight - this.list.scrollTop < 2 * this.list.clientHeight) {
        this.more(this.drawn + BATCH);
      }
    }, { passive: true });
    this.dialog.addEventListener("close", () => {
      if (this.dialog.open) return;
      this.catalog = [];
      this.shown = [];
      this.first = this.drawn = 0;
      this.list.replaceChildren();
      this.marked = null;
    });
    watchShade(this.dialog);
    // Escape closes it as a click outside does, going as it came.
    this.dialog.addEventListener("cancel", (event) => {
      event.preventDefault();
      this.close();
    });
    this.dialog.addEventListener("click", (event) => {
      if (onShade(this.dialog, event)) this.close();
      const item = (event.target as HTMLElement).closest<HTMLElement>("[data-index]");
      if (item) this.run(Number(item.dataset.index));
    });
    this.input.addEventListener("input", () => {
      this.chosen = 0;
      this.draw();
    });
    this.input.addEventListener("keydown", (event) => {
      if (composing(event)) return;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        event.preventDefault();
        const step = event.key === "ArrowDown" ? 1 : -1;
        this.chosen = (this.chosen + step + this.shown.length) % Math.max(1, this.shown.length);
        this.mark();
      } else if (event.key === "Enter") {
        event.preventDefault();
        this.run(this.chosen);
      }
    });
    addEventListener("keydown", (event) => {
      // A managed machine's one page has nowhere else to go.
      if (inEditor() || document.querySelector(".shell.alone")) return;
      if ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "k") {
        event.preventDefault();
        if (this.dialog.open && !leaving(this.dialog)) this.close();
        else this.open();
      }
    });
  }

  /** Invalidate an open list when the underlying login or workbench
   *  changed. A selected index must never dispatch a different action. */
  invalidate(): void {
    if (this.dialog.open && this.scope !== this.options.scope()) this.dialog.close();
  }

  open(): void {
    if (document.querySelector("dialog[open]:not(.palette), .shell.alone")) return;
    this.options.beforeOpen();
    this.scope = this.options.scope();
    stay(this.dialog);
    this.catalog = this.options.items().map((item) => ({
      item, text: `${item.label} ${item.note ?? ""} ${item.match ?? ""} ${item.group}`.toLowerCase(),
    }));
    this.input.value = "";
    this.chosen = 0;
    this.draw();
    if (!this.dialog.open) this.dialog.showModal();
    this.input.focus({ preventScroll: true });
  }

  private draw(): void {
    this.marked = null;
    this.first = this.drawn = 0;
    this.list.scrollTop = 0;
    const words = this.input.value.trim().toLowerCase().split(/\s+/).filter(Boolean);
    this.shown = this.catalog.filter(({ text }) => words.every((word) => text.includes(word))).map(({ item }) => item);
    if (!this.shown.length) {
      this.list.innerHTML = `<li class="palette-nothing">${escape(this.options.words.nothing)}</li>`;
      this.input.removeAttribute("aria-activedescendant");
      return;
    }
    this.batch(0);
    this.mark();
  }

  private batch(first: number): void {
    this.marked = null;
    this.first = first;
    this.drawn = Math.min(this.shown.length, first + BATCH);
    this.list.innerHTML = this.entries(first, this.drawn, "");
  }

  private entries(start: number, end: number, group: string): string {
    let html = "";
    for (let index = start; index < end; index += 1) {
      const item = this.shown[index]!;
      if (item.group !== group) html += `<li class="palette-group" role="presentation">${escape(item.group)}</li>`;
      group = item.group;
      const label = [item.label, item.note].filter(Boolean).join(" ");
      html += `<li class="palette-item" role="option" aria-label="${escape(label)}" aria-selected="false" aria-posinset="${index + 1}" aria-setsize="${this.shown.length}" id="palette-item-${index}" data-index="${index}"><span class="palette-label">${escape(item.label)}</span>${item.note ? `<span class="palette-note">${escape(item.note)}</span>` : ""}</li>`;
    }
    return html;
  }

  private more(until: number): void {
    const end = Math.min(until, this.shown.length);
    if (end <= this.drawn) return;
    const group = this.shown[this.drawn - 1]?.group ?? "";
    this.list.insertAdjacentHTML("beforeend", this.entries(this.drawn, end, group));
    this.drawn = end;
  }

  /** Preserve both the selected element and the reader's scroll position. */
  private earlier(): void {
    const start = Math.max(0, this.first - BATCH);
    if (start === this.first) return;
    const { scrollHeight, scrollTop } = this.list;
    if (this.shown[this.first - 1]?.group === this.shown[this.first]?.group) {
      this.list.firstElementChild?.remove();
    }
    this.list.insertAdjacentHTML("afterbegin", this.entries(start, this.first, ""));
    this.first = start;
    this.list.scrollTop = scrollTop + (this.list.scrollHeight - scrollHeight);
  }

  private mark(): void {
    if (this.chosen === 0 && this.first > 0) this.batch(0);
    else if (this.chosen < this.first) this.earlier();
    else if (this.chosen >= this.drawn + BATCH) this.batch(this.chosen + 1 - BATCH);
    else if (this.chosen >= this.drawn) this.more(this.drawn + BATCH);
    const element = this.list.querySelector<HTMLElement>(`[data-index="${this.chosen}"]`);
    if (this.marked !== element) {
      this.marked?.classList.remove("chosen");
      this.marked?.setAttribute("aria-selected", "false");
      element?.classList.add("chosen");
      element?.setAttribute("aria-selected", "true");
      this.marked = element;
    }
    if (element) {
      element.scrollIntoView({ block: "nearest" });
      this.input.setAttribute("aria-activedescendant", element.id);
    }
  }

  private run(index: number): void {
    this.invalidate();
    const item = this.shown[index];
    if (!item || leaving(this.dialog) || !this.dialog.open) return;
    // A choice may itself open a modal or move focus to a conversation.
    this.dialog.close();
    item.run();
  }

  /** Goes as a sheet does (`sheet.css`). */
  private close(): void {
    const body = this.dialog.querySelector(".sheet-body");
    if (this.dialog.open) leave(this.dialog, () => this.dialog.close(), { as: "sheet-leaving", ...(body ? { moving: body } : {}) });
  }
}
