// One skill, read (`./skills-page`): a sheet of the page beside the shelf.
// Its name and when it applies stand at the head; under them its folder as
// an editor shows one: the files' names on a strip, SKILL.md first, and the
// one chosen under it, text as its lines (`../files/text-lines`), a picture
// shown, anything else said by its size. One of the account's own is opened
// in its folder, its versions listed, or edited from here. One found where
// a host keeps its own says which computer and which place it is in, is
// read from that computer, and has its switch here; its folder is opened
// where it is on this computer, and looked at among that computer's files
// where it is on another. One taken down is brought back or deleted for
// good.

import { bytesSaid } from "../bytes";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { TextLines, linesOf } from "../files/text-lines";
import { MemoryLines } from "../longview";
import { SKILL_FILE, fileSize, fileText, type SkillFile, type SkillFolder, type SkillHead } from "../world/skills";
import { ActsMenu } from "./acts-menu";
import type { ProfileWords } from "./profile-words";
import { sourceSaid, type FoundSkill, type MachineShelf, type SourceShelf } from "./skills-model";
import { SwitchChanges, paintSwitch } from "./switch-change";
import { waiting } from "./waiting";

/** What was read of a skill, or how the reading stands. */
export type Reading<T> = { state: "reading" } | { state: "read"; value: T } | { state: "failed"; detail: string; away: boolean };

export type ReaderShown =
  | { kind: "own"; head: SkillHead; read: Reading<SkillFolder> }
  | { kind: "found"; machine: MachineShelf; source: SourceShelf; skill: FoundSkill; read: Reading<string>; /** Its switch only shows how it stands. */ locked: boolean }
  | { kind: "gone"; head: SkillHead };

export interface ReaderSeams {
  /** Back to the shelf, where the sheet stands alone. */
  back(): void;
  /** Edits the account's own skill shown; absent where this device
   *  changes none. */
  edit?: (() => void) | undefined;
  /** Lists its versions beside `anchor`. */
  versions(anchor: HTMLElement): void;
  /** Opens the folder of the skill shown on this computer; absent where
   *  this device has none. */
  openFolder?: (() => void) | undefined;
  /** Looks at the folder of the found skill shown among its computer's
   *  files. */
  browse(): void;
  /** Turns the found skill shown on or off: whether it was saved. */
  use(on: boolean): Promise<boolean>;
  /** Brings back the skill shown, taken down; or deletes it for good. */
  revive(): void;
  forget(): void;
}

/** A file of the folder read: its bytes as they are kept, or the text read
 *  of a found skill's SKILL.md. */
type Held = { path: string; file: SkillFile } | { path: string; text: string };

/** How many files stand on the strip before the rest fold into a menu. */
const FILES_SHOWN = 4;
/** The kinds of picture shown in place, by a file's ending. */
const PICTURES: Record<string, string> = { png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", svg: "image/svg+xml" };
/** The largest picture shown in place. */
const PICTURE_MOST = 4 * 1024 * 1024;

let shared: ActsMenu | null = null;
const menuOf = (): ActsMenu => (shared ??= new ActsMenu());

const ending = (path: string) => (/\.([^./]+)$/.exec(path)?.[1] ?? "").toLowerCase();

export class SkillReader {
  readonly element = document.createElement("article");
  private readonly head = document.createElement("header");
  private readonly body = document.createElement("div");
  private shown: ReaderShown | null = null;
  /** The file read of the folder shown. */
  private file = SKILL_FILE;
  /** The head, what is said under it, the strip and the file as they were
   *  last drawn: each is drawn again only once it would differ, so the
   *  lines keep their place while the rest of the sheet changes. */
  private written = { head: "", said: null as string | null, strip: "", file: null as { path: string; bytes: string } | null };
  private lines: TextLines | null = null;
  private readonly switches = new SwitchChanges();

  constructor(
    private readonly words: ProfileWords,
    private readonly seams: ReaderSeams,
  ) {
    this.element.className = "sks";
    this.head.className = "sks-head";
    this.element.append(this.head, this.body);
    this.element.addEventListener("click", (event) => void this.click(event));
  }

  /** Shows `shown`; the same skill read on keeps the file it was at. */
  show(shown: ReaderShown): void {
    if (!this.shown || keyOf(this.shown) !== keyOf(shown)) this.file = SKILL_FILE;
    this.shown = shown;
    if (shown.kind === "own" && shown.read.state === "read" && !shown.read.value.files.some((file) => file.path === this.file)) this.file = SKILL_FILE;
    if (!this.switches.deferDraw(() => this.draw())) this.draw();
    this.lines?.shown();
  }

  private draw(): void {
    const shown = this.shown;
    if (!shown) return;
    const s = this.words.skills;
    const title = shown.kind === "found" ? shown.skill.item.name : shown.head.name;
    const when = shown.kind === "found" ? shown.skill.item.description : shown.head.description;
    const head = `<div class="sks-bar"><button class="text-button quiet-button sks-back" type="button" data-sks="back">${glyph("back", 15)}<span>${escape(s.back)}</span></button><span class="sks-acts">${this.acts(shown)}</span></div>
      <h2 class="sks-title">${escape(title)}</h2>
      ${when ? `<p class="sks-when">${escape(when)}</p>` : ""}
      ${this.where(shown)}`;
    if (head !== this.written.head) {
      this.written.head = head;
      this.head.innerHTML = head;
    }
    this.element.dataset.kind = shown.kind;
    this.drawBody(shown);
  }

  /** What can be done to the skill shown, at the head's end. */
  private acts(shown: ReaderShown): string {
    const s = this.words.skills;
    switch (shown.kind) {
      case "own": {
        const folder = this.seams.openFolder ? `<button class="icon-button" type="button" data-sks="folder" aria-label="${escape(s.openFolder)}" title="${escape(s.openFolder)}">${glyph("folder-open", 17)}</button>` : "";
        // Which version this is, when and where it was written, where the
        // pointer rests.
        const written = shown.head.at !== null ? ` title="${escape(s.versionLine(shown.head.version, new Date(shown.head.at), shown.head.by))}"` : "";
        const edit = this.seams.edit ? `<button class="text-button" type="button" data-sks="edit">${glyph("edit", 16)}<span>${escape(s.edit)}</span></button>` : "";
        return `${folder}<button class="text-button" type="button" data-sks="versions" data-menu-key="sks-versions" aria-haspopup="menu" aria-expanded="false"${written}>${glyph("versions", 16)}<span>${escape(s.versions)}</span></button>${edit}`;
      }
      case "found": {
        const state = this.switches.state("use", shown.skill.on);
        const here = shown.machine.here && this.seams.openFolder;
        const folder = here
          ? `<button class="icon-button" type="button" data-sks="folder" aria-label="${escape(s.openFolder)}" title="${escape(s.openFolder)}">${glyph("folder-open", 17)}</button>`
          : `<button class="icon-button" type="button" data-sks="browse" aria-label="${escape(s.browse)}" title="${escape(s.browse)}"${shown.machine.online ? "" : " disabled"}>${glyph("folder", 17)}</button>`;
        const held = shown.locked ? ' aria-disabled="true" disabled' : state.busy ? " disabled" : "";
        return `${folder}<button class="sks-use" type="button" role="switch" data-sks-use aria-checked="${state.on}" aria-busy="${state.busy}" title="${escape(shown.locked ? s.switchLocked : s.useSaid)}"${held}><span>${escape(s.given)}</span><span class="switch-track"><span class="switch-knob"></span></span></button>`;
      }
      case "gone":
        return `<button class="text-button danger-text" type="button" data-sks="forget">${escape(s.forget)}</button><button class="text-button" type="button" data-sks="revive">${glyph("unarchive", 16)}<span>${escape(s.revive)}</span></button>`;
    }
  }

  /** Where a found skill is, by its computer's mark and its place's; that
   *  a skill taken down is. */
  private where(shown: ReaderShown): string {
    const s = this.words.skills;
    if (shown.kind === "gone") return `<p class="sks-where"><span class="tag">${escape(s.goneSaid)}</span></p>`;
    if (shown.kind !== "found") return "";
    const said = sourceSaid(shown.source.source, s.plugin);
    const byName = shown.skill.item.by_name ? `<span class="tag" title="${escape(s.byNameSaid(shown.skill.item.name))}">${escape(s.byName)}</span>` : "";
    return `<p class="sks-where" title="${escape(shown.source.source.location)}"><span class="sks-where-one">${glyph(shown.machine.form, 16)}${escape(shown.machine.name)}</span><span class="sks-where-one">${glyph(said.glyph, 16)}${escape(said.place ? `${said.name} ${said.place}` : said.name)}</span>${byName}</p>`;
  }

  /** Under the head: the folder read, or how its reading stands. */
  private drawBody(shown: ReaderShown): void {
    const { words } = this;
    if (shown.kind === "gone") return this.say("");
    if (shown.read.state === "reading") return this.say(waiting({ label: words.reading, shape: "lines", rows: 6 }));
    if (shown.read.state === "failed") {
      const said = shown.read.away && shown.kind === "found" ? words.skills.away(shown.machine.name) : words.readFailed;
      return this.say(`<p class="prof-quiet" title="${escape(shown.read.detail)}">${escape(said)}</p>`);
    }
    const files: Held[] = shown.kind === "found" ? [{ path: SKILL_FILE, text: shown.read.value }] : ordered(shown.read.value.files).map((file) => ({ path: file.path, file }));
    this.folder(files);
  }

  /** Says `html` in place of the folder; nothing, where there is none. */
  private say(html: string): void {
    if (this.written.said === html) return;
    this.written = { ...this.written, said: html, strip: "", file: null };
    this.letGo();
    this.body.className = "sks-said";
    this.body.hidden = !html;
    this.body.innerHTML = html;
  }

  /** The folder: its files' names on the strip, the one read under it. */
  private folder(files: Held[]): void {
    const s = this.words.skills;
    if (this.written.said !== null || !this.body.firstElementChild) {
      this.written = { ...this.written, said: null, strip: "", file: null };
      this.letGo();
      this.body.className = "sks-card";
      this.body.hidden = false;
      this.body.innerHTML = `<nav class="sks-files" aria-label="${escape(s.files)}"></nav><div class="sks-read"></div>`;
    }
    const strip = this.strip(files.map((file) => file.path));
    if (strip !== this.written.strip) {
      this.written.strip = strip;
      const line = this.body.querySelector<HTMLElement>(".sks-files")!;
      line.innerHTML = strip;
      showChosen(line);
    }
    const read = files.find((file) => file.path === this.file) ?? files[0];
    const place = this.body.querySelector<HTMLElement>(".sks-read")!;
    if (!read) {
      this.written.file = null;
      this.letGo();
      place.replaceChildren();
      return;
    }
    const bytes = "text" in read ? read.text : (read.file.data ?? "");
    if (this.written.file?.path === read.path && this.written.file.bytes === bytes) return;
    this.written.file = { path: read.path, bytes };
    this.letGo();
    this.fill(place, read);
  }

  /** The files' names: the first few and the one read, the rest in a menu;
   *  a folder of one file names it alone. */
  private strip(paths: string[]): string {
    const s = this.words.skills;
    if (paths.length < 2) return `<span class="sks-file chosen">${escape(paths[0] ?? SKILL_FILE)}</span>`;
    const first = paths.slice(0, FILES_SHOWN);
    const shown = !paths.includes(this.file) || first.includes(this.file) ? first : [...first.slice(0, FILES_SHOWN - 1), this.file];
    const names = leaves(shown);
    const tabs = shown.map((path, at) => `<button class="sks-file${path === this.file ? " chosen" : ""}" type="button" data-sks-file="${escape(path)}" aria-current="${path === this.file}" title="${escape(path)}">${escape(names[at]!)}</button>`).join("");
    const more = paths.length > shown.length ? `<button class="sks-file sks-file-more" type="button" data-sks="files" data-menu-key="sks-files" aria-haspopup="menu" aria-expanded="false">${escape(s.allFiles(paths.length))}${glyph("chevron", 12)}</button>` : "";
    return `${tabs}${more}`;
  }

  /** One file in `place`: text as its lines, a picture shown, anything
   *  else said by its size. */
  private fill(place: HTMLElement, read: Held): void {
    const { words } = this;
    const text = "text" in read ? read.text : fileText(read.file);
    // How many lines the card keeps where the sheet is low (`skills.css`).
    this.body.style.removeProperty("--sks-lines");
    if (text !== null) {
      const lines = linesOf(text);
      this.body.style.setProperty("--sks-lines", String(lines.length));
      this.lines = new TextLines(new MemoryLines(lines), { path: read.path, label: read.path, held: true, reading: words.reading, failed: words.readFailed });
      place.replaceChildren(this.lines.element);
      return;
    }
    if (!("file" in read)) return place.replaceChildren();
    const { file } = read;
    const picture = PICTURES[ending(file.path)];
    place.innerHTML =
      picture && file.data && fileSize(file) <= PICTURE_MOST
        ? `<div class="sks-picture"><img src="data:${picture};base64,${file.data}" alt="${escape(file.path)}"></div>`
        : `<div class="sks-binary">${glyph("file", 28)}<p>${escape(words.skills.binary(bytesSaid(fileSize(file))))}</p></div>`;
  }

  private letGo(): void {
    this.lines?.destroy();
    this.lines = null;
  }

  private async click(event: Event): Promise<void> {
    const target = event.target as HTMLElement;
    const shown = this.shown;
    if (!shown) return;
    const use = target.closest<HTMLElement>("[data-sks-use]");
    if (use) {
      await this.switches.run("use", use, (on) => this.seams.use(on), () => this.element.querySelector<HTMLElement>("[data-sks-use]"));
      return;
    }
    const path = target.closest<HTMLElement>("[data-sks-file]")?.dataset.sksFile;
    if (path !== undefined) {
      this.file = path;
      return this.draw();
    }
    const act = target.closest<HTMLElement>("[data-sks]");
    switch (act?.dataset.sks) {
      case "back":
        return this.seams.back();
      case "edit":
        return this.seams.edit?.();
      case "versions":
        return this.seams.versions(act);
      case "folder":
        return this.seams.openFolder?.();
      case "browse":
        return this.seams.browse();
      case "revive":
        return this.seams.revive();
      case "forget":
        return this.seams.forget();
      case "files":
        return this.allFiles(act);
    }
  }

  /** Every file of the folder in a menu beside the strip's end. */
  private allFiles(anchor: HTMLElement): void {
    const shown = this.shown;
    if (shown?.kind !== "own" || shown.read.state !== "read") return;
    const entries = ordered(shown.read.value.files).map((file) => ({ act: file.path, label: file.path, checked: file.path === this.file }));
    menuOf().open(anchor, this.words.skills.files, entries, (path) => {
      this.file = path;
      this.draw();
    });
  }

  /** The switch of the found skill shown, brought to how it stands now. */
  paint(on: boolean): void {
    const use = this.element.querySelector<HTMLElement>("[data-sks-use]");
    if (use && use.getAttribute("aria-busy") !== "true" && !(this.shown?.kind === "found" && this.shown.locked)) paintSwitch(use, { on, busy: false });
  }
}

/** What tells the skills shown apart. */
function keyOf(shown: ReaderShown): string {
  return shown.kind === "found" ? `at/${shown.source.source.id}/${shown.skill.item.name}` : `${shown.kind}/${shown.head.name}`;
}

/** Moves a strip of files' names sideways, no further than brings the one
 *  chosen into it. */
export function showChosen(strip: HTMLElement): void {
  const chosen = strip.querySelector<HTMLElement>(".sks-file.chosen");
  if (!chosen) return;
  const from = chosen.getBoundingClientRect().left - strip.getBoundingClientRect().left + strip.scrollLeft;
  if (from < strip.scrollLeft) strip.scrollLeft = from;
  else if (from + chosen.offsetWidth > strip.scrollLeft + strip.clientWidth) strip.scrollLeft = from + chosen.offsetWidth - strip.clientWidth;
}

/** Each path by its last name, with the folder before it where two of them
 *  end alike. */
export function leaves(paths: string[]): string[] {
  const last = (path: string, parts: number) => path.split("/").slice(-parts).join("/");
  return paths.map((path) => (paths.filter((other) => last(other, 1) === last(path, 1)).length > 1 ? last(path, 2) : last(path, 1)));
}

/** A folder's files as they are listed: its SKILL.md first, the rest by
 *  their paths; an empty folder is no file. */
export function ordered(files: SkillFile[]): SkillFile[] {
  return files.filter((file) => file.data !== null).sort((a, b) => Number(b.path === SKILL_FILE) - Number(a.path === SKILL_FILE) || a.path.localeCompare(b.path));
}
