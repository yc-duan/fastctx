// The histories a place shows (`world-history.md`), as a shelf beside a
// sheet: the shelf lists their documents (`./shelf`), the sheet shows the
// one chosen, read or written (`./sheet`). Wide enough, the place holds
// both side by side; a narrow one, as a conversation's side mostly is,
// holds one at a time: a row pressed steps in to its sheet, whose head
// leads back to the shelf, as back does however it is asked for
// (`../app/back`). A project's page and a conversation's side show theirs
// with it, the same in both.

import { arrive } from "../app/arrive";
import { layerOpened, type Layer } from "../app/back";
import type { Confirm } from "../app/confirm";
import { waiting } from "../app/waiting";
import { escape } from "../conversation/prose";
import type { HistoryAuthor, HistoryCatalog, HistoryDocument, HistoryRevision } from "../world/history";
import { HistorySheet } from "./sheet";
import { HistoryShelf, listed, type Chosen } from "./shelf";
import type { HistoryWords } from "./words";
import "./history.css";

/** One history shown, and how it is read and written. */
export interface HistorySource {
  id: string;
  /** What is said over its documents: a project's name, which leads to the
   *  project, or a name alone. */
  title?: { name: string; href?: string } | undefined;
  /** Follows its documents as they change, null where they cannot be read;
   *  returns how to stop. */
  watch(show: (catalog: HistoryCatalog | null) => void): () => void;
  read(name: string, version: number | null): Promise<HistoryDocument>;
  /** Saves the next version after `expected`, or a new document where it
   *  is null. */
  save(name: string, text: string, expected: number | null): Promise<HistoryRevision>;
  restore(name: string, version: number): Promise<HistoryRevision>;
  retire(name: string, expected: number): Promise<unknown>;
  remove(name: string, expected: number): Promise<unknown>;
}

export interface BrowserOptions {
  words: HistoryWords;
  close: string;
  /** The histories shown; a new document is written into the first. */
  histories: HistorySource[];
  confirm: Confirm;
  /** Who wrote a version, in the interface's words. */
  writer(author: HistoryAuthor): string;
  /** How long ago a moment was, short. */
  ago(at: Date): string;
  /** The document it opens on. */
  asked?: Chosen | null | undefined;
}

/** The narrowest it stands as a shelf beside a sheet. */
const TWO_PANES = 760;

const same = (a: Chosen | null, b: Chosen | null) => a?.history === b?.history && a?.name === b?.name;

export class HistoryBrowser {
  readonly element = document.createElement("div");
  private readonly shelf: HistoryShelf;
  private readonly sheet: HistorySheet;
  private readonly sized: ResizeObserver;
  private readonly stops: (() => void)[];
  /** Each history's documents: absent until answered, null where they
   *  cannot be read. */
  private readonly catalogs = new Map<string, HistoryCatalog | null>();
  private chosen: Chosen | null;
  /** The document chosen was the first there was, not one the user picked:
   *  it does not stand in the shelf's way once there is room for one only. */
  private first = false;
  /** A new document is being written, of this history. */
  private writing: string | null = null;
  private two = false;
  private open = false;
  /** The row of the document asked for is still to be brought into view:
   *  once, when the shelf next lists it. */
  private reveal: boolean;
  /** In a narrow place, back leads from the sheet to the shelf. */
  private readonly layer: Layer = { isOpen: () => this.stepped(), close: () => this.back() };

  constructor(private readonly options: BrowserOptions) {
    const { words, histories } = options;
    const main = histories[0]!;
    const source = (chosen: Chosen) => histories.find((one) => one.id === chosen.history) ?? main;
    this.chosen = options.asked ?? null;
    this.reveal = this.chosen !== null;
    this.shelf = new HistoryShelf(words, {
      choose: (chosen) => this.choose(chosen),
      begin: () => this.begin(),
      ago: options.ago,
      writer: options.writer,
    });
    this.sheet = new HistorySheet(words, options.close, {
      back: () => this.back(),
      read: (chosen, version) => source(chosen).read(chosen.name, version),
      save: (chosen, text, expected) => source(chosen).save(chosen.name, text, expected),
      restore: (chosen, version) => source(chosen).restore(chosen.name, version),
      retire: (chosen, expected, done) =>
        options.confirm.ask({ title: words.retireTitle(chosen.name), what: words.retireWhat, go: words.retire, gentle: true, act: () => source(chosen).retire(chosen.name, expected).then(() => undefined), done }),
      remove: (chosen, expected, done) =>
        options.confirm.ask({ title: words.removeTitle(chosen.name), what: words.removeWhat, go: words.remove, act: () => source(chosen).remove(chosen.name, expected).then(() => undefined), done }),
      begin: () => this.begin(),
      written: (chosen) => {
        this.writing = null;
        this.turn(chosen, false);
      },
      gone: (chosen) => {
        if (same(this.chosen, chosen)) this.turn(this.two ? this.firstListed(chosen) : null, true);
      },
      // A new one given up: the sheet turns back to what it showed.
      left: () => {
        this.writing = null;
        this.turn(this.two ? (this.chosen ?? this.firstListed()) : null, this.chosen ? this.first : true);
      },
      leaving: (then) => this.leaving(then),
      writer: options.writer,
      ago: options.ago,
    });
    this.element.className = "hb";
    this.element.dataset.panes = "one";
    const divide = document.createElement("div");
    divide.className = "hb-divide";
    divide.setAttribute("aria-hidden", "true");
    this.element.append(this.shelf.element, divide, this.sheet.element);
    if (this.chosen) this.sheet.show(this.chosen);
    this.stage(false);
    this.sized = new ResizeObserver(() => this.panes());
    this.sized.observe(this.element);
    this.stops = histories.map((history) =>
      history.watch((catalog) => {
        this.catalogs.set(history.id, catalog);
        this.settle();
      }),
    );
    this.drawShelf();
  }

  /** Reads a document of the histories shown, in its sheet, its row
   *  brought into the shelf's view. */
  read(chosen: Chosen): void {
    this.choose(chosen);
    this.reveal = true;
    this.drawShelf();
  }

  /** It came back into view. */
  shown(): void {
    this.panes();
    this.sheet.seen();
    if (this.stepped()) layerOpened(this.layer);
  }

  leave(): void {
    this.sized.disconnect();
    for (const stop of this.stops) stop();
    this.sheet.leave();
  }

  /** Standing alone on its sheet, in view. */
  private stepped(): boolean {
    return this.open && this.element.isConnected && this.element.offsetParent !== null;
  }

  /** A shelf beside a sheet where the place is wide enough for both. */
  private panes(): void {
    const width = this.element.clientWidth;
    // Out of view it has no width, and is as it was.
    if (!width) return;
    const two = width >= TWO_PANES;
    if (two === this.two) return;
    this.two = two;
    this.element.dataset.panes = two ? "two" : "one";
    if (two && !this.chosen && !this.writing) this.turn(this.firstListed(), true);
    else if (!two && this.first && !this.writing) this.turn(null, false);
    else this.stage(false);
    this.drawShelf();
  }

  /** The first document listed, `but` aside; none where there is none. */
  private firstListed(but?: Chosen): Chosen | null {
    for (const history of this.options.histories) {
      const one = listed(this.catalogs.get(history.id)?.documents ?? []).find((document) => !but || but.history !== history.id || but.name !== document.name);
      if (one) return { history: history.id, name: one.name };
    }
    return null;
  }

  private any(): boolean {
    return this.options.histories.some((history) => (this.catalogs.get(history.id)?.documents.length ?? 0) > 0);
  }

  /** The histories were read, or changed: a document deleted for good gives
   *  way, the one read is told how it now stands, and a wide place with
   *  nothing chosen takes the first. */
  private settle(): void {
    const chosen = this.chosen;
    if (chosen && !this.writing) {
      const catalog = this.catalogs.get(chosen.history);
      const listed = catalog?.documents.find((one) => one.name === chosen.name);
      if (listed) this.sheet.stands(listed);
      else if (catalog?.deleted?.[chosen.name] !== undefined && !this.sheet.changed()) this.turn(this.two ? this.firstListed(chosen) : null, true);
    }
    if (!this.chosen && !this.writing) {
      if (this.two) this.turn(this.firstListed(), true);
      else this.sheet.clear(this.any());
    }
    this.drawShelf();
  }

  private drawShelf(): void {
    const { words, histories } = this.options;
    const main = histories[0]!;
    if (!this.catalogs.has(main.id)) return this.shelf.say(waiting({ label: words.reading, shape: "rows", rows: 5 }));
    if (this.catalogs.get(main.id) === null) return this.shelf.say(`<p class="quiet hb-empty">${escape(words.unreadable)}</p>`);
    this.shelf.draw(
      histories.map((history) => ({ id: history.id, title: history.title, documents: this.catalogs.get(history.id)?.documents ?? (this.catalogs.has(history.id) ? [] : null) })),
    );
    this.shelf.mark(this.writing ? null : this.chosen, this.reveal);
    this.reveal = false;
  }

  /** Does `then` once nothing unsaved stands in its way. */
  private leaving(then: () => void): void {
    if (!this.sheet.changed()) return then();
    const { words } = this.options;
    this.options.confirm.ask({ title: words.discardTitle, what: "", go: words.discard, act: async () => {}, done: then });
  }

  /** A row pressed: its document, on the sheet. */
  private choose(chosen: Chosen): void {
    if (same(this.chosen, chosen) && !this.writing && this.open === !this.two) return;
    this.leaving(() => {
      this.writing = null;
      this.turn(chosen, false);
    });
  }

  /** A new document, written on the sheet into the first history. */
  private begin(): void {
    this.leaving(() => {
      this.writing = this.options.histories[0]!.id;
      this.sheet.begin(this.writing);
      this.stage(true);
      this.drawShelf();
    });
  }

  /** Back to the shelf from a sheet standing alone. */
  private back(): void {
    this.leaving(() => {
      this.writing = null;
      this.turn(null, false);
    });
  }

  /** Turns the sheet to `chosen`, or to nothing: `first`, where it is the
   *  first there was and no one's choice. */
  private turn(chosen: Chosen | null, first: boolean): void {
    const moved = !same(this.chosen, chosen);
    this.chosen = chosen;
    this.first = first && chosen !== null;
    if (chosen) this.sheet.show(chosen);
    else this.sheet.clear(this.any());
    this.stage(moved);
    this.shelf.mark(chosen, false);
  }

  /** Which of the two a narrow place shows; stepping in, the sheet comes
   *  from the right, and back out, the shelf from the left. Side by side,
   *  another document on the sheet only fades in. */
  private stage(moved: boolean): void {
    const open = !this.two && (this.chosen !== null || this.writing !== null);
    if (open !== this.open) {
      this.open = open;
      this.element.toggleAttribute("data-open", open);
      if (!this.two && this.element.offsetParent !== null) arrive(open ? this.sheet.element : this.shelf.element, open ? "forward" : "back");
      if (open) layerOpened(this.layer);
    } else if (moved && this.two && this.chosen) arrive(this.sheet.element, "quiet");
  }
}
