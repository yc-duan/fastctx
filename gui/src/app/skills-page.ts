// The account's skills (`world-user-config.md`, 技能; `world-gui.md`, 智能体页):
// a section of the agents page beside the prompt and the MCP servers, its
// head the page's name and the account's pill. Each skill a row, its name
// and when it applies; a row opens its folder in place (`./skill-editor`),
// 「新建」 writes another, 「导入」 takes in a folder from this device. What
// the conversations working for the account are told follows each change
// at once; the folder on each of the account's own computers follows too.
// Beside 「导入」, the folder's mark opens this computer's folder of them
// in its file manager, and a question mark beside it shows, while the
// pointer rests there, a short film of how the account's computers keep
// the folders alike. Under them, the sources of skills found where hosts
// keep their own on the account's computers, each used where it is, or not.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { Film } from "../film/film";
import { skillsFilm } from "../film/skills";
import type { Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import { folderChanges, skillNameOk, type SkillCalls, type SkillFolder, type SkillListed, type SkillSources } from "../world/skills";
import type { Confirm } from "./confirm";
import { AccountChoice, loginKey } from "./profile-account";
import type { ProfileWords } from "./profile-words";
import { detailOf } from "./problem";
import type { Page } from "./shell";
import { effect } from "./signals";
import { SkillEditor, type SkillOpened } from "./skill-editor";
import type { Store } from "./store";
import { waiting } from "./waiting";

export interface SkillsPageOptions {
  store: Store;
  head(title: string, actions?: string): string;
  words: ProfileWords;
  calls: SkillCalls;
  confirm: Confirm;
  close: string;
}

type State = { kind: "none" } | { kind: "reading" } | { kind: "failed"; detail: string } | { kind: "ready"; skills: SkillListed[] };

const SAID_MS = 2400;
/** How many times a change is made over the version standing now before it
 *  is given up: a deleted skill written anew can take three, against a hub
 *  of an earlier release. */
const SAVE_TRIES = 4;

export class SkillsPage implements Page {
  readonly element: HTMLElement;
  readonly title: string;
  /** The body, scrolling on its own. */
  private readonly body: HTMLElement;
  /** What became of the last change, in the head. */
  private readonly status: HTMLElement;
  private readonly choice: AccountChoice;
  private readonly editor: SkillEditor;
  /** The skill open in place of the list, and as it was last read. */
  private editing: { login: Login; kept: SkillFolder | null } | null = null;
  private readonly stop: () => void;
  private state: State = { kind: "none" };
  /** The sources found on the account's computers; none until read, or
   *  where they cannot be. */
  private sources: SkillSources | null = null;
  private shownLogin: string | null = null;
  /** The film under the question mark, made afresh each time it shows. */
  private film: Film | null = null;
  private said = false;
  private saidTimer = 0;

  constructor(private readonly options: SkillsPageOptions) {
    const { words } = options;
    this.title = words.sections.skills;
    this.choice = new AccountChoice(words, (login) => void this.load(login));
    this.editor = new SkillEditor(words);
    this.element = document.createElement("div");
    this.element.className = "prof-page skl-page";
    this.element.innerHTML = `${options.head(`<h1 class="page-title">${escape(this.title)}</h1><span class="skl-account-place"></span>`, `<span class="prof-status" role="status"></span>`)}
      <div class="host-prefs skl-body scroller"></div>`;
    this.element.querySelector(".skl-account-place")!.replaceWith(this.choice.element);
    this.status = this.element.querySelector<HTMLElement>(".prof-status")!;
    this.body = this.element.querySelector<HTMLElement>(".skl-body")!;
    this.body.addEventListener("click", (event) => void this.click(event));
    this.body.addEventListener("pointerover", (event) => this.helpShown(event));
    this.body.addEventListener("focusin", (event) => this.helpShown(event));
    this.stop = effect(() => this.draw(options.store.world.get()));
  }

  leave(): void {
    this.stop();
    clearTimeout(this.saidTimer);
    this.choice.leave();
    this.film?.destroy();
    this.film?.element.remove();
    this.film = null;
  }

  /** The account pill as the World now stands, and the account's skills
   *  read again once another is chosen. */
  private draw(world: WorldNow | null): void {
    this.choice.draw(world);
    const login = this.choice.chosen();
    if (login && loginKey(login) !== this.shownLogin) void this.load(login);
  }

  private async load(login: Login): Promise<void> {
    const key = loginKey(login);
    // Another account's skills: the one open was this one's.
    if (this.shownLogin !== null && this.shownLogin !== key) {
      this.editing = null;
      this.sources = null;
    }
    this.shownLogin = key;
    if (this.state.kind !== "ready") {
      this.state = { kind: "reading" };
      this.render();
    }
    const sources = this.options.calls.sources(login.hubName, login.account).catch(() => null);
    try {
      const skills = await this.options.calls.list(login.hubName, login.account);
      if (this.shownLogin !== key) return;
      this.state = { kind: "ready", skills };
      void this.loadSources(key, sources);
    } catch (error) {
      if (this.shownLogin === key) this.state = { kind: "failed", detail: detailOf(error) };
    }
    this.render();
  }

  /** The sources, and whether the skills are folders, once read. */
  private async loadSources(key: string, asked: Promise<SkillSources | null>): Promise<void> {
    const sources = await asked;
    if (this.shownLogin !== key) return;
    this.sources = sources;
    this.render();
  }

  /** The marks before 「导入」 where the skills are folders: the folder's,
   *  which opens it, where this device is a computer that keeps them; and
   *  the question mark, its film in a card drawn in once it shows. */
  private folderMarks(): string {
    const folders = this.sources?.folders;
    if (!folders) return "";
    const s = this.options.words.skills;
    const here = this.options.calls.open ? folders.here : null;
    const open = here
      ? `<button class="icon-button skl-open" type="button" data-skl-folder aria-label="${escape(s.openFolder)}" title="${escape(s.openFolderAt(here))}">${glyph("folder-open", 17)}</button>`
      : "";
    return `${open}<span class="skl-help"><button class="icon-button skl-help-mark" type="button" aria-label="${escape(s.help)}">${glyph("help", 17)}</button><span class="skl-help-card" role="tooltip"></span></span>`;
  }

  /** The question mark shown, by a pointer coming to it or focus (a tap,
   *  on a touch screen): its film from the start. */
  private helpShown(event: Event): void {
    const help = (event.target as HTMLElement).closest<HTMLElement>(".skl-help");
    if (!help) return;
    const from = (event as FocusEvent).relatedTarget as Node | null;
    if (from && help.contains(from)) return;
    // The film before stops and leaves the card: a destroyed film is still
    // where it was put.
    this.film?.destroy();
    this.film?.element.remove();
    const s = this.options.words.skills;
    this.film = new Film(() => skillsFilm(s.film), s.help, false, "wide");
    this.placeFilm();
  }

  /** The film, alone, in the question mark's card, which a drawing made
   *  anew. */
  private placeFilm(): void {
    const card = this.body.querySelector<HTMLElement>(".skl-help-card");
    if (card && this.film && this.film.element.parentElement !== card) card.replaceChildren(this.film.element);
  }

  /** Opens the folder of the skills on this computer, or that of the skill
   *  `name` in it: the whole folder where that one is not written here yet. */
  private async openFolder(name: string | null): Promise<void> {
    const here = this.sources?.folders?.here;
    const open = this.options.calls.open;
    if (!here || !open) return;
    const apart = here.includes("\\") ? "\\" : "/";
    try {
      if (name !== null) {
        try {
          return await open(`${here}${apart}${name}`);
        } catch {
          // Not written on this computer yet: its whole folder instead.
        }
      }
      await open(here);
    } catch (error) {
      this.options.confirm.ask({ title: this.options.words.skills.openFailed, what: detailOf(error), go: this.options.close, gentle: true, act: async () => {}, done: () => {} });
    }
  }

  /** The sources found on the account's computers: each its label, where it
   *  is and how many skills it holds, used or not. */
  private sourcesSection(): string {
    const found = this.sources?.sources ?? [];
    if (!found.length) return "";
    const s = this.options.words.skills;
    const rows = found
      .map(
        (source) => `<li class="skl-source"><span class="skl-name" title="${escape(source.location)}">${escape(source.label)}</span><span class="skl-when" title="${escape(source.items.map((item) => item.name).join(", "))}">${escape(s.sourceSaid(source.machine, source.items.length))}</span><button class="text-button quiet-button" type="button" data-skl-source="${escape(source.id)}" data-on="${source.enabled ? "0" : "1"}">${escape(source.enabled ? s.sourceDrop : s.sourceUse)}</button></li>`,
      )
      .join("");
    return `<section class="home-section skl-section skl-sources"><h2 class="section-title skl-title"><span>${escape(s.sourcesTitle)}</span></h2><p class="prof-quiet skl-sources-said">${escape(s.sourcesSaid)}</p><ul class="skl-rows">${rows}</ul></section>`;
  }

  private render(): void {
    const { words } = this.options;
    const state = this.state;
    if (this.editing) {
      if (this.editor.element.parentElement?.parentElement !== this.body) {
        this.body.innerHTML = `<div class="prof-board hp-board skl-board skl-editing"></div>`;
        this.body.firstElementChild!.append(this.editor.element);
      }
      this.drawStatus();
      return;
    }
    const s = words.skills;
    let html: string;
    switch (state.kind) {
      case "none":
        html = "";
        break;
      case "reading":
        html = waiting({ label: words.reading, shape: "rows", rows: 3 });
        break;
      case "failed":
        html = `<p class="prof-quiet prof-board hp-first" title="${escape(state.detail)}">${escape(words.readFailed)}</p>`;
        break;
      case "ready": {
        const add = `${this.options.calls.pick ? `<button class="text-button quiet-button skl-import" type="button" data-skl-import>${glyph("folder", 15)}<span>${escape(s.import)}</span></button>` : ""}<button class="text-button quiet-button skl-add" type="button" data-skl-add>${glyph("plus", 15)}<span>${escape(s.add)}</span></button>`;
        const rows = state.skills.length
          ? `<ul class="skl-rows">${state.skills.map((skill) => this.row(skill)).join("")}</ul>`
          : `<div class="skl-none">${glyph("skill", 40)}<p class="prof-quiet">${escape(s.none)}</p></div>`;
        html = `<div class="prof-board hp-board skl-board"><section class="home-section skl-section"><h2 class="section-title skl-title"><span class="skl-said">${escape(this.title)}</span>${this.folderMarks()}${add}</h2>${rows}</section>${this.sourcesSection()}</div>`;
        break;
      }
    }
    if (this.body.innerHTML !== html) this.body.innerHTML = html;
    this.placeFilm();
    this.drawStatus();
  }

  /** A skill: its name, and when it applies. */
  private row(skill: SkillListed): string {
    return `<li><button class="skl-row" type="button" data-skl-open="${escape(skill.name)}">
        <span class="skl-name" title="${escape(skill.name)}">${escape(skill.name)}</span>
        <span class="skl-when" title="${escape(skill.description)}">${escape(skill.description)}</span>
      </button></li>`;
  }

  private async click(event: Event): Promise<void> {
    const target = event.target as HTMLElement;
    const state = this.state;
    const login = this.choice.chosen();
    if (state.kind !== "ready" || !login || this.editing) return;
    if (target.closest("[data-skl-folder]")) return this.openFolder(null);
    const source = target.closest<HTMLButtonElement>("[data-skl-source]");
    if (source) {
      source.disabled = true;
      try {
        this.sources = await this.options.calls.useSource(login.hubName, login.account, source.dataset.sklSource ?? "", source.dataset.on === "1");
        this.saidNow();
      } catch (error) {
        this.options.confirm.ask({ title: this.options.words.saveFailed, what: detailOf(error), go: this.options.close, gentle: true, act: async () => {}, done: () => {} });
      }
      this.render();
      return;
    }
    const name = target.closest<HTMLElement>("[data-skl-open]")?.dataset.sklOpen;
    if (name !== undefined) {
      let kept: SkillFolder | null = null;
      try {
        kept = await this.options.calls.read(login.hubName, login.account, name);
      } catch {
        kept = null;
      }
      if (!kept) return void this.load(login);
      return this.edit(login, kept, { kept: kept.name, files: kept.files, description: kept.description });
    }
    if (target.closest("[data-skl-add]")) return this.edit(login, null, { kept: null, files: [] });
    if (target.closest("[data-skl-import]") && this.options.calls.pick) {
      let picked;
      try {
        picked = await this.options.calls.pick();
      } catch (error) {
        this.options.confirm.ask({ title: this.options.words.skills.importUnread, what: detailOf(error), go: this.options.close, gentle: true, act: async () => {}, done: () => {} });
        return;
      }
      if (!picked) return;
      // A folder's own name, as a skill may be named, where its SKILL.md
      // gives none it can be called by.
      const named = [...picked.folder.replace(/[^\p{Alphabetic}\p{N}_.-]+/gu, "-").replace(/^[.-]+/, "")].slice(0, 128).join("").replace(/[.-]+$/, "");
      this.edit(login, null, { kept: null, files: picked.files, ...(skillNameOk(named) ? { named } : {}) });
    }
  }

  /** Opens a skill in place of the list. */
  private edit(login: Login, kept: SkillFolder | null, opened: SkillOpened): void {
    const state = this.state;
    if (state.kind !== "ready") return;
    this.editing = { login, kept };
    const taken = state.skills.map((one) => one.name).filter((one) => one !== kept?.name);
    const calls = this.options.calls;
    // The one kept as it stands when asked: a rename moves it.
    const now = () => this.editing?.kept ?? null;
    this.editor.open(opened, {
      taken,
      save: (name, files) => this.save(name, files),
      remove: () => {
        const editing = this.editing;
        if (editing?.kept) this.remove(editing.login, editing.kept);
      },
      leave: () => this.leaveEditor(),
      versions: () => {
        const one = now();
        return one ? calls.versions(login.hubName, login.account, one.name) : Promise.resolve([]);
      },
      restore: (version) => {
        const one = now();
        if (one) this.restore(login, one, version);
      },
      ...(kept && this.sources?.folders?.here && calls.open
        ? {
            openFolder: () => {
              const one = now();
              if (one) void this.openFolder(one.name);
            },
          }
        : {}),
    });
    this.render();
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
      if (this.editing === editing) this.editing = { login, kept };
    }
    let standing = kept !== null;
    let expected = kept?.version ?? null;
    for (let tries = 1; ; tries += 1) {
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
    const now = await calls.read(login.hubName, login.account, name);
    if (this.editing?.login === login) {
      this.editing = { login, kept: now };
      if (now) this.editor.saved(now);
    }
    this.saidNow();
    void this.load(login);
  }

  /** Makes the version `version` of `kept` its newest again, once the user
   *  agrees, and opens it afresh. */
  private restore(login: Login, kept: SkillFolder, version: number): void {
    const s = this.options.words.skills;
    this.options.confirm.ask({
      title: s.restoreTitle(version),
      what: s.restoreWhat,
      go: s.restore,
      act: async () => {
        const done = await this.options.calls.restore(login.hubName, login.account, kept.name, version);
        if (done !== true) throw new Error("the skill changed meanwhile");
      },
      done: () => void this.reopen(login, kept.name),
    });
  }

  /** The skill `name` read again and opened afresh, what was not saved let
   *  go; the list where it is gone. */
  private async reopen(login: Login, name: string): Promise<void> {
    let now: SkillFolder | null = null;
    try {
      now = await this.options.calls.read(login.hubName, login.account, name);
    } catch {
      now = null;
    }
    this.saidNow();
    if (!now) {
      this.editing = null;
      return void this.load(login);
    }
    this.edit(login, now, { kept: now.name, files: now.files, description: now.description });
    void this.load(login);
  }

  /** Back to the list, asking first where changes were not saved. */
  private leaveEditor(): void {
    const back = () => {
      this.editing = null;
      this.render();
      const login = this.choice.chosen();
      if (login) void this.load(login);
    };
    if (!this.editor.changed()) return back();
    const s = this.options.words.skills;
    this.options.confirm.ask({ title: s.discardTitle, what: "", go: s.discard, act: async () => {}, done: back });
  }

  private remove(login: Login, kept: SkillFolder): void {
    const s = this.options.words.skills;
    this.options.confirm.ask({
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
        this.saidNow();
        void this.load(login);
      },
    });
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
