// One document of a history, on a sheet (`./browser`): its name, then which
// version this is, who wrote it and when; under them the document as an
// editor shows a file (`../files/text-lines`), its header with it, on a card
// that reaches to the sheet's foot. Its versions are listed from the head
// (`./versions`). It is edited where it stands, what it covers in a field
// and its text in the card, and saved as the next version of the one read.
// A new document is written on the same sheet, its name asked first.
//
// What is written and unsaved is given up only at the user's word: nothing
// else takes the sheet while a change is being made, and a sheet let go
// with its fields open leaves them kept (`./drafts`) for the one made in
// its place.

import { waiting } from "../app/waiting";
import { inEditor, nativeDocument } from "../world/editor";
import { t } from "../labels";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { factRow } from "../design/fact-row";
import { TextLines, linesOf } from "../files/text-lines";
import { MemoryLines } from "../longview";
import { whyOf } from "../world/again";
import { NAME, composeText, splitHeader, type HistoryAuthor, type HistoryDocument, type HistoryRevision } from "../world/history";
import type { Draft } from "./drafts";
import type { Chosen } from "./shelf";
import { HistoryVersions } from "./versions";
import type { HistoryWords } from "./words";

export interface SheetSeams {
  /** Back to the shelf, where the sheet stands alone. */
  back(): void;
  read(chosen: Chosen, version: number | null): Promise<HistoryDocument>;
  /** Saves the next version after `expected`, or a new document where it
   *  is null; fails where another version came first. */
  save(chosen: Chosen, text: string, expected: number | null): Promise<HistoryRevision>;
  /** Takes a version's text as the newest. */
  restore(chosen: Chosen, version: number): Promise<HistoryRevision>;
  /** Asks first, then takes it down; `done` once it is. */
  retire(chosen: Chosen, expected: number, done: () => void): void;
  /** Asks first, then deletes it for good; `done` once it is. */
  remove(chosen: Chosen, expected: number, done: () => void): void;
  /** Begins a new document; absent where none is written here. */
  begin?: (() => void) | undefined;
  /** A new document was written, as `version`: it is the one read now. */
  written(chosen: Chosen, version: number): void;
  /** The document read was deleted for good. */
  gone(chosen: Chosen): void;
  /** A new document was given up. */
  left(): void;
  /** Asks whether what is written and unsaved is given up; `done` once
   *  the user says so. */
  discard(done: () => void): void;
  /** The fields closed with nothing saved: the document stands as its
   *  history lists it. */
  freed(): void;
  /** Takes the fields kept of `target` when a sheet was let go with them
   *  open; a new document's where its name is empty. */
  kept(target: Chosen): Draft | null;
  keep(target: Chosen, draft: Draft): void;
  writer(author: HistoryAuthor): string;
  ago(at: Date): string;
}

type Shown =
  | { kind: "none"; any: boolean }
  | { kind: "new"; history: string }
  | {
      kind: "doc";
      chosen: Chosen;
      doc: HistoryDocument | null;
      failed: string | null;
      /** The earlier version asked for by itself; null while the newest is
       *  followed. */
      pinned: number | null;
    };

/** How many times a save is written over a newer version before it is
 *  given up. */
const SAVE_TRIES = 3;

/** The document read was deleted for good and written anew since. */
class Rewritten extends Error {}

const keyOf = (chosen: Chosen) => `${chosen.history}\n${chosen.name}`;

/** A text as a field holds it, its lines ended one way. */
const fielded = (text: string) => text.replace(/\r\n?/g, "\n");

/** What a sheet's fields are kept under: the document read, or a new one
 *  of its history. */
function targetOf(shown: Shown): Chosen | null {
  return shown.kind === "new" ? { history: shown.history, name: "" } : shown.kind === "doc" ? shown.chosen : null;
}

export class HistorySheet {
  readonly element = document.createElement("article");
  private readonly head = document.createElement("header");
  /** An earlier version read, or a document taken down, said over it. */
  private readonly note = document.createElement("p");
  /** What went wrong with a change made from the head. */
  private readonly said = document.createElement("p");
  private readonly place = document.createElement("div");
  private readonly versions: HistoryVersions;
  private shown: Shown = { kind: "none", any: true };
  /** The document's fields are open. */
  private editing = false;
  /** A change being made: a save, or a version taken as the newest. */
  private work: Promise<void> | null = null;
  /** What the fields held as they opened. */
  private was = { about: "", body: "" };
  /** The newest version known of the document read. */
  private newest = 0;
  /** Counts the reads asked for: one answered after another was asked is
   *  passed over. */
  private asked = 0;
  /** Let go with its page: nothing asked before is drawn. */
  private gone = false;
  private lines: { key: string; text: string; source: MemoryLines; view: TextLines } | null = null;
  /** What stands in the place, drawn again only once it would differ. */
  private placed = "";
  private headed = "";

  constructor(
    private readonly words: HistoryWords,
    close: string,
    private readonly seams: SheetSeams,
  ) {
    this.element.className = "hb-sheet";
    this.head.className = "hb-head";
    this.note.className = "hb-note";
    this.note.hidden = true;
    this.said.className = "hb-said hb-wrong";
    this.said.setAttribute("role", "alert");
    this.said.hidden = true;
    this.place.className = "hb-place";
    this.element.append(this.head, this.note, this.said, this.place);
    this.versions = new HistoryVersions(words, close);
    this.element.addEventListener("click", (event) => this.pressed(event));
    this.element.addEventListener("keydown", (event) => {
      if (event.key === "Enter" && (event.ctrlKey || event.metaKey) && (event.target as HTMLElement).closest(".hb-form")) void this.save();
    });
    this.element.addEventListener("input", (event) => {
      const target = event.target as HTMLElement;
      if (target.matches(".hb-name")) this.checkName(false);
      target.removeAttribute("aria-invalid");
    });
    this.draw();
  }

  /** Whether what is written here is not saved. */
  changed(): boolean {
    if (!this.editing) return false;
    const about = this.field(".hb-about");
    const body = this.field(".hb-text");
    if (this.shown.kind === "new") return `${this.field(".hb-name")}${about}${body}`.trim() !== "";
    return about !== this.was.about || body !== this.was.body;
  }

  /** Whether its fields are open or a change is being made: the document
   *  stays on the sheet whatever else would take it. */
  held(): boolean {
    return this.editing || this.work !== null;
  }

  /** Whether the document read is of a life begun after `version`: one
   *  written anew since the one of its name was deleted for good. */
  after(version: number): boolean {
    const shown = this.shown;
    return shown.kind === "doc" && (shown.doc ? shown.doc.revision.version : this.newest) > version;
  }

  /** Does `then` once nothing written here stands in its way: a change
   *  being made is waited for, and what is written and unsaved is given up
   *  only at the user's word. A save that failed keeps its fields open,
   *  and what waited for it is not done. */
  free(then: () => void): void {
    const work = this.work;
    if (work) {
      void work.then(() => {
        if (!this.gone && !this.changed()) then();
      });
      return;
    }
    if (!this.changed()) return then();
    this.seams.discard(() => {
      this.editing = false;
      then();
    });
  }

  /** Reads `chosen`; the one read already stays as it is. `known`: a
   *  version it is known to have, as one just written is. */
  show(chosen: Chosen, known = 0): void {
    const shown = this.shown;
    if (shown.kind === "doc" && keyOf(shown.chosen) === keyOf(chosen) && !shown.failed) return;
    this.turned();
    this.newest = known;
    this.shown = { kind: "doc", chosen, doc: null, failed: null, pinned: null };
    this.draw();
    void this.load(null);
  }

  /** A new document of `history`: its fields empty, or as they were left
   *  when a sheet was let go with them open. */
  begin(history: string): void {
    this.turned();
    this.editing = true;
    this.shown = { kind: "new", history };
    // Begun again, its fields are empty again.
    this.placed = "";
    this.draw();
    const kept = this.seams.kept({ history, name: "" });
    if (kept) this.fill(kept);
    this.place.querySelector<HTMLElement>(".hb-name")?.focus({ preventScroll: true });
  }

  /** Nothing to read: `any` whether the histories shown hold a document. */
  clear(any: boolean): void {
    this.turned();
    this.shown = { kind: "none", any };
    this.draw();
  }

  /** The document read as its history now lists it. */
  stands(revision: HistoryRevision): void {
    if (this.shown.kind !== "doc" || revision.version <= this.newest) return;
    this.newest = revision.version;
    this.follow();
  }

  /** It came back into view: the lines may draw what needs their size. */
  seen(): void {
    this.lines?.view.shown();
  }

  /** Let go with its page: fields open and unsaved are kept for the sheet
   *  made in its place. */
  leave(): void {
    const target = this.changed() ? targetOf(this.shown) : null;
    if (target) this.seams.keep(target, { name: this.field(".hb-name"), about: this.field(".hb-about"), body: this.field(".hb-text") });
    this.gone = true;
    this.asked += 1;
    this.work = null;
    this.versions.leave();
    this.letGo();
  }

  /** Something else takes the sheet: what was asked of the one it showed
   *  is passed over. */
  private turned(): void {
    this.asked += 1;
    this.work = null;
    this.editing = false;
    this.newest = 0;
    this.versions.leave();
    this.hold(false);
    this.fail("");
  }

  private field(selector: string): string {
    return this.place.querySelector<HTMLInputElement | HTMLTextAreaElement>(selector)?.value ?? "";
  }

  /** Puts what was kept of the fields back in them. */
  private fill(draft: Draft): void {
    for (const [selector, value] of [[".hb-name", draft.name], [".hb-about", draft.about], [".hb-text", draft.body]] as const) {
      const field = this.place.querySelector<HTMLInputElement | HTMLTextAreaElement>(selector);
      if (field) field.value = value;
    }
  }

  /** Reads the newest version where the one read is behind it. An earlier
   *  one asked for by itself stays, said to be earlier; open fields and a
   *  change being made read it as they end. */
  private follow(): void {
    const shown = this.shown;
    if (shown.kind !== "doc" || !shown.doc || this.held()) return;
    if (shown.pinned !== null) return this.draw();
    if (shown.doc.revision.version < this.newest) void this.load(null);
  }

  /** Reads a version of the document shown, the newest where `version` is
   *  null. One that cannot be read leaves the one read where it is. */
  private async load(version: number | null): Promise<void> {
    const shown = this.shown;
    if (shown.kind !== "doc") return;
    const asked = ++this.asked;
    const known = this.newest;
    const first = !shown.doc;
    let doc: HistoryDocument;
    try {
      doc = await this.seams.read(shown.chosen, version);
    } catch (error) {
      if (asked !== this.asked) return;
      const why = whyOf(error);
      if (shown.doc) this.fail(`<span>${escape(this.words.unreadable)}</span>`, why);
      else {
        shown.failed = why;
        this.draw();
      }
      return;
    }
    if (asked !== this.asked) return;
    shown.doc = doc;
    shown.failed = null;
    this.newest = Math.max(this.newest, doc.revision.version, ...doc.versions.map((one) => one.version));
    shown.pinned = version !== null && doc.revision.version < this.newest ? version : null;
    this.fail("");
    // Its fields as they were left when a sheet was let go with them open.
    const kept = first ? this.seams.kept(shown.chosen) : null;
    if (kept) this.editing = true;
    this.draw();
    if (kept) this.fill(kept);
    // Listed newer while it was read: the newest is read in its place.
    else if (this.newest > known) this.follow();
  }

  private letGo(): void {
    this.lines?.view.destroy();
    this.lines = null;
  }

  private draw(): void {
    if (this.gone) return;
    const shown = this.shown;
    this.element.dataset.kind = shown.kind;
    this.element.toggleAttribute("data-written", this.editing);
    this.drawHead();
    this.drawNote();
    if (shown.kind === "none") return this.put(`none:${shown.any}`, () => this.vacant(shown.any));
    if (shown.kind === "new") return this.put("new", () => this.form("", ""));
    if (shown.failed !== null && !shown.doc) {
      return this.put(`failed:${shown.failed}`, () => {
        this.place.innerHTML = `<p class="hb-said hb-wrong" title="${escape(shown.failed ?? "")}"><span>${escape(this.words.unreadable)}</span><button class="text-button" type="button" data-hb="reload">${escape(this.words.retry)}</button></p>`;
      });
    }
    if (!shown.doc) {
      return this.put(`wait:${keyOf(shown.chosen)}`, () => {
        this.place.innerHTML = waiting({ label: this.words.reading, shape: "lines", rows: 8 });
      });
    }
    const doc = shown.doc;
    if (this.editing) {
      return this.put(`edit:${keyOf(shown.chosen)}`, () => {
        this.form(doc.revision.description, splitHeader(fielded(doc.text)).body);
        const text = this.place.querySelector<HTMLTextAreaElement>(".hb-text");
        text?.focus({ preventScroll: true });
        text?.setSelectionRange(0, 0);
      });
    }
    // The same document read on keeps its lines where they are: only those
    // that changed are drawn again.
    const key = keyOf(shown.chosen);
    if (this.lines?.key !== key) {
      this.letGo();
      const source = new MemoryLines(linesOf(doc.text));
      const view = new TextLines(source, { path: `${shown.chosen.name}.md`, label: shown.chosen.name, held: true, reading: this.words.reading, failed: this.words.unreadable });
      view.element.classList.add("hb-lines");
      this.lines = { key, text: doc.text, source, view };
    } else if (this.lines.text !== doc.text) {
      this.lines.text = doc.text;
      this.lines.source.replace(linesOf(doc.text), true);
    }
    const lines = this.lines.view.element;
    this.put(`lines:${key}`, () => this.place.replaceChildren(lines));
  }

  /** Puts what `fill` draws in the place, unless `what` stands there
   *  already. The lines read are let go once something else takes it. */
  private put(what: string, fill: () => void): void {
    if (this.placed === what) return;
    this.placed = what;
    if (!what.startsWith("lines:")) this.letGo();
    fill();
  }

  /** Whether the version read is an earlier one, asked for by itself. */
  private older(): boolean {
    const shown = this.shown;
    return shown.kind === "doc" && !!shown.doc && shown.pinned !== null && shown.doc.revision.version < this.newest;
  }

  private drawHead(): void {
    const { words, seams } = this;
    const shown = this.shown;
    const back = `<button class="text-button quiet-button hb-back" type="button" data-hb="back">${glyph("back", 15)}<span>${escape(words.history)}</span></button>`;
    let html = "";
    if (shown.kind === "new") html = `<div class="hb-bar">${back}</div><h2 class="hb-title">${escape(words.newDocument)}</h2>`;
    else if (shown.kind === "doc") {
      const doc = shown.doc;
      const edit = doc && !this.editing && !this.older() && !doc.revision.retired ? `<button class="text-button" type="button" data-hb="edit">${glyph("edit", 16)}<span>${escape(words.edit)}</span></button>` : "";
      const open = doc && !this.editing && inEditor()
        ? `<button class="icon-button" type="button" data-hb="editor" title="${t("在 VS Code 中查看此版本", "View this version in VS Code")}" aria-label="${t("在 VS Code 中查看此版本", "View this version in VS Code")}">${glyph("launch", 16)}</button>` : "";
      const versions = doc && !this.editing ? `<button class="text-button" type="button" data-hb="versions">${glyph("versions", 16)}<span>${escape(words.versions)}</span></button>` : "";
      const facts = doc ? `<p class="hb-facts">${factRow([words.version(doc.revision.version), seams.writer(doc.revision.author), seams.ago(new Date(doc.revision.author.at))].map(escape))}</p>` : "";
      html = `<div class="hb-bar">${back}<span class="hb-acts">${open}${versions}${edit}</span></div><h2 class="hb-title">${escape(shown.chosen.name)}</h2>${facts}`;
    }
    if (html === this.headed) return;
    this.headed = html;
    this.head.innerHTML = html;
    this.head.hidden = !html;
  }

  /** An earlier version read, or a document taken down: said on a field's
   *  shade over it, with what can be done about it. */
  private drawNote(): void {
    const { words } = this;
    const shown = this.shown;
    const doc = shown.kind === "doc" && !this.editing ? shown.doc : null;
    const html = !doc
      ? ""
      : this.older()
        ? `<span>${escape(words.older)}</span><button class="text-button" type="button" data-hb="latest">${escape(words.latest)}</button><button class="text-button" type="button" data-hb="restore">${escape(words.restore)}</button>`
        : doc.revision.retired
          ? `<span>${escape(words.retired)}</span><button class="text-button" type="button" data-hb="restore">${escape(words.bringBack)}</button>`
          : "";
    if (this.note.innerHTML !== html) this.note.innerHTML = html;
    this.note.hidden = !html;
  }

  /** No document to read: where the histories hold none, the way to write
   *  the first, the shelf beside it saying there is none. */
  private vacant(any: boolean): void {
    const { words, seams } = this;
    this.place.innerHTML = any || !seams.begin ? "" : `<div class="hb-vacant"><button class="sheet-go" type="button" data-hb="new">${escape(words.newDocument)}</button></div>`;
  }

  /** The fields: a new document's name first; what it covers; its text on
   *  the card; leaving and saving at the foot. */
  private form(about: string, body: string): void {
    const { words } = this;
    this.was = { about, body };
    const name =
      this.shown.kind === "new"
        ? `<label class="field hb-field"><span class="field-label">${escape(words.name)}</span><input class="hb-name" name="name" type="text" spellcheck="false" autocomplete="off" autocapitalize="off"><span class="field-hint" data-hb-rule hidden>${escape(words.nameRule)}</span></label>`
        : "";
    this.place.innerHTML = `<div class="hb-form">${name}
      <label class="field hb-field"><span class="field-label">${escape(words.description)}</span><textarea class="hb-about" name="description" rows="2" spellcheck="false">${escape(about)}</textarea></label>
      <div class="hb-write"><textarea class="hb-text" name="text" spellcheck="false" aria-label="${escape(words.text)}" placeholder="${escape(words.text)}">${escape(body)}</textarea></div>
      <footer class="hb-foot"><p class="hb-said hb-wrong" role="alert" hidden></p><button class="text-button" type="button" data-hb="cancel">${escape(words.cancel)}</button><button class="sheet-go" type="button" data-hb="save">${escape(words.save)}</button></footer></div>`;
  }

  private pressed(event: Event): void {
    const act = (event.target as HTMLElement).closest<HTMLElement>("[data-hb]")?.dataset.hb;
    const shown = this.shown;
    switch (act) {
      case "back":
        return this.seams.back();
      case "new":
        return this.seams.begin?.();
      case "cancel":
        return this.cancel();
      case "save":
        return void this.save();
    }
    if (shown.kind !== "doc") return;
    switch (act) {
      case "editor":
        if (shown.doc && !this.editing) nativeDocument({
          kind: "snapshot", title: `${shown.chosen.name}.md`,
          source: this.words.version(shown.doc.revision.version), text: shown.doc.text,
        });
        return;
      case "edit":
        if (!shown.doc || this.held()) return;
        // A read under way does not take the fields' place: the newest is
        // read once they close.
        this.asked += 1;
        this.editing = true;
        this.fail("");
        return this.draw();
      case "versions":
        return this.listVersions();
      case "latest":
      case "reload":
        this.fail("");
        return void this.load(null);
      case "restore":
        if (shown.doc) void this.attempt(() => this.seams.restore(shown.chosen, shown.doc!.revision.version));
        return;
    }
  }

  /** The versions of the document read, in their sheet: what is asked
   *  there is asked of that document, and of no other the sheet has turned
   *  to since. */
  private listVersions(): void {
    const shown = this.shown;
    if (shown.kind !== "doc" || !shown.doc) return;
    const { chosen } = shown;
    const { seams } = this;
    const still = () => this.shown === shown && !this.gone;
    this.versions.show(shown.doc, {
      look: (version) => {
        if (still()) void this.load(version);
      },
      restore: (version) => {
        if (still()) void this.attempt(() => seams.restore(chosen, version));
      },
      retire: (expected) => {
        if (still()) seams.retire(chosen, expected, () => (still() ? void this.load(null) : undefined));
      },
      remove: (expected) => {
        if (still()) seams.remove(chosen, expected, () => seams.gone(chosen));
      },
      writer: seams.writer,
      ago: seams.ago,
    });
  }

  /** Leaves the fields, asked first where something was written in them:
   *  a document read stands as its history lists it; a new one is given
   *  up. */
  private cancel(): void {
    if (this.work) return;
    this.free(() => {
      if (this.shown.kind === "new") return this.seams.left();
      this.editing = false;
      this.fail("");
      this.draw();
      this.follow();
      this.seams.freed();
    });
  }

  /** Whether the new document's name is one the World takes; its rule is
   *  shown under it where it is not, once something is typed or it is sent. */
  private checkName(sending: boolean): boolean {
    const name = this.field(".hb-name").trim();
    const good = NAME.test(name) && name.length <= 120;
    const rule = this.place.querySelector<HTMLElement>("[data-hb-rule]");
    if (rule) rule.hidden = good || (!sending && name === "");
    return good;
  }

  /** Says a field is still to be filled, and brings it into focus. */
  private lacking(selector: string, said: string): void {
    const field = this.place.querySelector<HTMLElement>(selector);
    field?.setAttribute("aria-invalid", "true");
    field?.focus({ preventScroll: true });
    this.fail(escape(said));
  }

  /** On a concurrent edit, read the latest version and submit the
   *  text the user chose to save against that version. */
  private async save(): Promise<void> {
    const { words } = this;
    const shown = this.shown;
    if (!this.editing || this.work) return;
    const about = this.field(".hb-about").trim();
    const body = this.field(".hb-text");
    if (shown.kind === "new") {
      const name = this.field(".hb-name").trim();
      if (!this.checkName(true)) return void this.place.querySelector<HTMLElement>(".hb-name")?.focus({ preventScroll: true });
      if (!about) return this.lacking(".hb-about", words.needAbout);
      if (!body.trim()) return this.lacking(".hb-text", words.needText);
      const chosen = { history: shown.history, name };
      await this.attempt(() => this.seams.save(chosen, composeText(name, about, body), null), chosen);
      return;
    }
    if (shown.kind !== "doc" || !shown.doc) return;
    const doc = shown.doc;
    const { chosen } = shown;
    // A document whose lines end the other way keeps them so.
    const composed = (name: string) => {
      const text = composeText(name, about || doc.revision.description, body);
      return doc.text.includes("\r\n") ? text.replace(/\r?\n/g, "\r\n") : text;
    };
    await this.attempt(async (mine) => {
      let standing = doc.revision;
      for (let tries = 1; ; tries += 1) {
        try {
          return await this.seams.save(chosen, composed(standing.name), standing.version);
        } catch (error) {
          if (!mine() || tries >= SAVE_TRIES || !stale(error, whyOf(error))) throw error;
          const now = await this.seams.read(chosen, null);
          if (!mine()) throw error;
          // Deleted for good and written anew since it was read: the edit is
          // not written over the new one.
          if (!now.versions.some((one) => one.version === doc.revision.version)) throw new Rewritten();
          standing = now.revision;
        }
      }
    });
  }

  /** Makes a change and reads the document as it then stands; what went
   *  wrong is said beside what was pressed. While it is made the fields
   *  take nothing more, and nothing else takes the sheet (`free`). `fresh`:
   *  the new document written, which its owner turns to. `act` is told
   *  whether the sheet still shows what the change was begun on. */
  private async attempt(act: (mine: () => boolean) => Promise<HistoryRevision>, fresh: Chosen | null = null): Promise<void> {
    const { words } = this;
    if (this.work || this.gone) return;
    const shown = this.shown;
    const mine = () => this.shown === shown && !this.gone;
    this.hold(true);
    this.fail("");
    const work = (async () => {
      try {
        const saved = await act(mine);
        if (!mine()) {
          // Let go while it was saved: the fields kept as it went are saved
          // now, and kept no longer.
          const target = this.gone && this.editing ? targetOf(shown) : null;
          if (target) this.seams.kept(target);
          return;
        }
        this.hold(false);
        this.editing = false;
        if (fresh) return this.seams.written(fresh, saved.version);
        this.newest = Math.max(this.newest, saved.version);
        await this.load(null);
      } catch (error) {
        if (!mine()) return;
        this.hold(false);
        const why = whyOf(error);
        const again = `<button class="text-button" type="button" data-hb="reload">${escape(words.loadThat)}</button>`;
        const said =
          fresh && /^the document changed;|already exists/i.test(why)
            ? escape(words.taken)
            : error instanceof Rewritten
              ? `<span>${escape(words.rewritten)}</span>${again}`
              : !fresh && stale(error, why)
                ? `<span>${escape(words.changedElsewhere)}</span>${again}`
                : escape(words.notSaved);
        this.fail(said, why);
      }
    })();
    this.work = work;
    await work;
    if (this.work === work) this.work = null;
  }

  /** While a change is made, the buttons that would make another wait and
   *  the fields take nothing more: what is typed then would not be in it. */
  private hold(held: boolean): void {
    for (const button of this.element.querySelectorAll<HTMLButtonElement>("[data-hb='save'], [data-hb='cancel'], [data-hb='restore'], [data-hb='edit']")) button.disabled = held;
    for (const field of this.place.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>("input, textarea")) field.readOnly = held;
  }

  /** Says what went wrong, at the fields' foot while they are open and
   *  over the document otherwise; nothing, with no words. */
  private fail(html: string, why = ""): void {
    const foot = this.place.querySelector<HTMLElement>(".hb-foot > .hb-said");
    for (const one of [this.said, foot]) {
      if (!one) continue;
      const here = !!html && one === (foot ?? this.said);
      one.hidden = !here;
      one.innerHTML = here ? html : "";
      one.title = here ? why : "";
    }
  }
}

/** Whether a save failed because another version came first: as the World
 *  codes it, or as its words say where an older node gives no code. */
function stale(error: unknown, why: string): boolean {
  const code = typeof error === "object" && error !== null && "code" in error ? String((error as { code?: unknown }).code) : "";
  return /stale|conflict|version/i.test(code) || /\bversion\b|expected|stale|elsewhere/i.test(why);
}
