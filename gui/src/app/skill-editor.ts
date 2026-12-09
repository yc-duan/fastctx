// One of the account's skills, written (`./skills-page`): the sheet beside
// the shelf turned to its fields. Its name (its folder's) and when it
// applies stand first, whatever file is shown; under them the folder's
// card as it is read (`./skill-folder`): the tree of its files, and the
// one chosen written in the code face, SKILL.md as what to do, any other
// text file as it is; a file whose bytes are not text is said, not shown.
// A new file is named, and the one chosen taken out, at the card's head. Saving
// changes the folder against the version it was read at; what SKILL.md says
// beyond its name and when it applies is kept as it was written. The foot
// holds deleting one kept, leaving without saving, and saving: the sheet's
// one solid button.

import { bytesSaid } from "../bytes";
import { isMarkdown } from "../conversation/file-kind";
import type { FilesWords } from "../files/words";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { SKILL_FILE, fileSize, fileText, readSkillText, skillKey, skillNameOk, skillText, textFile, withFields, withInstructions, type SkillFile } from "../world/skills";
import { detailOf } from "./problem";
import type { ProfileWords } from "./profile-words";
import { FolderCard } from "./skill-folder";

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
  /** Leaves without saving. */
  leave(): void;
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
export class SkillEditor {
  readonly element = document.createElement("form");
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
  private readonly card: FolderCard;

  constructor(
    private readonly words: ProfileWords,
    fileWords: FilesWords,
  ) {
    this.element.className = "ske";
    this.card = new FolderCard(words.skills, fileWords, (path) => this.choose(path));
    this.element.noValidate = true;
    this.element.addEventListener("submit", (event) => event.preventDefault());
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
    this.element.inert = false;
    this.element.removeAttribute("aria-busy");
    this.was = this.state();
    this.draw();
  }

  /** Whether anything was changed since it was opened. */
  changed(): boolean {
    return this.opened !== null && this.state() !== this.was;
  }

  /** The field a skill begun here is named in, taken up. */
  focus(): void {
    this.element.querySelector<HTMLInputElement>(this.opened?.kept ? "textarea[name=instructions]" : "input[name=name]")?.focus({ preventScroll: true });
  }

  private state(): string {
    return JSON.stringify([this.name, this.description, this.instructions, this.files.map((file) => [file.path, file.text ?? file.data])]);
  }

  private draw(): void {
    const s = this.words.skills;
    const kept = this.opened?.kept ?? null;
    this.element.innerHTML = `<div class="ske-top">
        <label class="field ske-field"><span class="field-label">${escape(s.name)}</span><input name="name" type="text" spellcheck="false" autocomplete="off" value="${escape(this.name)}"><span class="field-hint" data-ske-hint="name" hidden></span></label>
        <label class="field ske-field"><span class="field-label">${escape(s.when)}</span><textarea class="ske-text ske-when" name="description" rows="2" spellcheck="false">${escape(this.description)}</textarea><span class="field-hint" data-ske-hint="description" hidden></span></label>
      </div>
      <div class="ske-card"></div>
      <span class="field-hint" data-ske-hint="instructions" hidden></span>
      <footer class="ske-foot">${kept ? `<button class="text-button danger-text ske-remove" type="button" data-ske="remove">${escape(s.remove)}</button>` : ""}<p class="ske-note" role="alert" hidden></p><button class="text-button" type="button" data-ske="cancel">${escape(s.cancel)}</button><button class="sheet-go" type="button" data-ske="save">${escape(s.save)}</button></footer>`;
    this.element.querySelector(".ske-card")!.append(this.card.element);
    this.drawFiles();
    this.drawFile();
  }

  /** The folder's files; an empty folder is no file. */
  private paths(): string[] {
    return [SKILL_FILE, ...this.files.filter((file) => file.data !== null).map((file) => file.path)];
  }

  /** The folder's card: its tree and the path of the file chosen; at the
   *  head's end a new file's name, and taking the chosen one out. */
  private drawFiles(): void {
    const s = this.words.skills;
    const { card } = this;
    card.element.classList.toggle("naming", this.adding);
    card.show(this.opened?.kept ?? "skill", this.paths(), this.chosen);
    const add = this.adding
      ? `<input class="ske-path" type="text" spellcheck="false" autocomplete="off" aria-label="${escape(s.path)}" placeholder="scripts/notes.md">`
      : `<button class="icon-button ske-add" type="button" data-ske="add" aria-label="${escape(s.addFile)}" title="${escape(s.addFile)}">${glyph("plus", 16)}</button>`;
    const drop = this.chosen === SKILL_FILE ? "" : `<button class="icon-button ske-drop" type="button" data-ske="drop" aria-label="${escape(s.removeFile)}" title="${escape(s.removeFile)}">${glyph("trash", 16)}</button>`;
    card.acts.innerHTML = `${add}${drop}`;
    if (this.adding) card.acts.querySelector<HTMLInputElement>(".ske-path")?.focus();
  }

  /** The file chosen, written in the card. */
  private drawFile(): void {
    const s = this.words.skills;
    const place = document.createElement("div");
    place.className = "ske-file";
    this.card.body.replaceChildren(place);
    if (this.chosen === SKILL_FILE) {
      place.innerHTML = `<textarea class="ske-text" name="instructions" spellcheck="false" aria-label="${escape(s.instructions)}" placeholder="${escape(s.instructions)}">${escape(this.instructions)}</textarea>`;
      return;
    }
    const file = this.files.find((one) => one.path === this.chosen);
    if (!file) return;
    if (file.text === null) {
      place.className = "ske-file ske-binary";
      place.innerHTML = `${glyph("file", 28)}<p>${escape(s.binary(bytesSaid(fileSize(file))))}</p>`;
      return;
    }
    // Its lines wrap as they do where it is read: Markdown's alone.
    place.innerHTML = `<textarea class="ske-text" name="file" spellcheck="false" wrap="${isMarkdown(file.path) ? "soft" : "off"}" aria-label="${escape(file.path)}">${escape(file.text)}</textarea>`;
  }

  private click(event: Event): void {
    const act = (event.target as HTMLElement).closest<HTMLElement>("[data-ske]");
    switch (act?.dataset.ske) {
      case "cancel":
        return this.seams?.leave();
      case "remove":
        return this.seams?.remove();
      case "save":
        return void this.save();
      case "add":
        this.adding = true;
        return this.drawFiles();
      case "drop":
        return this.drop(this.chosen);
    }
  }

  private input(event: Event): void {
    const field = event.target as HTMLInputElement | HTMLTextAreaElement;
    this.hint(field.name, null);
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
    this.adding = false;
    this.drawFiles();
    this.drawFile();
    this.element.querySelector<HTMLElement>(".ske-file textarea")?.focus({ preventScroll: true });
  }

  private drop(path: string): void {
    this.files = this.files.filter((file) => file.path !== path);
    if (this.chosen === path) this.chosen = SKILL_FILE;
    this.drawFiles();
    this.drawFile();
  }

  /** Says under a field what is wrong with it, or nothing. */
  private hint(field: string, text: string | null): void {
    const hint = this.element.querySelector<HTMLElement>(`[data-ske-hint="${field}"]`);
    if (!hint) return;
    hint.textContent = text ?? "";
    hint.hidden = text === null;
  }

  private async save(): Promise<void> {
    const seams = this.seams;
    if (!seams || this.busy) return;
    const s = this.words.skills;
    const name = this.name.trim();
    const description = this.description.trim();
    const wrong = (field: string, text: string) => {
      if (field === "instructions" && this.chosen !== SKILL_FILE) this.choose(SKILL_FILE);
      this.hint(field, text);
      this.element.querySelector<HTMLElement>(`[name="${field}"]`)?.focus();
    };
    if (!skillNameOk(name)) return wrong("name", s.nameRule);
    if (seams.taken.some((one) => skillKey(one) === skillKey(name))) return wrong("name", s.taken);
    if (!description) return wrong("description", s.whenNeeded);
    if (!this.opened?.kept && !this.instructions.trim()) return wrong("instructions", s.instructionsNeeded);
    const files: SkillFile[] = [
      this.skillFile(name, description),
      ...this.files.map((file) => ({ ...(file.text === null ? { path: file.path, data: file.data } : textFile(file.path, file.text)), ...(file.executable ? { executable: true } : {}) })),
    ];
    // While it is saved nothing of it is written on: what is typed after
    // the save was sent would be neither saved nor kept.
    const opened = this.opened;
    const go = this.element.querySelector<HTMLButtonElement>("[data-ske=save]");
    this.busy = true;
    this.element.inert = true;
    this.element.setAttribute("aria-busy", "true");
    if (go) go.disabled = true;
    this.note(null);
    let failed: unknown = null;
    try {
      await seams.save(name, files);
    } catch (error) {
      failed = error ?? new Error("not saved");
    }
    // Another skill was opened here meanwhile: it is not this save's.
    if (this.opened !== opened) return;
    this.busy = false;
    this.element.inert = false;
    this.element.removeAttribute("aria-busy");
    if (go) go.disabled = false;
    if (failed === null) {
      this.was = this.state();
      return;
    }
    const detail = detailOf(failed);
    if (/named .* already/.test(detail)) wrong("name", s.taken);
    else this.say(/changed meanwhile/.test(detail) ? this.words.changedElsewhere : this.words.saveFailed, detail);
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
}
