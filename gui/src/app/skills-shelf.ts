// The skills page's shelf (`./skills-page`): a box that finds skills by
// their names and when they apply, over a list that scrolls on its own.
// First the account's own, a row each, its name over when it applies; at
// the end of their ruled line the folder's mark opens this computer's
// folder of them, and a question mark beside it shows, while the pointer
// rests there or it has focus (a tap, on a touch screen), a short film of
// how the account's computers keep the folders alike, in a card over the
// page. Those taken down fold under them. Then each computer with
// skills found on it: a line for each place they are in (a host's login, a
// plugin, a folder the account named), which folds, with how many of its
// skills are on and a switch for all of them; under it its skills, each
// with a switch of its own. A row chosen is washed; one turned off is a
// shade fainter.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { Film } from "../film/film";
import { skillsFilm } from "../film/skills";
import type { ProfileWords } from "./profile-words";
import { FOLD_OVER, keyOf, shortName, sourceSaid, type MachineShelf, type Shelf, type SourceShelf } from "./skills-model";
import { SwitchChanges, paintSwitch } from "./switch-change";

export interface ShelfSeams {
  /** A row was pressed. */
  choose(key: string): void;
  /** A found skill's switch was pressed: whether it was saved. */
  one(source: string, name: string, on: boolean): Promise<boolean>;
  /** A source's switch was pressed: every skill of it on, or off. */
  all(source: string, on: boolean): Promise<boolean>;
  /** Opens the folder of the account's skills on this computer; absent
   *  where this device opens none. */
  openFolder?: (() => void) | undefined;
  /** Where that folder is, said on its mark; none where this computer
   *  keeps none. */
  folderAt(): string | null;
  /** Names a folder of this computer as a source, and one named no longer;
   *  absent where this device has none. */
  addFolder?: (() => void) | undefined;
  dropFolder?: ((source: string) => void) | undefined;
}

/** What the shelf is drawn from. */
export interface ShelfDrawn {
  /** The shelf, with only what the box finds. */
  shelf: Shelf;
  /** Whether the account's skills are kept as folders, for the marks. */
  folders: boolean;
  /** One being begun, which stands first among the account's own. */
  begun: string | null;
  /** No skill is switched alone: the computer asked is of a release that
   *  picks none. */
  locked: boolean;
}

const FOLDS = "skills.folds";

function keptFolds(): Map<string, boolean> {
  try {
    return new Map(Object.entries(JSON.parse(localStorage.getItem(FOLDS) ?? "{}") as Record<string, boolean>));
  } catch {
    return new Map();
  }
}

export class SkillShelf {
  readonly element = document.createElement("aside");
  private readonly list: HTMLElement;
  private readonly field: HTMLInputElement;
  private readonly switches = new SwitchChanges();
  /** The sources the reader folded or opened, by their numbers. */
  private readonly folds = keptFolds();
  private goneOpen = false;
  private drawn: ShelfDrawn | null = null;
  /** The list as it was last drawn whole, to draw it again only once it
   *  would differ. */
  private written = "";
  private chosen: string | null = null;
  /** The card under the question mark and its film, made afresh each time
   *  it shows. */
  private help: { card: HTMLElement; film: Film } | null = null;

  constructor(
    private readonly words: ProfileWords,
    private readonly seams: ShelfSeams,
    /** The box's words changed. */
    private readonly asked: (query: string) => void,
  ) {
    const s = words.skills;
    this.element.className = "skl-shelf";
    this.element.innerHTML = `<label class="focus-search skl-search">${glyph("search", 16)}<input class="focus-filter" type="search" placeholder="${escape(s.search)}" aria-label="${escape(s.search)}" autocomplete="off" spellcheck="false"></label>
      <div class="skl-list scroller"></div>`;
    this.list = this.element.querySelector<HTMLElement>(".skl-list")!;
    this.field = this.element.querySelector<HTMLInputElement>("input")!;
    this.field.addEventListener("input", () => this.asked(this.field.value));
    this.list.addEventListener("click", (event) => void this.click(event));
    this.list.addEventListener("keydown", (event) => this.key(event));
    for (const shown of ["pointerover", "focusin"]) this.list.addEventListener(shown, (event) => this.helpShown(event));
    for (const gone of ["pointerout", "focusout"]) this.list.addEventListener(gone, (event) => this.helpGone(event));
    this.list.addEventListener("scroll", () => this.hideHelp(), { passive: true });
  }

  leave(): void {
    this.hideHelp();
  }

  /** What the box holds. */
  get query(): string {
    return this.field.value;
  }

  /** Draws the shelf anew, where it was scrolled to. A switch still
   *  sliding is let finish first. */
  draw(drawn: ShelfDrawn): void {
    this.drawn = drawn;
    if (this.switches.deferDraw(() => this.draw(this.drawn!))) return;
    const html = this.html(drawn);
    if (this.written === html) return;
    const top = this.list.scrollTop;
    this.hideHelp();
    this.written = html;
    this.list.innerHTML = html;
    this.list.scrollTop = top;
    this.mark(this.chosen, false);
  }

  /** Washes the row of `key`, and brings it into view where asked. */
  mark(key: string | null, reveal: boolean): void {
    this.chosen = key;
    for (const row of this.list.querySelectorAll<HTMLElement>(".skl-row")) {
      const current = row.dataset.sklKey === key;
      if (current) row.setAttribute("aria-current", "true");
      else row.removeAttribute("aria-current");
      if (current && reveal) row.scrollIntoView({ block: "nearest" });
    }
  }

  /** In place of the shelf, that it is being read, or was not. */
  wait(html: string): void {
    this.drawn = null;
    if (this.written === html) return;
    this.written = html;
    this.list.innerHTML = html;
  }

  /** Brings one source's line and rows to how `source` stands in `drawn`,
   *  in place: its switches slide rather than being drawn again. */
  patch(drawn: ShelfDrawn, source: SourceShelf): void {
    this.drawn = drawn;
    // What stands is no longer the list as it was drawn whole.
    this.written = "";
    const block = this.list.querySelector<HTMLElement>(`.skl-source[data-source="${CSS.escape(source.source.id)}"]`);
    if (!block) return;
    const count = block.querySelector<HTMLElement>(".skl-source-count");
    if (count) count.textContent = this.words.skills.count(source.on, source.all);
    block.classList.toggle("off", source.on === 0);
    const all = block.querySelector<HTMLElement>("[data-skl-all]");
    if (all && all.getAttribute("aria-busy") !== "true") paintSwitch(all, { on: source.on > 0, busy: false });
    for (const one of source.items) {
      const row = block.querySelector<HTMLElement>(`li[data-skl-name="${CSS.escape(one.item.name)}"]`);
      if (!row) continue;
      row.classList.toggle("off", !one.on);
      const button = row.querySelector<HTMLElement>("[data-skl-one]");
      if (button && button.getAttribute("aria-busy") !== "true" && !drawn.locked) paintSwitch(button, { on: one.on, busy: false });
    }
  }

  private html(drawn: ShelfDrawn): string {
    const s = this.words.skills;
    const { shelf } = drawn;
    const finding = !!this.field.value.trim();
    const none = finding && !shelf.own.length && !shelf.gone.length && !shelf.machines.length ? `<p class="prof-quiet skl-none">${escape(s.searchNone)}</p>` : "";
    return `${this.own(drawn, finding)}${shelf.machines.map((machine) => this.machine(machine, finding, drawn.locked)).join("")}${none}`;
  }

  /** The account's own: its title's marks, a row each, those taken down
   *  folded after them. Found by the box, a group with none is left out. */
  private own(drawn: ShelfDrawn, finding: boolean): string {
    const s = this.words.skills;
    const { own, gone } = drawn.shelf;
    if (finding && !own.length && !gone.length) return "";
    const begun = drawn.begun !== null && !finding ? `<li>${this.row(keyOf({ kind: "new" }), drawn.begun || s.add, "", "skl-begun")}</li>` : "";
    const rows = own.length || begun ? `<ul class="skl-rows">${begun}${own.map((head) => `<li>${this.row(keyOf({ kind: "own", name: head.name }), head.name, head.description)}</li>`).join("")}</ul>` : `<p class="prof-quiet skl-none">${escape(s.ownNone)}</p>`;
    const open = this.goneOpen || finding;
    const fold = gone.length
      ? `<button class="skl-gone-fold" type="button" data-skl-gone aria-expanded="${open}">${glyph("chevron", 12)}<span>${escape(s.gone(gone.length))}</span></button>${
          open ? `<ul class="skl-rows skl-gone">${gone.map((head) => `<li class="off">${this.row(keyOf({ kind: "gone", name: head.name }), head.name, head.description)}</li>`).join("")}</ul>` : ""
        }`
      : "";
    return `<section class="skl-group skl-own"><h2 class="section-title skl-group-title"><span>${escape(s.own)}</span>${this.folderMarks(drawn)}</h2>${rows}${fold}</section>`;
  }

  /** The marks at the end of the title's line where the skills are folders:
   *  the folder's, which opens it, where this device is a computer that
   *  keeps them; and the question mark. */
  private folderMarks(drawn: ShelfDrawn): string {
    if (!drawn.folders) return "";
    const s = this.words.skills;
    const here = this.seams.openFolder ? this.seams.folderAt() : null;
    const open = here ? `<button class="icon-button skl-open" type="button" data-skl-folder aria-label="${escape(s.openFolder)}" title="${escape(s.openFolderAt(here))}">${glyph("folder-open", 17)}</button>` : "";
    return `${open}<button class="icon-button skl-help-mark" type="button" aria-label="${escape(s.help)}">${glyph("help", 17)}</button>`;
  }

  /** A computer: its mark and name on a ruled line, then each of its
   *  places that hold skills; this one stands though it holds none, where
   *  a folder of it can be named. */
  private machine(machine: MachineShelf, finding: boolean, locked: boolean): string {
    const s = this.words.skills;
    const note = machine.here ? s.here : machine.online ? "" : s.offline;
    const add = machine.here && this.seams.addFolder ? `<button class="skl-add-folder" type="button" data-skl-add-folder aria-label="${escape(s.addFolder)}" title="${escape(s.addFolderSaid)}">${glyph("plus", 14)}</button>` : "";
    const sources = machine.sources.length ? machine.sources.map((source) => this.source(source, machine.here, finding, locked)).join("") : `<p class="prof-quiet skl-none">${escape(s.hereNone)}</p>`;
    return `<section class="skl-group${machine.online ? "" : " away"}"><h2 class="section-title skl-group-title"><span class="skl-machine">${glyph(machine.form, 16)}${escape(machine.name)}${note ? `<span class="skl-machine-note">${escape(note)}</span>` : ""}</span>${add}</h2>${sources}</section>`;
  }

  /** Whether a source is folded: as the reader left it, else one of many
   *  skills is; what the box finds is always shown. */
  private folded(source: SourceShelf, finding: boolean): boolean {
    if (finding) return false;
    return this.folds.get(source.source.id) ?? source.items.length > FOLD_OVER;
  }

  /** A source's line and, unfolded, its skills. A folder named is named
   *  no longer from the computer it is on (`here`). */
  private source(source: SourceShelf, here: boolean, finding: boolean, locked: boolean): string {
    const s = this.words.skills;
    const said = sourceSaid(source.source, s.plugin);
    const folded = this.folded(source, finding);
    const id = escape(source.source.id);
    const all = this.switches.state(`all:${source.source.id}`, source.on > 0);
    const drop = source.source.kind === "folder" && here && this.seams.dropFolder ? `<button class="skl-drop-folder" type="button" data-skl-drop="${id}" aria-label="${escape(s.dropFolder)}" title="${escape(s.dropFolder)}">${glyph("close", 14)}</button>` : "";
    const rows = folded
      ? ""
      : `<ul class="skl-rows skl-found">${source.items
          .map((one) => {
            const state = this.switches.state(`one:${one.key}`, one.on);
            return `<li class="${one.on ? "" : "off"}" data-skl-name="${escape(one.item.name)}">${this.row(one.key, shortName(source.source, one.item.name), one.item.description)}${this.switch(`data-skl-one="${escape(one.item.name)}" data-source="${id}"`, s.use(one.item.name), state, locked)}</li>`;
          })
          .join("")}</ul>`;
    return `<div class="skl-source${source.on ? "" : " off"}" data-source="${id}">
        <div class="skl-source-line">
          <button class="skl-source-fold" type="button" data-skl-fold="${id}" aria-expanded="${!folded}" title="${escape(source.source.location)}">${glyph("chevron", 12)}<span class="skl-source-mark">${glyph(said.glyph, 16)}</span><span class="skl-source-name">${escape(said.name)}</span>${said.place ? `<span class="skl-source-place">${escape(said.place)}</span>` : ""}</button>
          ${drop}<span class="skl-source-count">${escape(s.count(source.on, source.all))}</span>${this.switch(`data-skl-all="${id}"`, s.useAll(said.name), all)}
        </div>${rows}
      </div>`;
  }

  /** A switch; `locked`, it shows how the skill stands and says why it is
   *  not switched here. */
  private switch(named: string, label: string, state: { on: boolean; busy: boolean }, locked = false): string {
    const s = this.words.skills;
    const held = locked ? ' aria-disabled="true" disabled' : state.busy ? " disabled" : "";
    return `<button class="skl-switch" type="button" role="switch" ${named} aria-checked="${state.on}" aria-busy="${state.busy}" aria-label="${escape(label)}" title="${escape(locked ? s.switchLocked : s.useSaid)}"${held}><span class="switch-track"><span class="switch-knob"></span></span></button>`;
  }

  /** A skill's row: its name over when it applies. */
  private row(key: string, name: string, when: string, more = ""): string {
    return `<button class="skl-row${more ? ` ${more}` : ""}" type="button" data-skl-key="${escape(key)}"${key === this.chosen ? ' aria-current="true"' : ""}><span class="skl-row-name">${escape(name)}</span>${when ? `<span class="skl-row-when">${escape(when)}</span>` : ""}</button>`;
  }

  private async click(event: Event): Promise<void> {
    const target = event.target as HTMLElement;
    const one = target.closest<HTMLElement>("[data-skl-one]");
    if (one) {
      const source = one.dataset.source ?? "";
      const name = one.dataset.sklOne ?? "";
      const again = () => this.list.querySelector<HTMLElement>(`[data-skl-one="${CSS.escape(name)}"][data-source="${CSS.escape(source)}"]`);
      await this.switches.run(`one:${keyOf({ kind: "found", source, name })}`, one, (on) => this.seams.one(source, name, on), again);
      return;
    }
    const all = target.closest<HTMLElement>("[data-skl-all]");
    if (all) {
      const source = all.dataset.sklAll ?? "";
      await this.switches.run(`all:${source}`, all, (on) => this.seams.all(source, on), () => this.list.querySelector<HTMLElement>(`[data-skl-all="${CSS.escape(source)}"]`));
      return;
    }
    const fold = target.closest<HTMLElement>("[data-skl-fold]");
    if (fold && this.drawn) {
      const id = fold.dataset.sklFold ?? "";
      this.folds.set(id, fold.getAttribute("aria-expanded") === "true");
      try {
        localStorage.setItem(FOLDS, JSON.stringify(Object.fromEntries(this.folds)));
      } catch {
        // Kept for this visit only.
      }
      return this.draw(this.drawn);
    }
    if (target.closest("[data-skl-gone]") && this.drawn) {
      this.goneOpen = !this.goneOpen;
      return this.draw(this.drawn);
    }
    if (target.closest("[data-skl-folder]")) return this.seams.openFolder?.();
    if (target.closest("[data-skl-add-folder]")) return this.seams.addFolder?.();
    const drop = target.closest<HTMLElement>("[data-skl-drop]");
    if (drop) return this.seams.dropFolder?.(drop.dataset.sklDrop ?? "");
    const row = target.closest<HTMLElement>("[data-skl-key]");
    if (row) this.seams.choose(row.dataset.sklKey ?? "");
  }

  /** The arrows move among the rows, as a list is read with keys. */
  private key(event: KeyboardEvent): void {
    if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
    const rows = [...this.list.querySelectorAll<HTMLElement>(".skl-row")];
    const at = rows.indexOf(document.activeElement as HTMLElement);
    if (at < 0) return;
    const next = rows[at + (event.key === "ArrowDown" ? 1 : -1)];
    if (!next) return;
    event.preventDefault();
    next.focus();
    this.seams.choose(next.dataset.sklKey ?? "");
  }

  /** A pointer came to the question mark, or focus did: its film from the
   *  start, in a card under the mark. The card stands over the page, as
   *  the list would cut it off. */
  private helpShown(event: Event): void {
    const mark = (event.target as HTMLElement).closest<HTMLElement>(".skl-help-mark");
    if (!mark) return;
    const from = (event as FocusEvent).relatedTarget as Node | null;
    if ((from && mark.contains(from)) || this.help) return;
    const s = this.words.skills;
    const film = new Film(() => skillsFilm(s.film), s.help, false, "wide");
    const card = document.createElement("div");
    card.className = "skl-help-card";
    card.setAttribute("role", "tooltip");
    card.append(film.element);
    document.body.append(card);
    const box = mark.getBoundingClientRect();
    const width = card.offsetWidth;
    card.style.left = `${Math.max(HELP_EDGE, Math.min(box.right - width, innerWidth - width - HELP_EDGE))}px`;
    card.style.top = `${box.bottom + 6}px`;
    this.help = { card, film };
  }

  /** The pointer left the question mark, or focus did. */
  private helpGone(event: Event): void {
    const mark = (event.target as HTMLElement).closest<HTMLElement>(".skl-help-mark");
    if (!mark) return;
    const to = (event as FocusEvent).relatedTarget as Node | null;
    if (to && mark.contains(to)) return;
    // Focused by a tap or a key, it stays while the mark holds focus.
    if (event.type === "pointerout" && document.activeElement === mark && mark.matches(":focus-visible")) return;
    this.hideHelp();
  }

  private hideHelp(): void {
    this.help?.film.destroy();
    this.help?.card.remove();
    this.help = null;
  }
}

/** The least the help's card keeps from the window's edges. */
const HELP_EDGE = 16;
