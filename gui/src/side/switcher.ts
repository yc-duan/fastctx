// The overview and single-card views share the same surface, so switching
// between them does not create a stack of tabs beside the open files.
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { cardNames, marks, type Card } from "./shown";
import type { SideWords } from "./words";

export type View = Card | "home";

export class CardSwitcher {
  readonly element = document.createElement("nav");
  private readonly buttons = new Map<View, HTMLButtonElement>();

  constructor(words: SideWords, select: (id: View) => void) {
    const names = { ...cardNames(words), home: words.home.name };
    this.element.className = "sh-switch";
    this.element.setAttribute("aria-label", words.panel);
    for (const id of Object.keys(names) as View[]) {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.section = id;
      button.title = names[id];
      button.setAttribute("aria-label", names[id]);
      button.innerHTML = `${glyph(id === "home" ? "rows" : marks[id], 18)}<span>${escape(names[id])}</span>`;
      button.onclick = () => select(id);
      this.buttons.set(id, button);
    }
    this.element.addEventListener("keydown", (event) => {
      const buttons = [...this.element.querySelectorAll("button")];
      const at = buttons.indexOf(document.activeElement as HTMLButtonElement);
      if (at === -1) return;
      const next = event.key === "ArrowRight" ? (at + 1) % buttons.length
        : event.key === "ArrowLeft" ? (at + buttons.length - 1) % buttons.length
        : event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : null;
      if (next === null) return;
      event.preventDefault();
      const button = buttons[next]!;
      button.focus({ preventScroll: true });
      button.click();
    });
  }

  show(order: Card[], current: View): void {
    const wanted: View[] = ["home", ...order];
    for (const [id, button] of this.buttons) if (!wanted.includes(id) && button.parentNode) button.remove();
    wanted.forEach((id, index) => {
      const button = this.buttons.get(id)!;
      const here = this.element.children[index];
      if (button !== here) this.element.insertBefore(button, here ?? null);
      button.setAttribute("aria-pressed", String(id === current));
      button.tabIndex = id === current ? 0 : -1;
    });
    this.element.hidden = !order.length;
    this.element.classList.toggle("sh-many", order.length >= 4);
  }

  focus(id: View): void {
    this.buttons.get(id)?.focus({ preventScroll: true });
  }
}
