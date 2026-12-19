// The account's skills (`world-user-config.md`, 技能), one part of the
// conversations' settings: a shelf beside a sheet. The shelf lists every
// skill the account's conversations can be given (`./skills-shelf`): its
// own, kept alike on each of its computers, then those found where hosts
// keep theirs, by the computer each is on, every one with a switch. The
// sheet shows the skill chosen (`./skill-reader`) and, for one of the
// account's own, turns to its fields in place (`./skill-editor`); 「新建」
// and 「导入」 in the head begin one there. Where the window is narrow the
// shelf stands alone and a row steps in to its sheet, the way back leading
// to the shelf again. What the conversations working for the account are
// told follows each change at once.

import { glyph } from "../conversation/glyphs";
import { escape, naturalPath } from "../conversation/prose";
import { Film } from "../film/film";
import { skillsFilm } from "../film/skills";
import type { Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import { SKILL_FILE, fileText, folderChanges, readSkillText, skillKey, skillNameOk, type SkillCalls, type SkillFile, type SkillFolder, type SkillHead, type SkillSources, type SkillVersionSaid } from "../world/skills";
import { ActsMenu } from "./acts-menu";
import { pickables, type Pickable } from "./agent-machines";
import { arrive } from "./arrive";
import type { Confirm } from "./confirm";
import { detailOf } from "./problem";
import { AccountChoice } from "./profile-account";
import type { ProfileWords } from "./profile-words";
import type { Page } from "./shell";
import type { FilesWords } from "../files/words";
import { effect } from "./signals";
import { SkillEditor, type SkillOpened } from "./skill-editor";
import { SkillReader, type ReaderShown, type Reading } from "./skill-reader";
import { machineWritten } from "./reach";
import { chosenOf, fileOf, folderOf, found, foundAt, keyOf, shelfOf, wholeSet, withPressed, type Chosen, type Pressed, type Shelf, type SourceShelf } from "./skills-model";
import { SkillShelf } from "./skills-shelf";
import type { Store } from "./store";
import { waiting } from "./waiting";

export interface SkillsPageOptions {
  store: Store;
  head(title: string, actions?: string): string;
  words: ProfileWords;
  /** The words of a folder's tree, as a machine's files are shown. */
  fileWords: FilesWords;
  calls: SkillCalls;
  confirm: Confirm;
  close: string;
  /** A found skill's file, read on the computer it is on. */
  read(machine: string, path: string): Promise<string>;
  /** Shows a folder of a computer among its files. */
  browse(machine: string, folder: string): void;
  /** The skill the address asks for, none where it asks for the shelf. */
  asked: string | null;
  /** Tells the address which skill is shown: as a step in where `step`, so
   *  the way back leads to the shelf. */
  showing(key: string | null, step: boolean): void;
}

type State = { kind: "none" } | { kind: "reading" } | { kind: "failed"; detail: string } | { kind: "ready" };

const SAID_MS = 2400;
/** How many times a change is made over the version standing now before it
 *  is given up: a deleted skill written anew can take three, against a hub
 *  of an earlier release. */
const SAVE_TRIES = 4;
/** How many of its versions a skill lists, the newest first. */
const VERSIONS_SHOWN = 40;
/** The narrowest the page stands as a shelf beside a sheet. */
const TWO_PANES = 820;
/** How long what was read stands before the page reads again on coming
 *  back into view. */
const FRESH_MS = 15_000;

let shared: ActsMenu | null = null;
const menuOf = (): ActsMenu => (shared ??= new ActsMenu());

/** A folder's own name, as a skill may be named, where its SKILL.md gives
 *  none it can be called by. */
function nameOf(folder: string): string {
  return [...folder.replace(/[^\p{Alphabetic}\p{N}_.-]+/gu, "-").replace(/^[.-]+/, "")].slice(0, 128).join("").replace(/[.-]+$/, "");
}

/** The skills a folder picked holds where it is no skill itself: each
 *  folder right under it that has a SKILL.md, with its files by their paths
 *  in it. */
function skillsIn(files: SkillFile[]): { folder: string; files: SkillFile[] }[] {
  if (files.some((file) => file.path === SKILL_FILE)) return [];
  const folders = new Map<string, SkillFile[]>();
  for (const file of files) {
    const at = file.path.indexOf("/");
    if (at <= 0) continue;
    const folder = file.path.slice(0, at);
    folders.set(folder, [...(folders.get(folder) ?? []), { ...file, path: file.path.slice(at + 1) }]);
  }
  return [...folders].filter(([, held]) => held.some((file) => file.path === SKILL_FILE)).map(([folder, held]) => ({ folder, files: held }));
}

export class SkillsPage implements Page {
  readonly element: HTMLElement;
  readonly title: string;
  /** What became of the last change, in the head. */
  private readonly status: HTMLElement;
  /** The sheet's place, beside the shelf. */
  private readonly sheet: HTMLElement;
  private readonly choice: AccountChoice;
  private readonly shelf: SkillShelf;
  private readonly reader: SkillReader;
  private readonly editor: SkillEditor;
  private readonly stop: () => void;
  private readonly sized: ResizeObserver;
  private readonly seen = () => this.refresh();
  private state: State = { kind: "none" };
  private heads: SkillHead[] = [];
  /** The sources found on the account's computers; none until read, or
   *  where they cannot be. */
  private sources: SkillSources | null = null;
  private shownLogin: Login | null = null;
  private latest = 0;
  private cancelQuestion: (() => void) | null = null;
  private readAt = 0;
  private chosen: Chosen | null;
  /** The skill being written in place of the one read. */
  private editing: { login: Login; kept: SkillFolder | null } | null = null;
  /** The account's own skill chosen, as it was read; `again` while a newer
   *  version of it is being read in its place. */
  private own: { name: string; read: Reading<SkillFolder>; again: boolean } | null = null;
  /** What was read of each found skill shown, by its key; and those read
   *  before the shelf was last read, which are read again once shown. */
  private readonly foundRead = new Map<string, Reading<string>>();
  private readonly foundOld = new Set<string>();
  /** The computers as the shelf was last drawn with them. */
  private machinesDrawn = "";
  /** The switches pressed and not yet answered, in the order pressed:
   *  shown as pressed. */
  private pressed: Pressed[] = [];
  /** They go to the World one after another, each a change of its own. */
  private sending: Promise<void> = Promise.resolve();
  /** Moves as a change of the sources is sent and again as it is answered:
   *  the sources read across one are not the newer word. */
  private moved = 0;
  /** A shelf beside a sheet, or, in a narrow window, one of them. */
  private two = true;
  /** The sheet was stepped into from the shelf: the way back is the
   *  address's. */
  private stepped = false;
  /** The film where the account has no skill yet. */
  private film: Film | null = null;
  private said = false;
  private saidTimer = 0;

  constructor(private readonly options: SkillsPageOptions) {
    const { words, calls } = options;
    const s = words.skills;
    this.title = words.sections.skills;
    this.chosen = chosenOf(options.asked);
    this.choice = new AccountChoice(words, (login) => void this.load(login));
    this.editor = new SkillEditor(words, options.fileWords);
    this.shelf = new SkillShelf(
      words,
      {
        choose: (key) => this.choose(chosenOf(key), true),
        one: (source, name, on) => this.switch({ source, name, on }),
        all: (source, on) => this.switch({ source, name: null, on }),
        ...(calls.open ? { openFolder: () => void this.openShelfFolder() } : {}),
        folderAt: () => this.sources?.folders?.here ?? null,
        ...(calls.pickPath && calls.nameFolder ? { addFolder: () => void this.addFolder(), dropFolder: (source: string) => this.dropFolder(source) } : {}),
      },
      () => this.drawShelf(),
    );
    this.reader = new SkillReader(words, options.fileWords, {
      back: () => this.back(),
      ...(calls.edits ? { edit: () => this.edit() } : {}),
      versions: (anchor) => void this.versions(anchor),
      ...(calls.open ? { openFolder: () => void this.openFolder() } : {}),
      browse: () => this.browse(),
      use: (on) => {
        const chosen = this.chosen;
        return chosen?.kind === "found" ? this.switch({ source: chosen.source, name: chosen.name, on }) : Promise.resolve(false);
      },
      revive: () => void this.revive(),
      forget: () => this.forget(),
    });
    this.element = document.createElement("div");
    this.element.className = "prof-page skl-page";
    // Until the page is measured, as the window is: a phone never shows the
    // shelf beside the sheet, even for a frame.
    this.two = innerWidth >= TWO_PANES;
    this.element.dataset.panes = this.two ? "two" : "one";
    // A device that changes none of the account's own skills begins none.
    const begin = calls.edits ? `${calls.pick ? `<button class="text-button quiet-button skl-head-act" type="button" data-skl-import title="${escape(s.import)}">${glyph("save", 16)}<span>${escape(s.import)}</span></button>` : ""}<button class="text-button skl-head-act" type="button" data-skl-add title="${escape(s.add)}">${glyph("plus", 16)}<span>${escape(s.add)}</span></button>` : "";
    const actions = `<span class="prof-status" role="status"></span>${begin}`;
    this.element.innerHTML = `${options.head(`<h1 class="page-title">${escape(this.title)}</h1><span class="skl-account-place"></span>`, actions)}
      <div class="skl-body"><div class="skl-shelf-place"></div><div class="skl-divide" aria-hidden="true"></div><section class="skl-sheet"></section></div>`;
    this.element.querySelector(".skl-account-place")!.replaceWith(this.choice.element);
    this.element.querySelector(".skl-shelf-place")!.replaceWith(this.shelf.element);
    this.status = this.element.querySelector<HTMLElement>(".prof-status")!;
    this.sheet = this.element.querySelector<HTMLElement>(".skl-sheet")!;
    this.element.addEventListener("click", (event) => void this.click(event));
    this.sized = new ResizeObserver(() => this.panes());
    this.sized.observe(this.element);
    document.addEventListener("visibilitychange", this.seen);
    addEventListener("focus", this.seen);
    this.stop = effect(() => this.world(options.store.world.get()));
  }

  leave(): void {
    this.stop();
    this.sized.disconnect();
    document.removeEventListener("visibilitychange", this.seen);
    removeEventListener("focus", this.seen);
    clearTimeout(this.saidTimer);
    this.cancelQuestion?.();
    this.choice.leave();
    this.latest++;
    this.shelf.leave();
    this.film?.destroy();
    menuOf().close();
  }

  /** The address asks for another skill, or for the shelf: by the way back,
   *  or a link. */
  go(key: string | null): void {
    const chosen = chosenOf(key);
    if ((chosen ? keyOf(chosen) : null) === (this.chosen ? keyOf(this.chosen) : null)) return;
    const stepped = this.stepped;
    if (!chosen) this.stepped = false;
    // The address moved already: where what is unsaved is kept after all,
    // it is brought back to the skill being written.
    this.choose(chosen, false, () => {
      this.stepped = stepped;
      this.options.showing(this.chosen ? keyOf(this.chosen) : null, stepped);
    });
  }

  /** The account pill as the World now stands, the shelf with its
   *  computers as they are now, and the account's skills read once another
   *  account is chosen. */
  private world(world: WorldNow | null): void {
    this.choice.draw(world);
    const login = this.choice.chosen();
    if (login !== this.shownLogin) return void this.load(login);
    // The World moves often; the page is drawn again only once a computer
    // came, went, or changed its name.
    const machines = pickables(world)
      .map((one) => `${one.written}\n${one.form}\n${one.here}\n${one.online}`)
      .join("\n\n");
    if (machines === this.machinesDrawn) return;
    this.machinesDrawn = machines;
    if (this.state.kind === "ready") this.draw();
  }

  /** A shelf beside a sheet where the page is wide enough for both. */
  private panes(): void {
    const two = this.element.clientWidth >= TWO_PANES;
    if (two === this.two) return;
    this.two = two;
    this.element.dataset.panes = two ? "two" : "one";
    if (two && !this.chosen && this.state.kind === "ready") this.chosen = this.first();
    this.draw();
  }

  /** Reads again once back in view, where what stands was read a while ago
   *  and nothing is being written. */
  private refresh(): void {
    if (document.visibilityState !== "visible" || this.editing || this.state.kind !== "ready" || Date.now() - this.readAt < FRESH_MS) return;
    const login = this.choice.chosen();
    if (login) void this.load(login);
  }

  private async load(login: Login | null): Promise<void> {
    if (login !== this.choice.chosen()) return;
    const latest = ++this.latest;
    if (this.shownLogin !== null && this.shownLogin !== login) {
      this.cancelQuestion?.();
      this.cancelQuestion = null;
      this.sending = Promise.resolve();
      this.film?.destroy();
      menuOf().close();
      this.status.replaceChildren();
      this.said = false;
      clearTimeout(this.saidTimer);
      this.editing = null;
      this.sources = null;
      this.heads = [];
      this.own = null;
      this.foundRead.clear();
      this.foundOld.clear();
      this.pressed = [];
      this.chosen = null;
      this.state = { kind: "none" };
    }
    this.shownLogin = login;
    if (!login) return this.draw();
    const before = this.state.kind === "ready" && this.chosen ? keyOf(this.chosen) : null;
    if (this.state.kind !== "ready") {
      this.state = { kind: "reading" };
      this.draw();
    }
    const calls = this.options.calls;
    // The sources are a node's or the device's own to answer: an earlier
    // one answers none, and the account's own skills are shown alone.
    const moved = this.moved;
    const sources = calls.sources(login.hubName, login.account).catch(() => null);
    try {
      const heads = await calls.heads(login.hubName, login.account);
      const answered = await sources;
      if (latest !== this.latest || !this.same(login)) return;
      this.heads = heads;
      // Read across a change of them, they are older than what the change
      // answered, or will.
      if (answered && (!this.sources || (moved === this.moved && !this.pressed.length))) this.sources = answered;
      this.state = { kind: "ready" };
      this.readAt = Date.now();
      // What did not read is tried again; what did is read again once shown.
      if (this.own?.read.state === "failed") this.own = null;
      for (const [found, read] of this.foundRead) {
        if (read.state === "failed") this.foundRead.delete(found);
        else if (read.state === "read") this.foundOld.add(found);
      }
    } catch (error) {
      if (latest !== this.latest || !this.same(login)) return;
      if (this.state.kind !== "ready") this.state = { kind: "failed", detail: detailOf(error) };
    }
    this.settle();
    this.draw();
    // The row of the skill chosen is brought into view where the shelf is
    // new or another skill came to be chosen, not as the shelf is read again
    // under a reader who scrolled away.
    const now = this.chosen ? keyOf(this.chosen) : null;
    if (now !== before) this.shelf.mark(now, true);
  }

  /** The login whose skills are shown. */
  private login(): Login | null {
    const login = this.choice.chosen();
    return login === this.shownLogin ? login : null;
  }

  private same(login: Login): boolean {
    return login === this.shownLogin && this.choice.current(login);
  }

  /** The computers of the network of the account shown, this one among
   *  them: a source names its computer as that network does. */
  private machines(): Pickable[] {
    const world = this.options.store.world.peek();
    const hub = this.login()?.hubName;
    return pickables(world).filter((one) => one.here || !hub || machineWritten(world, one.written)?.on.some((on) => on.hubName === hub));
  }

  /** The shelf as it stands: what the World said, with the switches
   *  pressed and not yet answered shown as pressed. */
  private shelfNow(): Shelf {
    return withPressed(shelfOf(this.heads, this.sources, this.machines(), !!this.options.calls.nameFolder), this.pressed);
  }

  /** No skill is switched alone: the sources were answered by a computer
   *  of a release that picks none. */
  private locked(): boolean {
    return this.sources !== null && this.sources.picks === null;
  }

  /** Whether the skill chosen is still there to show. */
  private standing(chosen: Chosen, shelf: Shelf): boolean {
    switch (chosen.kind) {
      case "new":
        return this.editing !== null;
      case "own":
        return shelf.own.some((head) => head.name === chosen.name);
      case "gone":
        return shelf.gone.some((head) => head.name === chosen.name);
      case "found":
        return foundAt(shelf, chosen) !== null;
    }
  }

  /** The skill a wide page opens on: the first of the account's own, else
   *  the first found. */
  private first(): Chosen | null {
    const shelf = this.shelfNow();
    const own = shelf.own[0];
    if (own) return { kind: "own", name: own.name };
    const source = shelf.machines.flatMap((machine) => machine.sources)[0];
    const skill = source?.items[0];
    return source && skill ? { kind: "found", source: source.source.id, name: skill.item.name } : null;
  }

  /** After a reading: the skill chosen stays where it still stands; one
   *  gone gives way to the first, on a wide page, or to the shelf. */
  private settle(): void {
    if (this.state.kind !== "ready") return;
    const shelf = this.shelfNow();
    if (this.chosen && !this.standing(this.chosen, shelf)) {
      this.chosen = null;
      this.stepped = false;
    }
    if (!this.chosen && this.two) this.chosen = this.first();
    this.options.showing(this.chosen ? keyOf(this.chosen) : null, false);
  }

  private draw(): void {
    const open = !this.two && this.chosen !== null;
    if (open !== this.element.hasAttribute("data-open")) {
      this.element.toggleAttribute("data-open", open);
      // A step in to the sheet comes from the right; back out, the shelf
      // from the left.
      if (!this.two) arrive(open ? this.sheet : this.shelf.element, open ? "forward" : "back");
    }
    // With no skill at all the two ways to begin one stand on the sheet,
    // where it stands beside the shelf; a shelf standing alone keeps them
    // in the head.
    const bare = this.state.kind === "ready" && !this.editing && this.bare(this.shelfNow());
    for (const act of this.element.querySelectorAll<HTMLElement>(".skl-head-act")) act.hidden = this.state.kind !== "ready" || (bare && this.two);
    this.drawShelf();
    this.drawSheet();
    this.drawStatus();
  }

  private drawShelf(): void {
    const { words } = this.options;
    const state = this.state;
    if (state.kind !== "ready") {
      return this.shelf.wait(state.kind === "reading" ? waiting({ label: words.reading, shape: "rows", rows: 6 }) : state.kind === "failed" ? `<p class="prof-quiet skl-none" title="${escape(state.detail)}">${escape(words.readFailed)}</p>` : "");
    }
    this.shelf.mark(this.chosen ? keyOf(this.chosen) : null, false);
    this.shelf.draw(this.drawn());
  }

  private drawn() {
    const begun = this.chosen?.kind === "new" && this.editing ? "" : null;
    return { shelf: found(this.shelfNow(), this.shelf.query), folders: !!this.sources?.folders, begun, locked: this.locked() };
  }

  /** Whether the account has no skill at all, its own or found. */
  private bare(shelf: Shelf): boolean {
    return !shelf.own.length && !shelf.gone.length && !shelf.machines.some((machine) => machine.sources.length);
  }

  /** The sheet: the skill chosen read, or written in place; before any is
   *  read, that it is being read; and with none, what a skill is. */
  private drawSheet(): void {
    const state = this.state;
    if (state.kind !== "ready") {
      this.film = null;
      if (this.sheet.childElementCount) this.sheet.replaceChildren();
      return;
    }
    if (this.editing) return this.place(this.editor.element);
    const shown = this.shown();
    if (!shown) return this.drawEmpty();
    this.reader.show(shown);
    this.place(this.reader.element);
    this.read();
  }

  /** `element`, alone, in the sheet. */
  private place(element: HTMLElement): void {
    if (this.sheet.firstElementChild === element && this.sheet.childElementCount === 1) return;
    this.film?.destroy();
    this.film = null;
    this.sheet.replaceChildren(element);
    this.sheet.scrollTop = 0;
  }

  /** No skill to show: where the account has none at all, the film of how
   *  its computers keep them, over the two ways to begin one. */
  private drawEmpty(): void {
    const { words, calls } = this.options;
    const s = words.skills;
    const shelf = this.shelfNow();
    if (!this.bare(shelf) || !calls.edits) {
      this.film?.destroy();
      this.film = null;
      if (this.sheet.childElementCount) this.sheet.replaceChildren();
      return;
    }
    if (this.film && this.sheet.contains(this.film.element)) return;
    this.film = new Film(() => skillsFilm(s.film), s.help, false, "wide");
    const empty = document.createElement("div");
    empty.className = "skl-empty";
    empty.innerHTML = `<div class="skl-empty-film"></div><div class="prof-empty-acts">${calls.pick ? `<button class="text-button quiet-button" type="button" data-skl-import>${escape(s.import)}</button>` : ""}<button class="sheet-go" type="button" data-skl-add>${escape(s.add)}</button></div>`;
    empty.firstElementChild!.append(this.film.element);
    this.sheet.replaceChildren(empty);
  }

  /** The skill chosen as the reader shows it. */
  private shown(): ReaderShown | null {
    const chosen = this.chosen;
    if (!chosen || chosen.kind === "new") return null;
    const shelf = this.shelfNow();
    switch (chosen.kind) {
      case "own": {
        const head = shelf.own.find((one) => one.name === chosen.name);
        return head ? { kind: "own", head, read: this.own?.name === chosen.name ? this.own.read : { state: "reading" } } : null;
      }
      case "gone": {
        const head = shelf.gone.find((one) => one.name === chosen.name);
        return head ? { kind: "gone", head } : null;
      }
      case "found": {
        const at = foundAt(shelf, chosen);
        return at ? { kind: "found", ...at, read: this.foundRead.get(keyOf(chosen)) ?? { state: "reading" }, locked: this.locked() } : null;
      }
    }
  }

  /** Reads the skill chosen where it was not read yet: one of the
   *  account's own whole, a found one's file on its computer. */
  private read(): void {
    const chosen = this.chosen;
    const login = this.login();
    if (!chosen || !login) return;
    const still = () => this.chosen !== null && keyOf(this.chosen) === keyOf(chosen) && this.same(login);
    if (chosen.kind === "own") {
      const kept = this.own?.name === chosen.name ? this.own : null;
      if (kept) {
        // Read already: read again, what stands shown meanwhile, only where
        // the shelf says a version after the one read. One read after the
        // shelf was is the newer already.
        const head = this.heads.find((one) => one.name === chosen.name && !one.retired);
        const moved = kept.read.state === "read" && head !== undefined && head.version > 0 && kept.read.value.version < head.version;
        if (!moved || kept.again) return;
      }
      const reading = { name: chosen.name, read: kept ? kept.read : ({ state: "reading" } as Reading<SkillFolder>), again: kept !== null };
      this.own = reading;
      void this.options.calls.read(login.hubName, login.account, chosen.name).then(
        (folder) => {
          if (this.own !== reading) return;
          reading.again = false;
          reading.read = folder ? { state: "read", value: folder } : { state: "failed", detail: "", away: false };
          if (still() && !this.editing) this.drawSheet();
          // Gone meanwhile: the shelf is read again.
          if (!folder) void this.load(login);
        },
        (error: unknown) => {
          if (this.own !== reading) return;
          reading.again = false;
          if (!kept) reading.read = { state: "failed", detail: detailOf(error), away: false };
          if (still() && !this.editing) this.drawSheet();
        },
      );
      return;
    }
    if (chosen.kind !== "found") return;
    const key = keyOf(chosen);
    const at = foundAt(this.shelfNow(), chosen);
    const cached = this.foundRead.get(key);
    if (!at || (cached && !(cached.state === "read" && this.foundOld.has(key)))) return;
    this.foundOld.delete(key);
    if (!cached) this.foundRead.set(key, { state: "reading" });
    void this.options.read(at.machine.written, fileOf(at.source.source, at.skill.item)).then(
      (text) => {
        if (!this.same(login)) return;
        this.foundRead.set(key, { state: "read", value: text });
        if (still()) this.drawSheet();
      },
      (error: unknown) => {
        // What was read before stands; what never was says why. It is read
        // again once the shelf is.
        if (!this.same(login)) return;
        if (!cached) this.foundRead.set(key, { state: "failed", detail: detailOf(error), away: !at.machine.online });
        if (still()) this.drawSheet();
      },
    );
  }

  /** Chooses a skill, or none: the one written is let go first, asked
   *  where it was changed, `kept` done where it is kept after all. `step`:
   *  by a press here, which in a narrow window steps in to the sheet. */
  private choose(chosen: Chosen | null, step: boolean, kept?: () => void): void {
    this.leaving(() => {
      const moved = (chosen ? keyOf(chosen) : null) !== (this.chosen ? keyOf(this.chosen) : null) || this.editing !== null;
      this.editing = null;
      this.chosen = chosen;
      if (step && !this.two && chosen) this.stepped = true;
      if (step) this.options.showing(chosen ? keyOf(chosen) : null, !this.two && chosen !== null);
      this.draw();
      if (!moved) return;
      // Another skill on the sheet: from its top, faded in where the sheet
      // stands beside the shelf.
      this.sheet.scrollTop = 0;
      if (this.two && chosen) arrive(this.reader.element, "quiet");
    }, kept);
  }

  /** Does `then` once nothing unsaved stands in its way; `kept`, where the
   *  user keeps what is unsaved instead. */
  private leaving(then: () => void, kept?: () => void): void {
    if (!this.editing || !this.editor.changed()) return then();
    const s = this.options.words.skills;
    this.cancelQuestion = this.options.confirm.question({ title: s.discardTitle, what: "", go: s.discard, act: async () => {}, done: then, ...(kept ? { left: kept } : {}) });
  }

  /** Back to the shelf from a sheet standing alone. */
  private back(): void {
    this.leaving(() => {
      this.editing = null;
      if (this.stepped) {
        this.stepped = false;
        history.back();
        return;
      }
      this.chosen = null;
      this.options.showing(null, false);
      this.draw();
    });
  }

  private async click(event: Event): Promise<void> {
    const target = event.target as HTMLElement;
    if (this.state.kind !== "ready") return;
    if (target.closest("[data-skl-add]")) return this.begin({ kept: null, files: [] });
    if (target.closest("[data-skl-import]")) return this.import();
  }

  /** Begins a skill on the sheet: a new one, or one taken in. */
  private begin(opened: SkillOpened): void {
    const login = this.login();
    if (!login || !this.options.calls.edits) return;
    this.leaving(() => {
      const from = this.chosen;
      this.chosen = { kind: "new" };
      // From the shelf standing alone it is a step in, as a row's is.
      const step = !this.two && from === null;
      if (step) this.stepped = true;
      this.write(login, null, opened);
      this.options.showing(keyOf(this.chosen), step);
    });
  }

  private async import(): Promise<void> {
    const login = this.login();
    const pick = this.options.calls.pick;
    if (!pick || !login) return;
    let picked;
    try {
      picked = await pick();
    } catch (error) {
      if (this.same(login)) this.failed(this.options.words.skills.importUnread, error);
      return;
    }
    if (!picked || !this.same(login)) return;
    // A folder of skills, each a folder of its own in it: all taken in.
    const several = skillsIn(picked.files);
    if (several.length) return this.importSeveral(several);
    const named = nameOf(picked.folder);
    this.begin({ kept: null, files: picked.files, ...(skillNameOk(named) ? { named } : {}) });
  }

  /** Takes in the skills of a folder picked, once the user agrees: each
   *  written whole as a new skill, called by the name its SKILL.md gives or
   *  by its folder's. One whose name the account's skills have already, or
   *  that cannot name a skill, is left out and said. */
  private importSeveral(found: { folder: string; files: SkillFile[] }[]): void {
    const login = this.login();
    if (!login) return;
    const s = this.options.words.skills;
    const taken = new Set(this.heads.filter((head) => !head.retired).map((head) => skillKey(head.name)));
    const fresh: { name: string; files: SkillFile[] }[] = [];
    const left: string[] = [];
    for (const one of found) {
      const said = readSkillText(fileText(one.files.find((file) => file.path === SKILL_FILE)!) ?? "").name;
      const name = said !== undefined && skillNameOk(said) ? said : nameOf(one.folder);
      if (!skillNameOk(name) || taken.has(skillKey(name))) {
        left.push(one.folder);
        continue;
      }
      taken.add(skillKey(name));
      fresh.push({ name, files: one.files });
    }
    if (!fresh.length) return this.failed(s.importNone, left.join(s.listed));
    this.cancelQuestion = this.options.confirm.question({
      title: s.importSeveral(fresh.length),
      what: fresh.map((one) => one.name).join(s.listed),
      ...(left.length ? { fields: `<p class="confirm-what">${escape(s.importLeft(left.join(s.listed)))}</p>` } : {}),
      go: s.import,
      gentle: true,
      act: async () => {},
      done: () => void this.writeSeveral(login, fresh),
    });
  }

  /** Writes the skills taken in one after another, the head saying how far
   *  it is; those that were not written are said at the end. */
  private async writeSeveral(login: Login, fresh: { name: string; files: SkillFile[] }[]): Promise<void> {
    const s = this.options.words.skills;
    const failed: string[] = [];
    clearTimeout(this.saidTimer);
    this.said = false;
    for (const [at, one] of fresh.entries()) {
      if (!this.same(login)) return;
      this.status.innerHTML = `<span class="prof-said">${escape(s.importing(at + 1, fresh.length))}</span>`;
      try {
        const done = await this.options.calls.write(login.hubName, login.account, one.name, null, one.files);
        if (done !== true) failed.push(one.name);
      } catch {
        failed.push(one.name);
      }
    }
    if (!this.same(login)) return;
    this.status.innerHTML = "";
    if (failed.length < fresh.length) this.saidNow();
    if (this.same(login)) await this.load(login);
    if (failed.length && this.same(login)) this.failed(s.importFailed, failed.join(s.listed));
  }

  /** Turns the sheet to the fields of the account's own skill read. */
  private edit(): void {
    const login = this.login();
    const read = this.own?.read;
    if (!login || this.chosen?.kind !== "own" || read?.state !== "read") return;
    const kept = read.value;
    this.write(login, kept, { kept: kept.name, files: kept.files, description: kept.description });
  }

  private write(login: Login, kept: SkillFolder | null, opened: SkillOpened): void {
    this.editing = { login, kept };
    const taken = this.heads.filter((head) => !head.retired && head.name !== kept?.name).map((head) => head.name);
    this.editor.open(opened, {
      taken,
      save: (name, files) => this.save(name, files),
      remove: () => {
        const editing = this.editing;
        if (editing?.kept) this.remove(editing.login, editing.kept);
      },
      leave: () => this.leaving(() => this.left()),
    });
    this.draw();
    this.editor.focus();
  }

  /** The fields left: back to the skill read, or, from one begun, to the
   *  first. */
  private left(): void {
    this.editing = null;
    if (this.chosen?.kind === "new") {
      if (!this.two && this.stepped) {
        this.stepped = false;
        history.back();
        return;
      }
      this.chosen = this.two ? this.first() : null;
      this.options.showing(this.chosen ? keyOf(this.chosen) : null, false);
    }
    this.draw();
  }

  /** A new skill is written whole; a kept one is renamed first where its
   *  name was changed, then changed by what differs from the version it was
   *  read at. What the user saves stands, whatever was saved meanwhile (the
   *  user, 2026-11-18: "我们不应该管用户在不在别处修改，直接读现成的就行了"):
   *  a change that meets another version is made again over the one standing
   *  now, and a kept skill deleted meanwhile is written anew as it is here. */
  private async save(name: string, files: SkillFolder["files"]): Promise<void> {
    const editing = this.editing;
    if (!editing) return;
    const { login } = editing;
    let { kept } = editing;
    const calls = this.options.calls;
    if (kept && name !== kept.name) {
      const renamed = await calls.rename(login.hubName, login.account, kept.name, name);
      if (renamed !== true) throw new Error("the skill changed meanwhile");
      kept = await calls.read(login.hubName, login.account, name);
      editing.kept = kept;
    }
    let standing = kept !== null;
    let expected = kept?.version ?? null;
    for (let tries = 1; ; tries += 1) {
      if (!this.same(login)) return;
      const changes = kept && standing && expected !== null ? folderChanges(kept.files, files) : null;
      if (changes && !changes.length) break;
      const done =
        kept && changes && expected !== null
          ? await calls.edit(login.hubName, login.account, kept.name, expected, changes)
          : await calls.write(login.hubName, login.account, name, expected, files);
      if (done === true) break;
      if (tries >= SAVE_TRIES) throw new Error("the skill changed meanwhile");
      if (standing && !(done.current && !done.current.deleted)) {
        standing = false;
        expected = null;
      } else expected = done.current?.version ?? null;
    }
    if (!this.same(login)) return;
    this.saidNow();
    // Another skill came to be written, or this one was left, while it was
    // saved: what stands now is not this save's to close or choose.
    if (this.editing !== editing) return void this.load(login);
    this.editing = null;
    this.own = null;
    this.chosen = { kind: "own", name };
    await this.load(login);
  }

  /** The skill's versions in a menu beside the button, the newest marked;
   *  another chosen is asked to be made the newest again. */
  private async versions(anchor: HTMLElement): Promise<void> {
    const login = this.login();
    const chosen = this.chosen;
    if (!login || chosen?.kind !== "own") return;
    const s = this.options.words.skills;
    let listed: SkillVersionSaid[];
    try {
      listed = (await this.options.calls.versions(login.hubName, login.account, chosen.name)).filter((one) => !one.retired);
    } catch (error) {
      if (this.same(login)) this.failed(s.versionsUnread, error);
      return;
    }
    if (!this.same(login) || this.chosen !== chosen) return;
    const newest = listed[0]?.version;
    if (newest === undefined) return this.failed(s.versionsUnread, "");
    const entries = listed.slice(0, VERSIONS_SHOWN).map((one) => ({ act: `v:${one.version}`, label: s.versionLine(one.version, new Date(one.at), one.by), checked: one.version === newest }));
    menuOf().open(anchor, s.versions, entries, (act) => {
      const version = Number(act.slice("v:".length));
      if (version !== newest) this.restore(login, chosen.name, version);
    });
  }

  /** Makes the version `version` of the skill `name` its newest again, once
   *  the user agrees, and reads it afresh. */
  private restore(login: Login, name: string, version: number): void {
    const s = this.options.words.skills;
    this.cancelQuestion = this.options.confirm.question({
      title: s.restoreTitle(version),
      what: s.restoreWhat,
      go: s.restore,
      gentle: true,
      act: async () => {
        const done = await this.options.calls.restore(login.hubName, login.account, name, version);
        if (done !== true) throw new Error("the skill changed meanwhile");
      },
      done: () => {
        this.own = null;
        this.saidNow();
        void this.load(login);
      },
    });
  }

  private remove(login: Login, kept: SkillFolder): void {
    const s = this.options.words.skills;
    this.cancelQuestion = this.options.confirm.question({
      title: s.removeTitle(kept.name),
      what: s.removeWhat,
      go: s.remove,
      // Removed whatever was saved meanwhile; one gone already is gone.
      act: async () => {
        let expected = kept.version;
        for (let tries = 1; ; tries += 1) {
          const done = await this.options.calls.remove(login.hubName, login.account, kept.name, expected);
          if (done === true || !done.current || done.current.deleted) return;
          if (tries >= SAVE_TRIES) throw new Error("the skill changed meanwhile");
          expected = done.current.version;
        }
      },
      done: () => {
        this.editing = null;
        this.own = null;
        this.chosen = null;
        this.saidNow();
        void this.load(login);
      },
    });
  }

  /** Brings back the skill shown, taken down. */
  private async revive(): Promise<void> {
    const login = this.login();
    const chosen = this.chosen;
    if (!login || chosen?.kind !== "gone") return;
    try {
      const done = await this.options.calls.revive(login.hubName, login.account, chosen.name);
      if (!this.same(login)) return;
      if (done !== true) throw new Error("the skill changed meanwhile");
    } catch (error) {
      if (this.same(login)) this.failed(this.options.words.saveFailed, error);
      return;
    }
    this.own = null;
    this.chosen = { kind: "own", name: chosen.name };
    this.saidNow();
    void this.load(login);
  }

  /** Deletes the skill shown, taken down, and every version of it, once
   *  the user agrees: the one looked at, at the version it was taken down
   *  at. One brought back or made anew under the name meanwhile is left,
   *  and said. */
  private forget(): void {
    const login = this.login();
    const chosen = this.chosen;
    const head = chosen?.kind === "gone" ? this.heads.find((one) => one.retired && one.name === chosen.name) : undefined;
    if (!login || chosen?.kind !== "gone" || !head) return;
    const s = this.options.words.skills;
    let left = false;
    this.cancelQuestion = this.options.confirm.question({
      title: s.forgetTitle(chosen.name),
      what: s.forgetWhat,
      go: s.forget,
      act: async () => {
        left = (await this.options.calls.forget(login.hubName, login.account, chosen.name, head.version)) !== true;
      },
      done: () => {
        if (left) this.failed(s.forgetLeft, "");
        else if (this.chosen === chosen) this.chosen = null;
        if (this.same(login)) void this.load(login);
      },
    });
  }

  /** A switch pressed: shown at once, sent after those pressed before it,
   *  each a change of its own (one skill's, or its source set whole), and
   *  shown as the World answers. False where it was not saved, which is
   *  said. */
  private async switch(pressed: Pressed): Promise<boolean> {
    const login = this.login();
    const source = this.source(pressed.source);
    if (!login || !source) return false;
    const { calls } = this.options;
    this.pressed.push(pressed);
    this.patch(pressed.source);
    const sent = this.sending.then(async () => {
      this.moved += 1;
      try {
        const set = pressed.name === null ? wholeSet(source.source, pressed.on) : null;
        const sources = set
          ? await calls.setSource(login.hubName, login.account, pressed.source, set.enabled, set.off)
          : await calls.setSkill(login.hubName, login.account, pressed.source, pressed.name!, pressed.on);
        if (this.same(login)) this.sources = sources;
      } finally {
        this.moved += 1;
      }
    });
    this.sending = sent.catch(() => {});
    let saved = true;
    try {
      await sent;
      if (!this.same(login)) return true;
      this.saidNow();
    } catch (error) {
      if (!this.same(login)) return false;
      saved = false;
      this.failed(this.options.words.saveFailed, error);
    }
    this.pressed = this.pressed.filter((one) => one !== pressed);
    this.patch(pressed.source);
    return saved;
  }

  /** The source `id` whole, whatever the box finds of it. */
  private source(id: string): SourceShelf | null {
    for (const machine of this.shelfNow().machines) for (const source of machine.sources) if (source.source.id === id) return source;
    return null;
  }

  /** Brings the rows of the source `id`, and the sheet where it shows one
   *  of its skills, to how it stands now, its switches left to slide. */
  private patch(id: string): void {
    const source = this.source(id);
    if (!source) return this.drawShelf();
    this.shelf.patch(this.drawn(), source);
    const chosen = this.chosen;
    if (chosen?.kind !== "found" || chosen.source !== id || this.editing) return;
    const skill = source.items.find((one) => one.item.name === chosen.name);
    if (skill) this.reader.paint(skill.on);
  }

  /** Opens the folder of the account's skills on this computer. */
  private async openShelfFolder(): Promise<void> {
    const here = this.sources?.folders?.here;
    const open = this.options.calls.open;
    if (!here || !open) return;
    try {
      await open(here);
    } catch (error) {
      this.failed(this.options.words.skills.openFailed, error);
    }
  }

  /** Opens the folder of the skill shown on this computer: one of the
   *  account's own in its folder of them, the whole folder where that one
   *  is not written here yet; a found one where it is. */
  private async openFolder(): Promise<void> {
    const open = this.options.calls.open;
    const chosen = this.chosen;
    if (!open || !chosen) return;
    try {
      if (chosen.kind === "found") {
        const at = foundAt(this.shelfNow(), chosen);
        if (at) await open(naturalPath(folderOf(at.source.source, at.skill.item)));
        return;
      }
      const here = this.sources?.folders?.here;
      if (!here || chosen.kind !== "own") return;
      const apart = here.includes("\\") ? "\\" : "/";
      try {
        return await open(`${here}${apart}${chosen.name}`);
      } catch {
        // Not written on this computer yet: its whole folder instead.
      }
      await open(here);
    } catch (error) {
      this.failed(this.options.words.skills.openFailed, error);
    }
  }

  /** Shows the found skill's folder among its computer's files. */
  private browse(): void {
    const chosen = this.chosen;
    const at = chosen?.kind === "found" ? foundAt(this.shelfNow(), chosen) : null;
    if (at) this.options.browse(at.machine.written, folderOf(at.source.source, at.skill.item));
  }

  /** Names a folder of this computer, picked, as a source. */
  private async addFolder(): Promise<void> {
    const login = this.login();
    const { pickPath, nameFolder } = this.options.calls;
    if (!login || !pickPath || !nameFolder) return;
    try {
      const path = await pickPath();
      if (!path || !this.same(login)) return;
      this.moved += 1;
      const sources = await nameFolder(login.hubName, login.account, path, true).finally(() => (this.moved += 1));
      if (!this.same(login)) return;
      this.sources = sources;
      this.saidNow();
      this.draw();
      // Its skills are found by the computer's next look, a moment later.
      window.setTimeout(() => this.same(login) && void this.load(login), 2500);
    } catch (error) {
      if (this.same(login)) this.failed(this.options.words.saveFailed, error);
    }
  }

  /** Names a folder of this computer as a source no longer, once the user
   *  agrees: the computer asked changes its own alone. */
  private dropFolder(id: string): void {
    const login = this.login();
    const source = this.source(id);
    const nameFolder = this.options.calls.nameFolder;
    const here = this.shelfNow().machines.some((machine) => machine.here && machine.sources.some((one) => one.source.id === id));
    if (!login || !source || !nameFolder || !here) return;
    const s = this.options.words.skills;
    this.cancelQuestion = this.options.confirm.question({
      title: s.dropFolderTitle,
      what: source.source.location,
      go: s.dropFolder,
      gentle: true,
      act: async () => {
        this.moved += 1;
        const sources = await nameFolder(login.hubName, login.account, source.source.location, false).finally(() => (this.moved += 1));
        if (this.same(login)) this.sources = sources;
      },
      done: () => {
        this.settle();
        this.draw();
        window.setTimeout(() => this.same(login) && void this.load(login), 2500);
      },
    });
  }

  /** Says, in a sheet over the page, that something did not go through. */
  private failed(title: string, error: unknown): void {
    this.cancelQuestion = this.options.confirm.question({ title, what: typeof error === "string" ? error : detailOf(error), go: this.options.close, gentle: true, act: async () => {}, done: () => {} });
  }

  private saidNow(): void {
    this.said = true;
    clearTimeout(this.saidTimer);
    this.saidTimer = window.setTimeout(() => {
      this.said = false;
      this.drawStatus();
    }, SAID_MS);
    this.drawStatus();
  }

  private drawStatus(): void {
    const { words } = this.options;
    const html = this.said ? `<span class="prof-said" title="${escape(words.skills.takesEffect)}">${escape(words.saved)}</span>` : "";
    if (this.status.innerHTML !== html) this.status.innerHTML = html;
  }
}
