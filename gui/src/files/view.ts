// A file opened (`gui-files`): where it is, quiet on the first line beside
// what can be done with it; its name; then the file itself, or its
// changes, whichever the switch under the name chooses. What it holds is
// drawn as its kind asks: text as its lines, as an editor shows them
// (`./text-lines`), read from the machine holding it and followed as it
// changes; a picture as the picture, made small by the machine holding it;
// anything else is said to be opened with this device's program. Its
// changes stand the latest first, each under who made it and when, its
// lines a row to a line; a change is read only when it is opened.
//
// One view serves everywhere a file is opened: beside a machine's folders,
// and in a conversation's side over its parts.

import { inEditor, nativeDocument, recordedChanges } from "../world/editor";
import { t } from "../labels";
import type { DiffRow } from "../conversation/diff";
import { fileKind, leafOf } from "../conversation/file-kind";
import { BookReader } from "./book-reader";
import type { ReadWindow } from "./book-pages";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { LineSource } from "../longview";
import { waiting } from "../app/waiting";
import { changeLine, diffLines, figures, type Named } from "./changed";
import { split, type FileChange } from "./model";
import { TextLines } from "./text-lines";
import type { FilesWords } from "./words";

/** A file's lines as the machine holding it gives them, let go when done. */
export type FileLines = LineSource & { close(): Promise<void> };

export interface ViewSeams {
  lines(machine: string, path: string): Promise<FileLines>;
  /** A picture made small by the machine holding it, as an address an
   *  `<img>` takes. */
  picture?: ((machine: string, path: string, max: number) => Promise<string>) | undefined;
  /** Opens it with this device's program for its kind. */
  outside?: ((machine: string, path: string) => void) | undefined;
  /** Another file a link in it names. */
  open(machine: string, path: string): void;
  /** Whether a failure says the file is not there. */
  gone(error: unknown): boolean;
  /** A failure's original words, for the pointer resting on what says it. */
  detail(error: unknown): string;
  named?: Named | undefined;
}

export type ViewTab = "content" | "changes";

export interface FileViewOptions {
  words: FilesWords;
  seams: ViewSeams;
  machine: string;
  path: string;
  /** Its changes, the latest first. */
  changes: FileChange[];
  /** A dedicated path query on the computer's files page. */
  history?: ReadWindow | undefined;
  tab?: ViewTab | undefined;
  now(): number;
  /** Where it is shown among its machine's folders, offered in the head. */
  folders?: string | undefined;
  /** Its changes are all one conversation's, which is not said on each. */
  own?: boolean | undefined;
  /** It stands on a tab that says its name: its head is one line, where it
   *  is and the switch. */
  tabbed?: boolean | undefined;
}

/** Pixels on the longer side of a picture: twice the widest it is drawn. */
const PICTURE = 1600;
/** The changes open as the list is first shown; the rest open when pressed. */
const OPEN = 3;
/** The changes listed before the earlier ones are only counted. */
const LISTED = 40;

export class FileView {
  readonly element = document.createElement("div");
  private readonly body: HTMLElement;
  private readonly request = new AbortController();
  private source: FileLines | null = null;
  private text: TextLines | null = null;
  private stops: (() => void)[] = [];
  private interrupted = false;
  private tab: ViewTab;
  private changes: FileChange[];
  private readonly history: BookReader | null;
  private count = LISTED;
  /** The changes opened, and those whose lines were read. */
  private readonly opened = new Set<string>();
  private readonly rows = new Map<string, DiffRow[] | null | "reading">();
  private contentDrawn = false;
  private readonly content = document.createElement("div");
  private readonly changed = document.createElement("div");

  constructor(private readonly options: FileViewOptions) {
    const { words, machine, path } = options;
    const { folder, name } = split(path);
    this.changes = options.changes;
    const gone = this.changes[0]?.how === "removed";
    this.tab = options.tab ?? (gone ? "changes" : "content");
    this.history = options.history ? new BookReader(words, options.history, machine, (changes) => {
      this.replaceChanges(changes);
    }, path) : null;
    if (!this.changes.length && !this.history) this.tab = "content";
    for (const change of this.changes.slice(0, OPEN)) this.opened.add(change.id);
    this.element.className = "fx-view";
    // Where it is, quiet, and the way to it among its machine's folders;
    // then its name, with the switch between what it holds and its
    // changes on the same ruled line.
    const place = `${glyph("machine", 14)}<span class="fx-machine">${escape(machine)}</span><span class="fx-folder"><bdi>${escape(folder)}</bdi></span>`;
    const where = options.folders
      ? `<a class="fx-place" href="${escape(options.folders)}" title="${escape(`${words.view.inFolders}\n${machine}  ${path}`)}">${place}</a>`
      : `<span class="fx-place" title="${escape(`${machine}  ${path}`)}">${place}</span>`;
    const out = options.seams.outside ? `<button class="icon-button fx-out" type="button" data-act="outside" aria-label="${escape(words.view.outside)}" title="${escape(words.view.outside)}">${glyph("launch", 16)}</button>` : "";
    const tabs = `<div class="segmented fx-tabs" role="radiogroup" aria-label="${escape(words.view.tabs)}"></div>`;
    this.element.innerHTML = `<header class="fx-head">${
      options.tabbed
        ? `<div class="fx-title fx-brief">${where}<span class="fx-sum"></span>${tabs}${out}</div>`
        : `<div class="fx-where">${where}${out}</div>
        <div class="fx-title"><div class="fx-named"><h2 class="fx-name">${escape(name)}</h2><span class="fx-sum"></span></div>${tabs}</div>`
    }</header>
      <div class="fx-body"></div>`;
    this.body = this.element.querySelector<HTMLElement>(".fx-body")!;
    this.content.className = "fx-content";
    this.changed.className = "fx-changes scroller";
    this.body.append(this.content, this.changed);
    this.element.addEventListener("click", (event) => this.pressed(event));
    this.element.addEventListener("keydown", (event) => {
      const target = event.target as HTMLElement;
      if ((event.key === "Enter" || event.key === " ") && target.matches("[role='button']")) {
        event.preventDefault();
        target.click();
      }
    });
    this.drawTabs();
    this.show();
  }

  get showing(): ViewTab { return this.tab; }

  get reusable(): boolean {
    return !this.request.signal.aborted && !this.interrupted && !!this.text;
  }

  park(): void {}

  shown(): void {
    this.text?.shown();
  }

  leave(): void {
    this.history?.stop();
    this.request.abort();
    for (const stop of this.stops) stop();
    this.stops = [];
    this.text?.destroy();
    this.text = null;
    const source = this.source;
    this.source = null;
    if (source) void source.close().catch((error: unknown) => console.warn("a file's lines could not be let go", error));
  }

  /** Turns it to what it holds, or to its changes where it has any. */
  turn(tab: ViewTab): void {
    if (tab === this.tab || (tab === "changes" && !this.changes.length && !this.history)) return;
    this.tab = tab;
    this.drawTabs();
    this.show();
  }

  /** Its changes as they now stand: drawn again only where they differ. */
  update(changes: FileChange[]): void {
    if (this.history?.ready) {
      if (this.tab === "changes") void this.history.load();
      return;
    }
    this.replaceChanges(changes);
  }

  private replaceChanges(changes: FileChange[]): void {
    const same = changes.length === this.changes.length && changes.every((change, index) => {
      const old = this.changes[index]!;
      return change.id === old.id && change.at === old.at && change.how === old.how && change.session === old.session &&
        change.agent === old.agent && change.seen === old.seen && change.added === old.added && change.removed === old.removed;
    });
    if (same) {
      if (this.history?.ready) this.drawTabs();
      return;
    }
    const first = !this.changes.length;
    this.changes = changes;
    if (first) for (const change of changes.slice(0, OPEN)) this.opened.add(change.id);
    this.drawTabs();
    if (this.tab === "changes") this.drawChanges();
  }

  private drawTabs(): void {
    const { words } = this.options;
    const tabs = this.element.querySelector<HTMLElement>(".fx-tabs")!;
    const sum = this.element.querySelector<HTMLElement>(".fx-sum")!;
    const added = this.changes.reduce((total, change) => total + change.added, 0);
    const removed = this.changes.reduce((total, change) => total + change.removed, 0);
    sum.innerHTML = this.changes.length && (!this.history || this.history.ready && !this.history.partial) ? figures(added, removed) : "";
    tabs.hidden = !this.changes.length && !this.history;
    const tab = (id: ViewTab, said: string) => `<button type="button" class="segment${id === this.tab ? " chosen" : ""}" role="radio" aria-checked="${id === this.tab}" data-tab="${id}">${escape(said)}</button>`;
    // How many changes is said only where there are several.
    const showCount = !this.history || (this.history.ready && !this.history.partial);
    tabs.innerHTML = `${tab("content", words.view.content)}${tab("changes", words.view.changes(showCount && this.changes.length > 1 ? this.changes.length : 0))}`;
  }

  private show(): void {
    this.content.hidden = this.tab !== "content";
    this.changed.hidden = this.tab !== "changes";
    if (this.tab === "content") {
      if (!this.contentDrawn) {
        this.contentDrawn = true;
        void this.read();
      }
    } else {
      this.drawChanges();
      if (this.history) void this.history.load();
    }
  }

  private pressed(event: MouseEvent): void {
    const target = event.target as HTMLElement;
    const { machine, path, seams } = this.options;
    const act = target.closest<HTMLElement>("[data-act]");
    if (act?.dataset.act === "outside" || act?.dataset.act === "openNative") {
      if (nativeDocument({ kind: "file", machine, path })) return;
      return seams.outside?.(machine, path);
    }
    if (act?.dataset.act === "compare") {
      const change = this.changes.find((step) => step.id === act.closest<HTMLElement>("[data-change]")?.dataset.change);
      if (change) recordedChanges(machine, path, [change]);
      return;
    }
    const tab = target.closest<HTMLElement>("[data-tab]")?.dataset.tab as ViewTab | undefined;
    if (tab) {
      if (tab === this.tab) return;
      this.tab = tab;
      this.drawTabs();
      this.show();
      return;
    }
    if (target.closest("[data-show-changes]")) {
      this.count += LISTED;
      this.drawChanges();
      return;
    }
    if (target.closest(".fx-change-head a")) return;
    const head = target.closest<HTMLElement>(".fx-change-head");
    if (head) {
      const section = head.parentElement!;
      const id = section.dataset.change!;
      const open = !this.opened.has(id);
      if (open) this.opened.add(id);
      else this.opened.delete(id);
      head.setAttribute("aria-expanded", String(open));
      if (open) this.fill(section, id);
      void section.offsetHeight;
      section.classList.toggle("open", open);
      return;
    }
  }

  // The changes.

  private drawChanges(): void {
    this.displayChanges();
    if (this.history) this.changed.append(this.history.element);
  }

  private displayChanges(): void {
    const { words, seams } = this.options;
    const now = this.options.now();
    if (!this.changes.length) {
      this.changed.innerHTML = `<p class="fx-note">${escape(words.view.noChanges)}</p>`;
      return;
    }
    const listed = this.changes.slice(0, this.count);
    // A conversation's one change of the file needs no line of its own: the
    // head already says how many lines.
    const lone = !!this.options.own && this.changes.length === 1;
    // One change with its lines is a card that fills the place, as the
    // file's own lines do; several are a list of them.
    this.changed.classList.toggle("fx-one", this.changes.length === 1 && !!this.changes[0]!.rows);
    this.changed.innerHTML = `${listed
      .map((change) => {
        const line = changeLine(this.options.own ? { ...change, session: null, agent: null, from: null } : change, words, seams.named, now);
        // What has no lines kept is its line alone: nothing opens under it.
        if (!change.rows) return `<section class="fx-change bare"><div class="fx-change-line">${line}</div></section>`;
        const open = lone || this.opened.has(change.id);
        const head = lone ? "" : `<div class="fx-change-head" role="button" tabindex="0" aria-expanded="${open}">${line}${glyph("chevron", 16)}</div>`;
        return `<section class="fx-change${open ? " open" : ""}" data-change="${escape(change.id)}">${head}<div class="fx-change-fold"><div class="fx-change-body"></div></div></section>`;
      })
      .join("")}${this.changes.length > this.count ? `<button class="text-button fx-note" type="button" data-show-changes>${escape(words.view.earlier(this.changes.length - this.count))}</button>` : ""}`;
    for (const section of this.changed.querySelectorAll<HTMLElement>(".fx-change.open")) this.fill(section, section.dataset.change!);
  }

  /** Draws an opened change's lines, read the first time it is opened. */
  private fill(section: HTMLElement, id: string): void {
    const { words, path } = this.options;
    const body = section.querySelector<HTMLElement>(".fx-change-body")!;
    const change = this.changes.find((at) => at.id === id);
    if (!change) return;
    if (inEditor() && change.rows) {
      body.innerHTML = `<button class="text-button" type="button" data-act="compare">${t("比较记录片段", "Compare recorded hunks")}</button>`;
      return;
    }
    const held = this.rows.get(id);
    const note = (text: string) => `<p class="fx-note">${escape(text)}</p>`;
    if (held === "reading") return;
    if (held !== undefined) {
      body.innerHTML = held === null || !held.length ? note(change.seen ? words.view.seenOnly : change.uncounted ? words.view.uncounted : words.view.notKept) : diffLines(held, path, words);
      return;
    }
    if (!change.rows) {
      this.rows.set(id, null);
      return this.fill(section, id);
    }
    this.rows.set(id, "reading");
    body.innerHTML = waiting({ label: words.view.reading, shape: "lines", rows: Math.min(8, Math.max(2, change.added + change.removed)) });
    void change.rows().then(
      (rows) => rows,
      () => null,
    ).then((rows) => {
      if (this.request.signal.aborted) return;
      this.rows.set(id, rows);
      const still = [...this.changed.querySelectorAll<HTMLElement>(".fx-change")].find((at) => at.dataset.change === id);
      if (still) this.fill(still, id);
    });
  }

  // What the file holds.

  private async read(): Promise<void> {
    const { options } = this;
    const { words, machine, path, seams } = options;
    const { signal } = this.request;
    if (this.changes[0]?.how === "removed") return this.say(words.view.removed);
    if (inEditor()) {
      this.content.innerHTML = `<div class="studio-path"><button class="text-button" type="button" data-act="openNative">${t("在 VS Code 中打开", "Open in VS Code")}</button></div>`;
      nativeDocument({ kind: "file", machine, path });
      return;
    }
    const kind = fileKind(path);
    if (kind === "picture") return this.picture();
    if (kind === "outside") return this.outside();
    this.content.innerHTML = waiting({ label: words.view.reading, shape: "lines", rows: 8 });
    let source: FileLines;
    try {
      source = await seams.lines(machine, path);
    } catch (error) {
      if (!signal.aborted) this.fail(error);
      return;
    }
    if (signal.aborted) {
      void source.close().catch(() => {});
      return;
    }
    this.source = source;
    const watch = source.interruptions?.((broken) => { this.interrupted = broken !== null; });
    if (watch) this.stops.push(watch);
    this.showLines(source);
  }

  private say(text: string, title = ""): void {
    const note = document.createElement("p");
    note.className = "fx-note";
    note.textContent = text;
    note.title = title;
    this.content.replaceChildren(note);
  }

  private fail(error: unknown): void {
    const { words } = this.options;
    this.say(this.options.seams.gone(error) ? words.view.missing : words.view.failed, this.options.seams.detail(error));
  }

  private picture(): void {
    const { words, machine, path, seams } = this.options;
    if (!seams.picture) return this.outside();
    this.content.innerHTML = waiting({ label: words.view.reading, shape: "lines", rows: 6 });
    void seams.picture(machine, path, PICTURE).then(
      (address) => {
        if (this.request.signal.aborted) return;
        const figure = document.createElement("figure");
        figure.className = "fx-picture scroller";
        const image = document.createElement("img");
        image.alt = leafOf(path);
        image.src = address;
        figure.append(image);
        this.content.replaceChildren(figure);
      },
      (error: unknown) => {
        if (!this.request.signal.aborted) this.fail(error);
      },
    );
  }

  /** A file that is no text and no picture: this device's program has it. */
  private outside(): void {
    const { words, seams } = this.options;
    this.content.innerHTML = `<div class="fx-outside">${glyph("file", 28)}<p>${escape(words.view.notShown)}</p>${seams.outside ? `<button class="quiet-button" type="button" data-act="outside">${escape(words.view.openWith)}</button>` : ""}</div>`;
  }

  /** The file as its lines, as an editor shows them. */
  private showLines(source: FileLines): void {
    const { words, path, seams } = this.options;
    const text = new TextLines(source, {
      path,
      label: leafOf(path),
      reading: words.view.reading,
      failed: (error) => (seams.gone(error) ? words.view.missing : words.view.failed),
      detail: (error) => seams.detail(error),
      interrupted: words.view.interrupted,
    });
    text.element.classList.add("fx-lines");
    this.text = text;
    this.content.replaceChildren(text.element);
  }
}
