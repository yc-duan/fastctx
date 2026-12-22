// The same queue stays mounted while the keyboard opens or closes. In a
// short pane the summary opens the rows over the draft, including any edit
// already in progress.
import { layerOpened } from "../app/back";
import { glyph } from "./glyphs";
import type { QueueWords } from "./queue";

export class QueueShelf {
  private readonly toggle = document.createElement("button");
  private readonly label = document.createElement("span");
  private readonly content: HTMLElement;
  private readonly watch: MutationObserver;

  constructor(
    private readonly shelf: HTMLElement,
    private readonly words: QueueWords,
    private readonly english: boolean,
  ) {
    this.content = shelf.querySelector(".queue-content")!;
    this.toggle.type = "button";
    this.toggle.className = "queue-toggle";
    this.toggle.setAttribute("aria-expanded", "false");
    this.toggle.innerHTML = glyph("chevron", 18);
    this.toggle.prepend(this.label);
    this.toggle.addEventListener("click", () => this.isOpen() ? this.close() : this.open());
    const shade = document.createElement("div");
    shade.className = "queue-shade";
    shade.addEventListener("click", () => this.close());
    const panel = document.createElement("div");
    panel.className = "queue-sheet";
    panel.append(this.toggle, this.content);
    shelf.append(shade, panel);
    this.content.addEventListener("focusin", () => {
      if (!this.isOpen() && this.toggle.offsetHeight) this.open();
    });
    shelf.addEventListener("focusout", (event) => {
      if (event.relatedTarget instanceof Node && !shelf.contains(event.relatedTarget)) this.close();
    });
    shelf.addEventListener("keydown", (event) => {
      if (event.key !== "Escape" || event.defaultPrevented || !this.isOpen()) return;
      event.stopPropagation();
      this.close();
    });
    this.watch = new MutationObserver(() => this.summarize());
    shelf.hidden = true;
    this.watch.observe(this.content, { childList: true, subtree: true });
  }

  /** Settle queued DOM changes before measuring a sent bubble. */
  flush(): void {
    if (this.watch.takeRecords().length) this.summarize();
  }

  private summarize(): void {
    const rows = this.content.querySelectorAll(".send-queue:not([hidden]) .queue-row");
    this.shelf.hidden = !rows.length;
    if (!rows.length) {
      this.close();
      return;
    }
    const alert = this.content.querySelector(".send-queue:not([hidden]) :is(.held, .returned, .unsure, .wrong)");
    const label = alert ? (this.english ? `Review (${rows.length})` : `待处理 ${rows.length} 条`) : this.words.waiting(rows.length);
    this.toggle.classList.toggle("held", !!alert);
    if (this.label.textContent !== label) this.label.textContent = label;
    // Replacing an edited row can also remove the only focused control.
    if (this.isOpen() && document.activeElement === document.body) this.toggle.focus({ preventScroll: true });
  }

  private open(): void {
    this.toggle.setAttribute("aria-expanded", "true");
    layerOpened(this);
  }

  isOpen(): boolean {
    return this.toggle.getAttribute("aria-expanded") === "true" && !!this.toggle.offsetHeight;
  }

  close(): void {
    if (this.content.contains(document.activeElement) && this.isOpen()) this.toggle.focus({ preventScroll: true });
    this.toggle.setAttribute("aria-expanded", "false");
  }

  dispose(): void {
    this.close();
    this.watch.disconnect();
  }
}
