// A short menu of what can be done to one thing, opened by its "⋯", or
// where the right button was pressed: beside the button or at the pointer
// on a computer, rising from below on a narrow screen, drawn as a
// conversation's "⋯" is (`talk-menu.css`). Its button pressed again, a
// press outside, Escape, the system back, the page scrolling or the window
// resizing closes it; a finger pulls it down where it rose from below. It
// also holds, opened and closed the same way, something larger to choose
// from that draws itself: a folder's tree.

import { glyph, type GlyphName } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { layerOpened, type Layer } from "./back";
import { longest } from "./leave";
import { stepped } from "./menu-keys";
import { paintSwitch, SwitchChanges } from "./switch-change";

export interface MenuAct {
  act: string;
  icon?: GlyphName;
  label: string;
  danger?: boolean;
  disabled?: boolean;
  /** One of a set to choose from: marked when it is the one chosen. */
  checked?: boolean;
  /** A setting turned on or off by the press: a switch at the row's end. */
  on?: boolean;
  /** An immediate setting saved without closing the menu. The key names
   *  the setting across menu openings; change reports failures and returns
   *  false, or returns true once the requested value is acknowledged. */
  toggle?: { key: string; change(on: boolean): Promise<boolean>; busy?(): boolean; problem?(): { text: string; detail: string } | undefined };
  /** What it does, said under a pointer's rest, never on the menu. */
  hint?: string;
}

/** An act, a rule between groups, or a quiet label over a group. */
export type MenuEntry = MenuAct | { rule: true } | { note: string };

const narrow = matchMedia("(max-width: 760px)");
/** Room enough below a button for what grows once open. */
const ROOM_TO_GROW = 160;

export class ActsMenu {
  private readonly element: HTMLElement;
  private readonly shade: HTMLElement;
  private anchor: HTMLElement | null = null;
  private host: HTMLDialogElement | null = null;
  private anchorBox: DOMRect | null = null;
  private chosen: ((act: string, on?: boolean) => void) | null = null;
  /** Told once it closes, however that comes. */
  private closed: (() => void) | null = null;
  private shown = false;
  private readonly switches = new SwitchChanges();
  private acts = new Map<string, MenuAct>();
  private readonly layer: Layer = { isOpen: () => this.shown, close: () => this.close(), holds: (target) => this.element.contains(target) };

  constructor() {
    this.shade = document.createElement("div");
    this.shade.className = "talk-menu-shade";
    this.shade.hidden = true;
    this.element = document.createElement("div");
    this.element.className = "talk-menu";
    this.element.setAttribute("role", "menu");
    this.element.hidden = true;
    this.shade.addEventListener("click", () => this.close());
    this.element.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-act]");
      if (!button || button.disabled) return;
      const act = this.acts.get(button.dataset.act!);
      if (act?.toggle && act.on !== undefined) {
        void this.toggle(button, act);
        return;
      }
      const chosen = this.chosen;
      this.close();
      chosen?.(button.dataset.act!, act?.on === undefined ? undefined : !act.on);
    });
    this.element.addEventListener("keydown", (event) => {
      if (event.key === "Tab") {
        this.close();
        return;
      }
      if (event.key === "Escape") {
        event.preventDefault();
        event.stopPropagation();
        this.close();
        return;
      }
      const items = [...this.element.querySelectorAll<HTMLButtonElement>("button:not(:disabled)")];
      const next = stepped(items, document.activeElement, event.key);
      if (next === null) return;
      event.preventDefault();
      items[next]?.focus({ preventScroll: true });
      items[next]?.scrollIntoView({ block: "nearest" });
    });
    this.element.addEventListener("animationend", (event) => {
      if (event.target === this.element && !this.shown) this.settle();
    });
  }

  private readonly outside = (event: PointerEvent): void => {
    const path = event.composedPath();
    if (path.includes(this.element) || path.some((node) => node instanceof HTMLElement && this.isAnchor(node))) return;
    this.close();
  };

  private readonly hostClosed = (): void => {
    if (!this.host?.open) this.close();
  };

  private readonly resized = (): void => this.close();

  private readonly scrolled = (event: Event): void => {
    if (this.element.contains(event.target as Node)) return;
    // Focusing a row may scroll before the click yet dispatch the scroll
    // event after it (2026-12-13). The menu is already in that position.
    if (this.anchor?.isConnected && this.anchorBox && event.target instanceof Node && event.target.contains(this.anchor)) {
      const box = this.anchor.getBoundingClientRect();
      if (box.left === this.anchorBox.left && box.top === this.anchorBox.top) return;
    }
    this.close();
  };

  /** Opens beside `anchor` with `entries`, headed by `title` on a narrow
   *  screen; pressed again, it closes. A button the page draws anew while
   *  the menu is open is known for the same by its `data-menu-key`.
   *  `beside` keeps it beside the anchor on a narrow screen too, for a
   *  short menu held up from what the finger rests on. An anchor marked
   *  `data-menu-align="start"` is a field to choose for: the menu opens
   *  from its left edge, at least as wide as it. */
  open(anchor: HTMLElement, title: string, entries: MenuEntry[], chosen: (act: string, on?: boolean) => void, beside = false): void {
    if (this.shown && this.isAnchor(anchor)) return this.close();
    this.close();
    this.anchor = anchor;
    const sheet = narrow.matches && !beside;
    this.show(title, entries, chosen, sheet);
    anchor.setAttribute("aria-expanded", "true");
    this.anchorBox = anchor.getBoundingClientRect();
    if (!sheet) {
      const box = this.anchorBox;
      const field = anchor.dataset.menuAlign === "start";
      if (field) this.element.style.minWidth = `${Math.min(innerWidth - 16, Math.round(box.width))}px`;
      this.place(box, field);
    }
    this.toChosen();
  }

  /** Opens beside `anchor` holding `content`, which draws and hears its
   *  own rows; pressed again, it closes. What is chosen in it closes the
   *  menu by `close`. */
  openWith(anchor: HTMLElement, title: string, content: HTMLElement): void {
    if (this.shown && this.isAnchor(anchor)) return this.close();
    this.close();
    this.anchor = anchor;
    const sheet = narrow.matches;
    this.show(title, [], null, sheet, content);
    anchor.setAttribute("aria-expanded", "true");
    this.anchorBox = anchor.getBoundingClientRect();
    if (!sheet) this.place(this.anchorBox, anchor.dataset.menuAlign === "start");
    this.toChosen();
  }

  /** Opens at `at`, a point in the window, as the right button's menu
   *  does: down and right of it where the window has room. */
  openAt(at: readonly [number, number], title: string, entries: MenuEntry[], chosen: (act: string, on?: boolean) => void, closed?: () => void): void {
    this.close();
    const sheet = narrow.matches;
    this.show(title, entries, chosen, sheet);
    this.closed = closed ?? null;
    if (!sheet) this.place({ left: at[0], right: at[0], top: at[1], bottom: at[1] }, true);
    this.toChosen();
  }

  private show(title: string, entries: MenuEntry[], chosen: ((act: string, on?: boolean) => void) | null, sheet: boolean, content?: HTMLElement): void {
    document.addEventListener("pointerdown", this.outside, true);
    document.addEventListener("scroll", this.scrolled, true);
    addEventListener("resize", this.resized);
    // A modal makes its siblings inert. Keep menus outside the animated
    // form but in the same top layer as the field that opened them.
    this.host = this.anchor?.closest<HTMLDialogElement>("dialog[open]") ?? null;
    this.host?.addEventListener("close", this.hostClosed);
    (this.host ?? document.body).append(this.shade, this.element);
    this.element.setAttribute("aria-label", title);
    this.chosen = chosen;
    this.acts = new Map(entries.flatMap((entry) => "act" in entry ? [[entry.act, entry] as const] : []));
    // A sheet stands where its style puts it, not where a menu last stood.
    for (const side of ["left", "top", "min-width", "max-height"]) this.element.style.removeProperty(side);
    const head = sheet ? `<div class="talk-menu-head"><span class="talk-menu-name">${escape(title)}</span></div>` : "";
    this.element.innerHTML = head + entries.map(entry).join("");
    if (content) this.element.append(content);
    this.element.classList.toggle("holding", !!content);
    this.paintSwitches();
    this.element.classList.remove("leaving");
    this.shade.classList.remove("leaving");
    this.element.classList.toggle("as-sheet", sheet);
    this.shade.hidden = !sheet;
    this.element.hidden = false;
    this.shown = true;
    layerOpened(this.layer);
    const first = content?.querySelector<HTMLElement>('[tabindex="0"]')
      ?? this.element.querySelector<HTMLButtonElement>('button[aria-checked="true"]:not(:disabled)')
      ?? this.element.querySelector<HTMLButtonElement>("button:not(:disabled)");
    first?.focus({ preventScroll: true });
  }

  /** A list longer than its room opens at the one chosen of it. */
  private toChosen(): void {
    const marked = this.element.querySelector<HTMLElement>('[aria-checked="true"], [aria-selected="true"]');
    this.element.scrollTop = marked ? marked.getBoundingClientRect().top - this.element.getBoundingClientRect().top + this.element.scrollTop - (this.element.clientHeight - marked.offsetHeight) / 2 : 0;
  }

  private paintSwitches(): void {
    for (const button of this.element.querySelectorAll<HTMLButtonElement>("[data-act]")) {
      const act = this.acts.get(button.dataset.act!);
      if (act?.toggle && act.on !== undefined) {
        const state = this.switches.state(act.toggle.key, act.on);
        paintSwitch(button, { on: state.on, busy: state.busy || !!act.toggle.busy?.() });
      }
    }
  }

  private async toggle(button: HTMLButtonElement, act: MenuAct): Promise<void> {
    const toggle = act.toggle!;
    button.querySelector(".talk-menu-error")?.remove();
    const changing = this.switches.run(toggle.key, button, async (on) => {
      const saved = await toggle.change(on);
      if (saved) {
        act.on = on;
        for (const shown of this.acts.values()) if (shown.toggle?.key === toggle.key) shown.on = on;
      }
      return saved;
    });
    this.paintSwitches();
    const saved = await changing;
    this.paintSwitches();
    if (!saved) {
      const problem = toggle.problem?.();
      const current = [...this.element.querySelectorAll<HTMLButtonElement>("[data-act]")].find((one) => this.acts.get(one.dataset.act!)?.toggle?.key === toggle.key);
      if (problem && current) {
        const note = document.createElement("span");
        note.className = "talk-menu-error";
        note.setAttribute("role", "status");
        note.textContent = problem.text;
        note.title = problem.detail;
        current.querySelector(".talk-menu-label")?.append(note);
      }
    }
  }

  close(): void {
    if (!this.shown) return;
    this.shown = false;
    document.removeEventListener("pointerdown", this.outside, true);
    document.removeEventListener("scroll", this.scrolled, true);
    removeEventListener("resize", this.resized);
    this.host?.removeEventListener("close", this.hostClosed);
    this.host = null;
    this.acts.clear();
    this.anchor?.setAttribute("aria-expanded", "false");
    if (this.element.contains(document.activeElement)) this.anchor?.focus({ preventScroll: true });
    this.anchor = null;
    this.anchorBox = null;
    this.chosen = null;
    const closed = this.closed;
    this.closed = null;
    closed?.();
    const before = getComputedStyle(this.element).animationName;
    this.element.classList.add("leaving");
    this.shade.classList.add("leaving");
    // Where motion is off it goes at once.
    const style = getComputedStyle(this.element);
    if (style.animationName === "none" || style.animationName === before) {
      this.settle();
      return;
    }
    // A window put away as it leaves may play no keyframes and say no end:
    // its shade would then lie over the whole page. It goes when they would
    // have ended, a frame later, whatever comes.
    window.setTimeout(() => {
      if (!this.shown && !this.element.hidden) this.settle();
    }, longest(style.animationDuration) + 32);
  }

  private settle(): void {
    this.element.replaceChildren();
    this.element.remove();
    this.shade.remove();
    this.element.hidden = true;
    this.shade.hidden = true;
    this.element.classList.remove("leaving");
    this.shade.classList.remove("leaving");
  }

  private isAnchor(node: HTMLElement): boolean {
    const anchor = this.anchor;
    if (!anchor) return false;
    if (node === anchor) return true;
    const key = anchor.dataset.menuKey;
    return !!key && node.dataset.menuKey === key;
  }

  /** Under the button, its right edge on the button's, or from a point,
   *  rightward; above where the window ends first. It is no taller than the
   *  room on its side and scrolls in it, the button left in sight. What it
   *  holds may grow once open, so that keeps to the room below while there
   *  is some. */
  private place(box: { left: number; right: number; top: number; bottom: number }, rightward = false): void {
    const width = this.element.offsetWidth;
    const height = this.element.offsetHeight;
    const left = Math.min(Math.max(8, rightward ? box.left : box.right - width), innerWidth - width - 8);
    const below = innerHeight - 8 - (box.bottom + 4);
    const above = box.top - 4 - 8;
    const grows = this.element.classList.contains("holding");
    const up = height > below && (height <= above || above > below) && !(grows && below >= ROOM_TO_GROW);
    const room = Math.round(up ? above : below);
    this.element.style.maxHeight = `${room}px`;
    const top = up ? box.top - 4 - Math.min(height, room) : box.bottom + 4;
    this.element.style.left = `${Math.round(left)}px`;
    this.element.style.top = `${Math.round(top)}px`;
  }
}

function entry(item: MenuEntry): string {
  if ("rule" in item) return `<hr class="talk-menu-rule">`;
  if ("note" in item) return `<p class="talk-menu-note">${escape(item.note)}</p>`;
  const choice = item.checked !== undefined;
  const toggle = item.on !== undefined;
  const lead = choice
    ? `<span class="talk-menu-check">${item.checked ? glyph("check", 16) : ""}</span>`
    : item.icon
      ? glyph(item.icon, 16)
      : "";
  const role = choice
    ? `role="menuitemradio" aria-checked="${item.checked}"`
    : toggle
      ? `role="menuitemcheckbox" aria-checked="${item.on}"`
      : `role="menuitem"`;
  const tail = toggle ? `<span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span>` : "";
  const hint = item.hint ? ` title="${escape(item.hint)}"` : "";
  const kinds = `${item.danger ? " danger" : ""}${choice ? " talk-menu-choice" : ""}${toggle ? " talk-menu-toggle" : ""}`;
  return `<button class="talk-menu-item${kinds}" type="button" ${role}${item.disabled ? " disabled" : ""} data-act="${escape(item.act)}"${hint}>${lead}<span class="talk-menu-label">${escape(item.label)}</span>${tail}</button>`;
}
