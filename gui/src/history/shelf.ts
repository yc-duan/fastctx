// The documents of the histories shown, as a shelf (`./browser`): a box
// that finds them by their names and what they cover, with the way to write
// a new one at its end; then each history's documents, one to a row, its
// name beside when it last changed over what it covers, the latest changed
// first and those taken down after the rest. A history the place does not
// already name says whose it is over its rows. The row of the document read
// is washed whole.

import { waiting } from "../app/waiting";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { factRow } from "../design/fact-row";
import type { HistoryAuthor, HistoryRevision } from "../world/history";
import type { HistoryWords } from "./words";

/** One history on the shelf. */
export interface ShelfHistory {
  id: string;
  /** What is said over its documents: a project's name, which leads to the
   *  project, or a name alone. */
  title?: { name: string; href?: string } | undefined;
  /** Its documents, each one's newest version; null until they are read,
   *  and where they cannot be. */
  documents: HistoryRevision[] | null;
  unreadable: boolean;
  /** The documents written on and left unsaved as their page was let go
   *  (`./drafts`). */
  unsaved: string[];
}

/** A document of one of the histories shown. */
export interface Chosen {
  history: string;
  name: string;
}

export interface ShelfSeams {
  choose(chosen: Chosen): void;
  download(): void;
  /** Begins a new document; absent where none is written here. */
  begin?: (() => void) | undefined;
  /** How long ago a moment was, short. */
  ago(at: Date): string;
  /** Who wrote a version, in the interface's words. */
  writer(author: HistoryAuthor): string;
}

const keyOf = (chosen: Chosen) => `${chosen.history}\n${chosen.name}`;

/** Whether `said` holds every word of `query`, case aside. An empty query
 *  finds anything. */
function holds(said: string, query: string): boolean {
  const lower = said.toLowerCase();
  return query.toLowerCase().split(/\s+/).filter(Boolean).every((word) => lower.includes(word));
}

/** A history's documents in the order they are listed. */
export function listed(documents: HistoryRevision[]): HistoryRevision[] {
  return [...documents].sort((a, b) => Number(a.retired === true) - Number(b.retired === true) || Date.parse(b.author.at) - Date.parse(a.author.at));
}

export class HistoryShelf {
  readonly element = document.createElement("div");
  private readonly list = document.createElement("div");
  private readonly box: HTMLInputElement;
  private drawn = "";
  private marked: string | null = null;

  constructor(
    private readonly words: HistoryWords,
    private readonly seams: ShelfSeams,
  ) {
    this.element.className = "hb-shelf";
    const begin = seams.begin ? `<button class="icon-button hb-new" type="button" data-hb-new aria-label="${escape(words.newDocument)}" title="${escape(words.newDocument)}">${glyph("plus", 18)}</button>` : "";
    this.element.innerHTML = `<div class="hb-find"><label class="focus-search hb-search">${glyph("search", 16)}<input class="focus-filter" type="search" placeholder="${escape(words.find)}" aria-label="${escape(words.find)}" autocomplete="off" spellcheck="false"></label><button type="button" class="icon-button hb-download" data-hb-download aria-label="${escape(words.export)}" title="${escape(words.export)}">${glyph("save", 17)}</button>${begin}</div>`;
    this.list.className = "hb-list scroller";
    this.element.append(this.list);
    this.box = this.element.querySelector<HTMLInputElement>(".focus-filter")!;
    this.box.addEventListener("input", () => this.filter());
    this.element.addEventListener("click", (event) => {
      const target = event.target as HTMLElement;
      if (target.closest("[data-hb-download]")) return seams.download();
      if (target.closest("[data-hb-new]")) return seams.begin?.();
      const key = target.closest<HTMLElement>("[data-hb-row]")?.dataset.hbRow;
      if (key === undefined) return;
      const at = key.indexOf("\n");
      seams.choose({ history: key.slice(0, at), name: key.slice(at + 1) });
    });
  }

  /** The histories as they now stand: each under its own state, so one
   *  that cannot be read does not hide another that can. Until any is
   *  answered the list waits whole. */
  draw(histories: ShelfHistory[]): void {
    const { words } = this;
    const html = histories.every((one) => one.documents === null && !one.unreadable)
      ? waiting({ label: words.reading, shape: "rows", rows: 5 })
      : histories
          .map((history, index) => {
            const documents = history.documents ?? [];
            // A history after the first is listed only where it holds any,
            // or cannot be read.
            if (index > 0 && !documents.length && !history.unreadable) return "";
            // How many, where there are any; an empty one is said to be so.
            const count = documents.length ? [`<span>${escape(words.count(documents.length))}</span>`] : [];
            const title = history.title;
            const named = !title ? [] : [title.href ? `<a href="${escape(title.href)}">${escape(title.name)}</a>` : `<span>${escape(title.name)}</span>`];
            const facts = [...named, ...count];
            const head = facts.length ? `<p class="hb-of">${factRow(facts)}</p>` : "";
            const none = history.unreadable ? words.unreadable : history.documents === null ? words.reading : words.noDocuments;
            const rows = documents.length ? `<ul class="hb-rows">${listed(documents).map((one) => this.row(history.id, one, history.unsaved.includes(one.name))).join("")}</ul>` : `<p class="quiet hb-empty">${escape(none)}</p>`;
            return `<section class="hb-group" data-hb-history="${escape(history.id)}">${head}${rows}</section>`;
          })
          .join("") + `<p class="quiet hb-none" hidden>${escape(words.noneFound)}</p>`;
    if (html === this.drawn) return;
    this.drawn = html;
    this.list.innerHTML = html;
    this.filter();
    this.paint();
  }

  /** Marks the row of the document read, none where none is; `reveal`
   *  brings it into the list's view. Whether its row is listed. */
  mark(chosen: Chosen | null, reveal: boolean): boolean {
    this.marked = chosen ? keyOf(chosen) : null;
    this.paint();
    const row = this.current();
    if (reveal) row?.scrollIntoView({ block: "nearest" });
    return row !== null;
  }

  private current(): HTMLElement | null {
    for (const row of this.list.querySelectorAll<HTMLElement>("[data-hb-row]")) if (row.dataset.hbRow === this.marked) return row;
    return null;
  }

  private paint(): void {
    for (const row of this.list.querySelectorAll<HTMLElement>("[data-hb-row]")) {
      if (row.dataset.hbRow === this.marked) row.setAttribute("aria-current", "true");
      else row.removeAttribute("aria-current");
    }
  }

  private row(history: string, one: HistoryRevision, unsaved: boolean): string {
    const { words, seams } = this;
    const when = seams.ago(new Date(one.author.at));
    // Who changed it last, and all of what it covers, where the pointer rests.
    const title = `${words.changed(seams.writer(one.author), when)}\n${one.description}`;
    return `<li${one.retired ? ' class="retired"' : ""} data-hb-find="${escape(`${one.name} ${one.description}`)}"><button class="hb-row" type="button" data-hb-row="${escape(keyOf({ history, name: one.name }))}" title="${escape(title)}"><span class="hb-row-line"><span class="hb-row-name">${escape(one.name)}</span>${one.retired ? `<span class="tag">${escape(words.retired)}</span>` : ""}${unsaved ? `<span class="tag">${escape(words.unsaved)}</span>` : ""}<span class="hb-row-when">${escape(when)}</span></span><span class="hb-row-about">${escape(one.description)}</span></button></li>`;
  }

  /** Shows only the rows the box finds; a history none of whose rows is
   *  found goes with them, and where none is found at all that is said. */
  private filter(): void {
    const query = this.box.value;
    let found = 0;
    let rows = 0;
    for (const group of this.list.querySelectorAll<HTMLElement>(".hb-group")) {
      let shown = 0;
      const all = group.querySelectorAll<HTMLElement>("li[data-hb-find]");
      for (const row of all) {
        const holding = holds(row.dataset.hbFind ?? "", query);
        row.hidden = !holding;
        if (holding) shown += 1;
      }
      rows += all.length;
      found += shown;
      group.hidden = all.length > 0 && shown === 0;
    }
    const none = this.list.querySelector<HTMLElement>(".hb-none");
    if (none) none.hidden = rows === 0 || found > 0;
  }
}
