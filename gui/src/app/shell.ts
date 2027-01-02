// The frame every page sits in: the sidebar on the left and the place shown
// on the right, one screen high, nothing beside them (`world-gui.md`, 界面的
// 结构). On a narrow screen the sidebar becomes a drawer pulled from the
// left. The page itself never scrolls; what is long scrolls in its own
// region.

import type { Login } from "../world/accounts";
import { layerOpened, leavePage, type Layer } from "./back";
import { followDrawer } from "./drawer-swipe";
import { singleColumn as narrow } from "./viewport";
import { inEditor } from "../world/editor";
import { makeGrip } from "./grip";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Place } from "./places";
import { arrive, tabSide, wayBetween } from "./arrive";
import { carry } from "./carry";
import { Sidebar, type ProjectMenuOptions } from "./sidebar";
import type { Store } from "./store";
import type { TalkActs } from "./talk-acts";
import type { TalkMenu } from "./talk-menu";
import type { TalkMenuWords } from "./talk-menu-words";
import type { ShellWords } from "./words";
import { effect, type Signal } from "./signals";
import type { Offered } from "./updates";
import type { UpdateWords } from "./update-words";

export interface Page {
  readonly element: HTMLElement;
  readonly title: string;
  /** Stops whatever the page keeps running: a refresh, a watch. */
  leave?(): void;
}

export interface ShellOptions {
  store: Store;
  words: ShellWords;
  newTalk(): void;
  find(): void;
  /** A new project, in `login`'s account where the sidebar names one. */
  newProject(login: Login | null): void;
  /** What the user does to conversations, and their "⋯". */
  acts: TalkActs;
  menu: TalkMenu;
  menuWords: TalkMenuWords;
  /** A new version of the application: offered in the sidebar, and marked
   *  on the way to the drawer on a phone. */
  updates?: { offered: Signal<Offered | null>; open(): void; words: UpdateWords } | undefined;
  /** What a project's "⋯" in the sidebar does. */
  projects?: ProjectMenuOptions | undefined;
}

function keptFolded(): boolean {
  try {
    return localStorage.getItem("sidebar") === "folded";
  } catch {
    return false;
  }
}

/** The width the sidebar was dragged to, kept on this device; the least
 *  and most it may be, and the least it leaves the page. */
const WIDTH_KEPT = "sidebar-width";
const LEAST = 232;
const MOST = 440;
const ROOM = 560;

function keptWidth(): number | null {
  try {
    const width = Number(localStorage.getItem(WIDTH_KEPT));
    return Number.isFinite(width) && width > 0 ? width : null;
  } catch {
    return null;
  }
}

export class Shell {
  readonly element: HTMLElement;
  /** Where the sidebar's foot is on the screen, while the sidebar shows:
   *  what passes rests above it rather than over the accounts. */
  readonly footBox = (): DOMRect | null => this.sidebar.footBox();
  private readonly main: HTMLElement;
  private readonly sidebar: Sidebar;
  private page: Page | null = null;
  private place: Place = { kind: "home" };
  /** What had focus when the drawer opened, given it back on closing. */
  private beforeDrawer: HTMLElement | null = null;
  /** The open drawer, as the system back closes it. */
  private readonly drawerLayer: Layer = {
    isOpen: () => this.element.classList.contains("drawer-open"),
    close: () => this.closeDrawer(),
  };

  constructor(private readonly options: ShellOptions) {
    this.element = document.createElement("div");
    this.element.className = "shell";
    this.element.classList.toggle("folded", keptFolded());
    this.element.innerHTML = `<div class="sidebar-frame"></div><div class="scrim"></div><main class="main"></main>`;
    this.main = this.element.querySelector<HTMLElement>(".main")!;
    this.sidebar = new Sidebar({
      store: options.store,
      words: options.words,
      place: () => this.place,
      newTalk: () => {
        this.closeDrawer();
        options.newTalk();
      },
      newProject: (login) => {
        this.closeDrawer();
        options.newProject(login);
      },
      fold: () => this.toggleSidebar(),
      find: options.find,
      acts: options.acts,
      menu: options.menu,
      menuWords: options.menuWords,
      updates: options.updates
        ? {
            ...options.updates,
            open: () => {
              this.closeDrawer();
              options.updates!.open();
            },
          }
        : undefined,
      projects: options.projects
        ? {
            ...options.projects,
            // Where it goes elsewhere, the drawer gives way on a phone.
            newTalk: (town) => {
              this.closeDrawer();
              options.projects!.newTalk(town);
            },
          }
        : undefined,
    });
    const updates = options.updates;
    if (updates) {
      effect(() => {
        this.element.classList.toggle("update-offered", !!updates.offered.get());
      });
    }
    this.element.querySelector(".sidebar-frame")!.append(this.sidebar.element);
    this.element.append(
      makeGrip("shell-grip", {
        part: "left",
        label: options.words.resizeSidebar,
        width: () => this.sidebarWidth(),
        least: () => LEAST,
        most: () => Math.max(LEAST, Math.min(MOST, innerWidth - ROOM)),
        set: (width) => this.resize(width),
        moving: (moving) => this.element.classList.toggle("resizing", moving),
      }),
    );
    this.resize(keptWidth(), false);
    this.element.querySelector(".scrim")!.addEventListener("click", () => this.closeDrawer());
    // On a phone the drawer follows the finger.
    followDrawer({
      frame: this.element.querySelector<HTMLElement>(".sidebar-frame")!,
      scrim: this.element.querySelector<HTMLElement>(".scrim")!,
      narrow: () => narrow.matches && !this.element.classList.contains("alone"),
      isOpen: () => this.element.classList.contains("drawer-open"),
      open: () => this.drawer(true),
      close: () => this.closeDrawer(),
    });
    // Any page's menu button brings the sidebar back: as a drawer on a
    // narrow screen, unfolded on a wide one.
    this.main.addEventListener("click", (event) => {
      const target = event.target as HTMLElement;
      if (target.closest(".page-back")) {
        leavePage();
        return;
      }
      if (!target.closest(".menu-button")) return;
      if (narrow.matches) this.drawer(true);
      else this.fold(false);
    });
    // Following a link in the drawer closes it.
    this.sidebar.element.addEventListener("click", (event) => {
      if ((event.target as HTMLElement).closest("a,[data-network]")) this.closeDrawer();
    });
    addEventListener("keydown", (event) => {
      if (this.element.classList.contains("alone")) return;
      const mod = !inEditor() && (event.ctrlKey || event.metaKey);
      if (mod && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "b") {
        event.preventDefault();
        this.toggleSidebar();
      } else if (mod && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "n") {
        event.preventDefault();
        options.newTalk();
      } else if (event.key === "Escape" && this.element.classList.contains("drawer-open")) {
        this.closeDrawer();
      }
    });
    narrow.addEventListener("change", () => {
      this.closeDrawer();
      this.reach();
    });
    this.reach();
  }

  /** The page shown is now at `place`, as when it changed what it shows:
   *  the sidebar marks it, the page stays. */
  mark(place: Place): void {
    this.place = place;
    this.sidebar.draw();
  }

  show(place: Place, page: Page): void {
    const before = this.page;
    // The page shown already, as the desk is for every conversation, stays:
    // only where it is changes.
    if (before === page) {
      this.place = place;
      document.title = page.title ? `${page.title} - ${this.options.words.app}` : this.options.words.app;
      this.sidebar.draw();
      return;
    }
    const from = before ? this.place : null;
    this.page?.leave?.();
    this.page?.element.remove();
    this.page = page;
    this.place = place;
    this.main.append(page.element);
    // The page comes from where the reader went (`arrive.ts`): down into a
    // place from the right, back up from the left, fresh from a little
    // below. Between two tabs of one row (`data-tab-group`) the head stands
    // as it stood and only what is under it comes, from the side the row
    // moved to.
    const side = before ? tabSide(before.element, page.element) : null;
    if (side) {
      const tabs = page.element.querySelector("[data-tab-group]");
      for (const part of page.element.children) {
        if (!(part instanceof HTMLElement) || part.classList.contains("page-head") || part.contains(tabs)) continue;
        arrive(part, side);
      }
    } else if (!before || !sameTabs(before.element, page.element)) arrive(page.element, wayBetween(from, place));
    // Where the page is the desk, the window's buttons stand on its paper
    // (`side.css`): said once here rather than asked of the whole document.
    document.documentElement.classList.toggle("on-desk", page.element.classList.contains("sp-host"));
    document.title = page.title ? `${page.title} - ${this.options.words.app}` : this.options.words.app;
    this.sidebar.draw();
  }

  /** Folds the sidebar away or brings it back; a drawer on a narrow
   *  screen. */
  toggleSidebar(): void {
    if (narrow.matches) this.drawer(!this.element.classList.contains("drawer-open"));
    else this.fold(!this.element.classList.contains("folded"));
  }

  /** Shows the page alone, with no sidebar and no way to it: a managed
   *  machine's one page (`world-gui.md`, 受管机器上的界面), or the mode
   *  while it is asked. */
  alone(on: boolean): void {
    if (this.element.classList.contains("alone") === on) return;
    this.element.classList.toggle("alone", on);
    if (on) this.closeDrawer();
    this.reach();
  }

  /** Names the page shown, once it knows its own name. */
  retitle(title: string): void {
    document.title = `${title} - ${this.options.words.app}`;
  }

  /** The sidebar's width when it shows. */
  private sidebarWidth(): number {
    return parseFloat(getComputedStyle(this.element).getPropertyValue("--sidebar")) || 0;
  }

  /** Takes a width the sidebar was dragged to, or none to go back to the
   *  first; kept on this device unless only being put back as it was. */
  private resize(width: number | null, keep = true): void {
    if (keep) {
      try {
        if (width === null) localStorage.removeItem(WIDTH_KEPT);
        else localStorage.setItem(WIDTH_KEPT, String(width));
      } catch {
        // Not kept: the width holds while the window is open.
      }
    }
    if (width === null) this.element.style.removeProperty("--sidebar");
    else this.element.style.setProperty("--sidebar", `${Math.min(MOST, Math.max(LEAST, width))}px`);
  }

  private fold(shut: boolean): void {
    // On the desk the page has its room at once and what stands on it is
    // carried there as the sidebar slides over it (`carry.ts`); any other
    // page gives way as the sidebar's room glides (`shell.css`).
    const change = () => this.element.classList.toggle("folded", shut);
    if (!narrow.matches && document.documentElement.classList.contains("on-desk")) carry(this.element, change);
    else change();
    try {
      localStorage.setItem("sidebar", shut ? "folded" : "open");
    } catch {
      // Not kept: the sidebar opens again next time.
    }
    this.reach();
    if (!shut) this.sidebar.reveal();
  }

  private drawer(open: boolean): void {
    const was = this.element.classList.contains("drawer-open");
    if (open === was) return;
    if (open) this.beforeDrawer = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    this.element.classList.toggle("drawer-open", open);
    if (open) layerOpened(this.drawerLayer);
    this.reach();
    // The drawer takes focus while it is open, and gives it back.
    if (open) {
      const bar = this.sidebar.element;
      const current = bar.querySelector<HTMLElement>('[aria-current="page"]');
      const target = current?.closest(".project-place.shut")?.querySelector<HTMLElement>(".project-link") ?? current;
      (target ?? bar.querySelector<HTMLElement>("a,button:not(:disabled)"))?.focus({ preventScroll: true });
      this.sidebar.reveal();
    } else {
      this.beforeDrawer?.focus({ preventScroll: true });
      this.beforeDrawer = null;
    }
  }

  closeDrawer(): void {
    this.drawer(false);
  }

  /** What cannot be seen cannot be reached: a folded sidebar or a closed
   *  drawer is left out of Tab and of a screen reader, and so is the page
   *  under an open drawer. */
  private reach(): void {
    this.element.classList.toggle("with-drawer", narrow.matches);
    const drawerOpen = this.element.classList.contains("drawer-open");
    const shown = !this.element.classList.contains("alone") && (narrow.matches ? drawerOpen : !this.element.classList.contains("folded"));
    this.element.querySelector<HTMLElement>(".sidebar-frame")!.inert = !shown;
    this.main.inert = narrow.matches && drawerOpen;
  }
}

/** The head of a page: the button that brings the sidebar back where it is
 *  hidden, the way back on a page the user came into, named by the page it
 *  goes to, the page's name, and what can be done here. */
export function pageHead(words: ShellWords, title: string, actions = "", back: string | null = null): string {
  const way = back === null
    ? ""
    : `<button class="text-button page-back" type="button" aria-label="${escape(words.backTo(back))}">${glyph("back", 18)}<span>${escape(back)}</span></button>`;
  return `<header class="page-head">
    <button class="icon-button menu-button" type="button" aria-label="${escape(words.openSidebar)}">${glyph("menu", 20)}</button>
    ${way}
    <div class="page-head-title">${title}</div>
    ${actions ? `<div class="page-head-actions">${actions}</div>` : ""}
  </header>`;
}

/** Whether two pages are tabs of one row of tabs, which their heads both
 *  draw: going between them changes what is under the row, not the page. */
function sameTabs(before: HTMLElement, after: HTMLElement): boolean {
  const group = (page: HTMLElement) => page.querySelector<HTMLElement>("[data-tab-group]")?.dataset.tabGroup;
  const was = group(before);
  return was !== undefined && was === group(after);
}
