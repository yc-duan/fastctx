// One skill, its folder opened (`world-user-config.md`, 技能): one card on
// the page, its files down the left in the folder's order with SKILL.md
// first, the one chosen washed; beside them that file, written in place.
// SKILL.md is shown as the skill's name (its folder's), when it applies and
// what to do; any other text file is written as it is, in the code face; a
// file whose bytes are not text is said, not shown. A new file is named
// where the list ends. On a phone the list folds into one line naming the
// file, its menu rising from below. Saving changes the folder against the
// version it was read at; what SKILL.md says beyond its name and when it
// applies is kept as it was written. A skill kept lists its versions, one
// of which can be made the newest again.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { bytesSaid } from "../bytes";
import { SKILL_FILE, fileSize, fileText, readSkillText, skillKey, skillNameOk, skillText, textFile, withFields, withInstructions, type SkillFile, type SkillVersionSaid } from "../world/skills";
import { ActsMenu } from "./acts-menu";
import { detailOf } from "./problem";
import type { ProfileWords } from "./profile-words";

/** A skill as it is opened: one kept, at its version, or one not yet kept,
 *  new or taken in from a folder. */
export interface SkillOpened {
  /** Its name as kept, its folder's; none for one not yet kept. */
  kept: string | null;
  files: SkillFile[];
  /** When it applies, as the node reads its SKILL.md; for one kept. */
  description?: string;
  /** A name to start with where its SKILL.md gives none it can be called by. */
  named?: string;
}

export interface SkillEditorSeams {
  /** The names the account's other skills have. */
  taken: string[];
  /** Saves it as `name`, a name other than the one kept renaming it;
   *  throws what went wrong. */
  save(name: string, files: SkillFile[]): Promise<void>;
  /** Asks to delete it; only for one kept. */
  remove(): void;
  /** Goes back to the list. */
  leave(): void;
  /** Every version of it, the newest first; only for one kept. */
  versions?(): Promise<SkillVersionSaid[]>;
  /** Asks to make its version `version` the newest again; only for one
   *  kept. */
  restore?(version: number): void;
  /** Opens its folder on this computer; only for one kept, where this
   *  computer keeps the account's skills as folders. */
  openFolder?(): void;
}

/** One file as it is being written: its text, or its bytes where they are
 *  not text. */
interface Edited {
  path: string;
  text: string | null;
  data: string | null;
  executable: boolean;
}

/** Characters no portable path holds (`fastctx_types::skill_files`). */
const UNPORTABLE = /[\\:*?"<>|\u0000-\u001f]/;
/** How many of its versions a skill lists, the newest first. */
const VERSIONS_SHOWN = 40;

const narrow = matchMedia("(max-width: 760px)");
let shared: ActsMenu | null = null;
const menuOf = (): ActsMenu => (shared ??= new ActsMenu());

export class SkillEditor {
  readonly element = document.createElement("div");
  private files: Edited[] = [];
  private chosen = SKILL_FILE;
  private name = "";
  private description = "";
  private instructions = "";
  /** Its SKILL.md as opened, none for a skill begun here; the name its
   *  front matter gives; and the three fields as they were opened. */
  private source: SkillFile | null = null;
  private frontName: string | undefined;
  private start = { name: "", description: "", instructions: "" };
  private opened: SkillOpened | null = null;
  private seams: SkillEditorSeams | null = null;
  /** What it was as opened, to know whether it changed. */
  private was = "";
  private adding = false;
  private busy = false;

  constructor(private readonly words: ProfileWords) {
    this.element.className = "ske";
    this.element.addEventListener("click", (event) => this.click(event));
    this.element.addEventListener("input", (event) => this.input(event));
    this.element.addEventListener("keydown", (event) => this.key(event));
  }

  open(opened: SkillOpened, seams: SkillEditorSeams): void {
    this.opened = opened;
    this.seams = seams;
    this.files = opened.files
      .filter((file) => file.path !== SKILL_FILE)
      .map((file) => ({ path: file.path, text: fileText(file), data: file.data, executable: !!file.executable }))
      .sort((a, b) => a.path.localeCompare(b.path));
    const skill = opened.files.find((file) => file.path === SKILL_FILE) ?? null;
    const read = readSkillText(skill ? (fileText(skill) ?? "") : "");
    this.source = skill;
    this.frontName = read.name;
    const named = read.name !== undefined && skillNameOk(read.name) ? read.name : (opened.named ?? read.name);
    this.name = opened.kept ?? named ?? "";
    this.description = opened.description ?? read.description ?? "";
    this.instructions = read.instructions;
    this.start = { name: this.name, description: this.description, instructions: this.instructions };
    this.chosen = SKILL_FILE;
    this.adding = false;
    this.busy = false;
    this.was = this.state();
    this.draw();
  }

  /** Takes `kept`, the version just saved, as the one it is changed from
   *  next, what is shown left as it is. */
  saved(kept: { name: string; description: string; files: SkillFile[] }): void {
    if (!this.opened) return;
    const begun = this.opened.kept === null;
    this.opened = { ...this.opened, kept: kept.name, files: kept.files, description: kept.description };
    if (begun) this.drawFoot();
    const skill = kept.files.find((file) => file.path === SKILL_FILE) ?? null;
    const read = readSkillText(skill ? (fileText(skill) ?? "") : "");
    this.source = skill;
    this.frontName = read.name;
    this.start = { name: kept.name, description: kept.description, instructions: read.instructions };
  }

  /** Whether anything was changed since it was opened. */
  changed(): boolean {
    return this.opened !== null && this.state() !== this.was;
  }

  private state(): string {
    return JSON.stringify([this.name, this.description, this.instructions, this.files.map((file) => [file.path, file.text ?? file.data])]);
  }

  private draw(): void {
    const s = this.words.skills;
    this.element.innerHTML = `<button class="text-button quiet-button ske-back" type="button" data-ske="back">${glyph("back", 15)}<span>${escape(s.back)}</span></button>
      <div class="ske-card">
        <nav class="ske-files" aria-label="${escape(s.files)}"></nav>
        <div class="ske-rule" aria-hidden="true"></div>
        <div class="ske-file"></div>
      </div>
      <footer class="ske-foot"></footer>`;
    this.drawFoot();
    this.drawFiles();
    this.drawFile();
  }

  /** What is said under the card and its buttons: its versions and delete
   *  for one kept, and save. */
  private drawFoot(): void {
    const s = this.words.skills;
    const foot = this.element.querySelector<HTMLElement>(".ske-foot");
    if (!foot) return;
    const kept = this.opened?.kept ?? null;
    const folder = kept && this.seams?.openFolder ? `<button class="text-button quiet-button" type="button" data-ske="folder">${glyph("folder-open", 15)}<span>${escape(s.openFolder)}</span></button>` : "";
    foot.innerHTML = `<p class="ske-note" role="alert" hidden></p>${folder}${
      kept
        ? `<button class="text-button quiet-button" type="button" data-ske="versions" data-menu-key="ske-versions" aria-haspopup="menu" aria-expanded="false">${glyph("history", 15)}<span>${escape(s.versions)}</span></button><button class="text-button danger-text" type="button" data-ske="remove">${escape(s.remove)}</button>`
        : ""
    }<button class="sheet-go" type="button" data-ske="save">${escape(s.save)}</button>`;
  }

  /** The folder's files, SKILL.md first, each folder named once above
   *  what is in it; on a phone, one line naming the file chosen. */
  private drawFiles(): void {
    const s = this.words.skills;
    const list = this.element.querySelector<HTMLElement>(".ske-files")!;
    const row = (path: string, depth: number) => {
      const leaf = path.split("/").pop()!;
      const removable = path !== SKILL_FILE;
      return `<li class="ske-row${path === this.chosen ? " chosen" : ""}" style="--depth: ${depth}"><button class="ske-pick" type="button" data-ske-file="${escape(path)}" aria-current="${path === this.chosen}">${glyph(path === SKILL_FILE ? "skill" : "file", 15)}<span class="ske-leaf" title="${escape(path)}">${escape(leaf)}</span></button>${
        removable ? `<button class="icon-button ske-drop" type="button" data-ske-drop="${escape(path)}" title="${escape(s.removeFile)}" aria-label="${escape(`${s.removeFile} ${path}`)}">${glyph("close", 14)}</button>` : ""
      }</li>`;
    };
    const rows = [row(SKILL_FILE, 0)];
    const named = new Set<string>();
    for (const file of this.files) {
      const parts = file.path.split("/");
      for (let depth = 1; depth < parts.length; depth += 1) {
        const folder = parts.slice(0, depth).join("/");
        if (named.has(folder)) continue;
        named.add(folder);
        rows.push(`<li class="ske-folder" style="--depth: ${depth - 1}">${glyph("folder", 15)}<span>${escape(parts[depth - 1]!)}</span></li>`);
      }
      if (file.data !== null) rows.push(row(file.path, parts.length - 1));
    }
    const adding = this.adding
      ? `<li class="ske-adding"><input class="ske-path" type="text" spellcheck="false" autocomplete="off" aria-label="${escape(s.path)}" placeholder="scripts/notes.md"></li>`
      : `<li><button class="text-button quiet-button ske-add" type="button" data-ske="add">${glyph("plus", 15)}<span>${escape(s.addFile)}</span></button></li>`;
    list.innerHTML = `<button class="ske-which" type="button" data-ske="which" data-menu-key="ske-which" aria-haspopup="menu" aria-expanded="false">${glyph(this.chosen === SKILL_FILE ? "skill" : "file", 15)}<span class="ske-leaf">${escape(this.chosen)}</span>${glyph("chevron", 12)}</button><ul class="ske-list">${rows.join("")}${adding}</ul>`;
    if (this.adding) list.querySelector<HTMLInputElement>(".ske-path")?.focus();
  }

  /** The file chosen, written in place. */
  private drawFile(): void {
    const s = this.words.skills;
    const place = this.element.querySelector<HTMLElement>(".ske-file")!;
    if (this.chosen === SKILL_FILE) {
      place.className = "ske-file ske-skill";
      place.innerHTML = `<label class="field ske-field"><span class="field-label">${escape(s.name)}</span><input name="name" type="text" spellcheck="false" autocomplete="off" value="${escape(this.name)}"><span class="field-hint" data-ske-hint="name" hidden></span></label>
        <label class="field ske-field"><span class="field-label">${escape(s.when)}</span><textarea class="ske-text ske-prose ske-when" name="description" rows="2" spellcheck="false">${escape(this.description)}</textarea><span class="field-hint" data-ske-hint="description" hidden></span></label>
        <label class="field ske-field ske-grow"><span class="field-label">${escape(s.instructions)}</span><textarea class="ske-text ske-prose" name="instructions" spellcheck="false">${escape(this.instructions)}</textarea><span class="field-hint" data-ske-hint="instructions" hidden></span></label>`;
      return;
    }
    const file = this.files.find((one) => one.path === this.chosen);
    if (!file) return;
    if (file.text === null) {
      place.className = "ske-file ske-binary";
      place.innerHTML = `${glyph("file", 28)}<p>${escape(s.binary(bytesSaid(fileSize(file))))}</p>`;
      return;
    }
    place.className = "ske-file ske-code";
    place.innerHTML = `<textarea class="ske-text" name="file" spellcheck="false" aria-label="${escape(file.path)}">${escape(file.text)}</textarea>`;
  }

  private click(event: Event): void {
    const target = event.target as HTMLElement;
    const drop = target.closest<HTMLElement>("[data-ske-drop]")?.dataset.skeDrop;
    if (drop !== undefined) return this.drop(drop);
    const path = target.closest<HTMLElement>("[data-ske-file]")?.dataset.skeFile;
    if (path !== undefined) return this.choose(path);
    const act = target.closest<HTMLElement>("[data-ske]");
    switch (act?.dataset.ske) {
      case "back":
        return this.seams?.leave();
      case "remove":
        return this.seams?.remove();
      case "save":
        return void this.save();
      case "add":
        this.adding = true;
        return this.drawFiles();
      case "which":
        return this.which(act);
      case "versions":
        return void this.versions(act);
      case "folder":
        return this.seams?.openFolder?.();
    }
  }

  /** Its versions in a menu beside the button, the newest marked; another
   *  chosen is asked to be made the newest again. */
  private async versions(anchor: HTMLElement): Promise<void> {
    const seams = this.seams;
    if (!seams?.versions || this.busy) return;
    const s = this.words.skills;
    let listed: SkillVersionSaid[];
    try {
      listed = (await seams.versions()).filter((one) => !one.retired);
    } catch (error) {
      return this.say(s.versionsUnread, detailOf(error));
    }
    if (this.seams !== seams) return;
    const newest = listed[0]?.version;
    if (newest === undefined) return this.say(s.versionsUnread, "");
    const entries = listed.slice(0, VERSIONS_SHOWN).map((one) => ({ act: `v:${one.version}`, label: s.versionLine(one.version, new Date(one.at), one.by), checked: one.version === newest }));
    menuOf().open(anchor, s.versions, entries, (act) => {
      const version = Number(act.slice("v:".length));
      if (version !== newest) seams.restore?.(version);
    });
  }

  private input(event: Event): void {
    const field = event.target as HTMLInputElement | HTMLTextAreaElement;
    field.closest(".field")?.querySelector<HTMLElement>(".field-hint")?.setAttribute("hidden", "");
    switch (field.name) {
      case "name":
        this.name = field.value;
        break;
      case "description":
        this.description = field.value;
        break;
      case "instructions":
        this.instructions = field.value;
        break;
      case "file": {
        const file = this.files.find((one) => one.path === this.chosen);
        if (file) file.text = field.value;
        break;
      }
    }
  }

  private key(event: KeyboardEvent): void {
    const field = event.target as HTMLElement;
    if (!field.classList.contains("ske-path")) return;
    if (event.key === "Escape") {
      event.preventDefault();
      this.adding = false;
      this.drawFiles();
      return;
    }
    if (event.key !== "Enter") return;
    event.preventDefault();
    const s = this.words.skills;
    const path = (field as HTMLInputElement).value.trim().replace(/^\/+|\/+$/g, "");
    if (!path) {
      this.adding = false;
      return this.drawFiles();
    }
    if (UNPORTABLE.test(path) || path.split("/").some((part) => !part || part === "." || part === "..")) return this.say(s.pathRule, "");
    if (path === SKILL_FILE || this.files.some((file) => file.path === path || file.path.startsWith(`${path}/`) || path.startsWith(`${file.path}/`))) return this.say(s.pathTaken, "");
    const made = textFile(path, "");
    this.files.push({ path, text: "", data: made.data, executable: false });
    this.files.sort((a, b) => a.path.localeCompare(b.path));
    this.adding = false;
    this.note(null);
    this.choose(path);
  }

  private choose(path: string): void {
    this.chosen = path;
    this.drawFiles();
    this.drawFile();
    this.element.querySelector<HTMLElement>(".ske-file textarea, .ske-file input")?.focus({ preventScroll: true });
  }

  private drop(path: string): void {
    this.files = this.files.filter((file) => file.path !== path);
    if (this.chosen === path) this.chosen = SKILL_FILE;
    this.drawFiles();
    this.drawFile();
  }

  /** A phone's menu of the files, rising from below. */
  private which(anchor: HTMLElement): void {
    const s = this.words.skills;
    const entries = [SKILL_FILE, ...this.files.filter((file) => file.data !== null).map((file) => file.path)].map((path) => ({ act: `file:${path}`, label: path, checked: path === this.chosen }));
    const drop = this.chosen === SKILL_FILE ? [] : [{ act: "drop", icon: "trash" as const, label: s.removeFile, danger: true }];
    menuOf().open(anchor, s.files, [...entries, { rule: true as const }, { act: "add", icon: "plus" as const, label: s.addFile }, ...drop], (act) => {
      if (act === "add") {
        this.adding = true;
        this.drawFiles();
      } else if (act === "drop") this.drop(this.chosen);
      else this.choose(act.slice("file:".length));
    });
  }

  private async save(): Promise<void> {
    const seams = this.seams;
    if (!seams || this.busy) return;
    const s = this.words.skills;
    const name = this.name.trim();
    const description = this.description.trim();
    const wrong = (field: string, text: string) => {
      if (this.chosen !== SKILL_FILE) this.choose(SKILL_FILE);
      const hint = this.element.querySelector<HTMLElement>(`[data-ske-hint="${field}"]`);
      if (!hint) return;
      hint.textContent = text;
      hint.hidden = false;
      hint.closest(".field")?.querySelector<HTMLElement>("input, textarea")?.focus();
    };
    if (!skillNameOk(name)) return wrong("name", s.nameRule);
    if (seams.taken.some((one) => skillKey(one) === skillKey(name))) return wrong("name", s.taken);
    if (!description) return wrong("description", s.whenNeeded);
    if (!this.opened?.kept && !this.instructions.trim()) return wrong("instructions", s.instructionsNeeded);
    const files: SkillFile[] = [
      this.skillFile(name, description),
      ...this.files.map((file) => ({ ...(file.text === null ? { path: file.path, data: file.data } : textFile(file.path, file.text)), ...(file.executable ? { executable: true } : {}) })),
    ];
    this.busy = true;
    const go = this.element.querySelector<HTMLButtonElement>("[data-ske=save]");
    if (go) go.disabled = true;
    this.note(null);
    try {
      await seams.save(name, files);
      this.was = this.state();
    } catch (error) {
      const detail = detailOf(error);
      if (/named .* already/.test(detail)) wrong("name", s.taken);
      else this.say(/changed meanwhile/.test(detail) ? this.words.changedElsewhere : this.words.saveFailed, detail);
    } finally {
      this.busy = false;
      if (go) go.disabled = false;
    }
  }

  /** SKILL.md as it is saved: as it was opened where nothing of it changed;
   *  else its front matter's name and description set where they changed,
   *  its other lines as written, and the instructions after it. One begun
   *  here is written as hosts write one. */
  private skillFile(name: string, description: string): SkillFile {
    const source = this.source;
    const text = source ? fileText(source) : null;
    if (!source || text === null) return textFile(SKILL_FILE, skillText(name, description, this.instructions));
    const start = this.start;
    const fields: Record<string, string> = {};
    // The name its front matter gives follows the folder's where they were
    // the same; one of its own is left as written.
    if (name !== start.name && this.frontName === start.name) fields.name = name;
    if (description !== start.description.trim()) fields.description = description;
    let written = withFields(text, fields);
    if (this.instructions !== start.instructions) written = withInstructions(written, this.instructions);
    if (written === text) return source;
    return { ...textFile(SKILL_FILE, written), ...(source.executable ? { executable: true } : {}) };
  }

  /** Says what went wrong beside the buttons, its own words on hover. */
  private say(text: string, detail: string): void {
    this.note({ text, detail });
  }

  private note(said: { text: string; detail: string } | null): void {
    const note = this.element.querySelector<HTMLElement>(".ske-note");
    if (!note) return;
    note.hidden = !said;
    note.textContent = said?.text ?? "";
    if (said?.detail) note.title = said.detail;
    else note.removeAttribute("title");
  }

  /** Whether a phone's width folds the list. */
  static folded(): boolean {
    return narrow.matches;
  }
}
