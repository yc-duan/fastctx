// The histories a place shows (`world-history.md`), as a shelf beside a
// sheet: the shelf lists their documents (`./shelf`), the sheet shows the
// one chosen, read or written (`./sheet`). Wide enough, the place holds
// both side by side; a narrow one, as a conversation's side mostly is,
// holds one at a time: a row pressed steps in to its sheet, whose head
// leads back to the shelf, as back does however it is asked for
// (`../app/back`). A project's page and a conversation's side show theirs
// with it, the same in both.

import { arrive } from "../app/arrive";
import { layerOpened, layerStands, type Layer } from "../app/back";
import type { Confirm } from "../app/confirm";
import { exportNotes } from "./export";
import type { HistoryScope, HistoryAuthor, HistoryCatalog, HistoryDocument, HistoryRevision } from "../world/history";
import { draftsOf, keepDraft, takeDraft } from "./drafts";
import { HistorySheet } from "./sheet";
import { HistoryShelf, listed, type Chosen } from "./shelf";
import type { HistoryWords } from "./words";
import "./history.css";

/** One history shown, and how it is read and written. */
export interface HistorySource {
  scope: HistoryScope;
  /** Which of the histories shown it is. */
  id: string;
  /** Which history it is, wherever it is shown: what was written and left
   *  unsaved is kept under it (`./drafts`). */
  key: string;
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
  /** The document whose row is still to be brought into the shelf's view,
   *  once it is the one read and the shelf lists it. */
  private reveal: Chosen | null;
  /** In a narrow place, back leads from the sheet to the shelf. */
  private readonly layer: Layer = { isOpen: () => this.stepped(), close: () => this.back() };

  constructor(private readonly options: BrowserOptions) {
    const { words, histories } = options;
    const main = histories[0]!;
    const source = (chosen: Chosen) => histories.find((one) => one.id === chosen.history) ?? main;
    this.shelf = new HistoryShelf(words, {
      download: () => exportNotes(histories, this.chosen?.history),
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
      written: (chosen, version) => {
        this.writing = null;
        this.turn(chosen, false, version);
        this.drawShelf();
      },
      gone: (chosen) => {
        if (same(this.chosen, chosen)) this.turn(this.two ? this.firstListed(chosen) : null, true);
      },
      // A new one given up: the sheet turns back to what it showed.
      left: () => {
        this.writing = null;
        this.turn(this.two ? (this.chosen ?? this.firstListed()) : null, this.chosen ? this.first : true);
      },
      discard: (done) => options.confirm.ask({ title: words.discardTitle, what: "", go: words.discard, act: async () => {}, done }),
      freed: () => this.settle(),
      kept: (target) => {
        const draft = takeDraft(source(target).key, target.name);
        if (draft) queueMicrotask(() => this.drawShelf());
        return draft;
      },
      keep: (target, draft) => keepDraft(source(target).key, target.name, draft),
      writer: options.writer,
      ago: options.ago,
    });
    this.element.className = "hb";
    this.element.dataset.panes = "one";
    const divide = document.createElement("div");
    divide.className = "hb-divide";
    divide.setAttribute("aria-hidden", "true");
    this.element.append(this.shelf.element, divide, this.sheet.element);
    // It opens on the document asked for; with none asked, on what was
    // written here and left unsaved as its page was let go.
    const left = options.asked ? null : this.leftUnsaved();
    this.chosen = options.asked ?? (left?.name ? left : null);
    this.reveal = this.chosen;
    if (this.chosen) this.sheet.show(this.chosen);
    else if (left) {
      this.writing = left.history;
      this.sheet.begin(left.history);
    }
    this.stage(false);
    this.sized = new ResizeObserver(() => this.inView());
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
    this.reveal = chosen;
    this.choose(chosen);
    this.drawShelf();
  }

  /** It came back into view. */
  shown(): void {
    this.sheet.seen();
    this.inView();
  }

  /** In view, or of another size: it stands as its width has room for, a
   *  row still to be brought into view is, and back knows of a sheet
   *  standing alone. */
  private inView(): void {
    this.panes();
    if (this.reveal) this.drawShelf();
    if (this.stepped()) layerStands(this.layer);
  }

  /** Steps back from a sheet standing alone to the shelf; false where it
   *  is not on one. For what holds it and answers back itself. */
  stepBack(): boolean {
    if (!this.stepped()) return false;
    this.back();
    return true;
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

  /** A document of the histories shown whose fields were kept as its page
   *  was let go, a new one of the first history where its name is empty;
   *  none where nothing was kept. */
  private leftUnsaved(): Chosen | null {
    const { histories } = this.options;
    for (const history of histories) {
      const name = draftsOf(history.key).find((one) => one !== "");
      if (name !== undefined) return { history: history.id, name };
    }
    const main = histories[0]!;
    return draftsOf(main.key).includes("") ? { history: main.id, name: "" } : null;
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
    // The first there was gives the shelf its place back, unless it is
    // being written on: then it is the user's as one they picked is.
    else if (!two && this.first && !this.writing && !this.sheet.held()) this.turn(null, false);
    else {
      if (!two) this.first = false;
      this.stage(false);
    }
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
      const deleted = catalog?.deleted?.[chosen.name];
      if (listed) this.sheet.stands(listed);
      // Deleted for good and not written anew since: one read after that
      // version is another life of the name, which its history lists soon.
      // One being written on stays until its fields close.
      else if (deleted !== undefined && !this.sheet.after(deleted) && !this.sheet.held()) this.turn(this.two ? this.firstListed(chosen) : null, true);
    }
    if (!this.chosen && !this.writing) {
      if (this.two) this.turn(this.firstListed(), true);
      else this.sheet.clear(this.any());
    }
    this.drawShelf();
  }

  private drawShelf(): void {
    this.shelf.draw(
      this.options.histories.map((history) => {
        const catalog = this.catalogs.get(history.id);
        return { id: history.id, title: history.title, documents: catalog?.documents ?? null, unreadable: catalog === null, unsaved: draftsOf(history.key) };
      }),
    );
    const marked = this.writing ? null : this.chosen;
    // A row is brought into view once it is listed and the shelf is laid
    // out: until then it is still to be.
    const reveal = this.reveal !== null && same(this.reveal, marked) && this.shelf.element.offsetParent !== null;
    if (this.shelf.mark(marked, reveal) && reveal) this.reveal = null;
  }

  /** Does `then` once nothing unsaved stands in its way. */
  private leaving(then: () => void): void {
    this.sheet.free(then);
  }

  /** A row pressed: its document, on the sheet. */
  private choose(chosen: Chosen): void {
    if (same(this.chosen, chosen) && !this.writing) {
      // Picked now, whoever chose it first.
      this.first = false;
      return;
    }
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
   *  first there was and no one's choice; `known`, a version it is known
   *  to have. */
  private turn(chosen: Chosen | null, first: boolean, known = 0): void {
    const moved = !same(this.chosen, chosen);
    this.chosen = chosen;
    this.first = first && chosen !== null;
    if (chosen) this.sheet.show(chosen, known);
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
