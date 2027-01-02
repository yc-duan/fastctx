// A saved file is an optional, separate destination. Adding a reference
// always uses the historical image, never the path or its thumbnail.
import type { Picture, PicturesOptions } from "../pictures";
import { glyph } from "../glyphs";

export class PrintActions {
  private readonly reference: HTMLButtonElement;
  private readonly current: HTMLButtonElement;
  private original: Blob | null = null;
  private selected: Picture | null = null;

  constructor(dialog: HTMLElement, private readonly options: PicturesOptions, close: () => void) {
    const reference = this.reference = document.createElement("button");
    reference.className = "icon-button pv-act";
    reference.type = "button";
    reference.title = options.words.reference;
    reference.setAttribute("aria-label", reference.title);
    reference.innerHTML = glyph("attach", 18);
    reference.onclick = () => {
      const blob = this.original;
      if (reference.disabled || !blob) return;
      close();
      options.reference?.(blob);
    };
    dialog.querySelector(".pv-acts")!.prepend(reference);

    const current = this.current = document.createElement("button");
    current.type = "button";
    current.className = "pv-name pv-current";
    current.onclick = () => {
      const picture = this.selected;
      if (!picture?.saved) return;
      close();
      options.openCurrent?.(picture.machine, picture.saved);
    };
    dialog.querySelector(".pv-name")!.after(current);
  }

  select(picture: Picture): void {
    this.original = null;
    this.selected = picture;
    this.reference.hidden = !this.options.reference || picture.generatedWidth === undefined
      || !picture.attachment || !("tool_image" in picture.attachment);
    this.reference.disabled = true;
    this.reference.title = this.options.words.reference;
    this.current.hidden = !picture.saved || !this.options.openCurrent;
    if (!this.current.hidden) {
      this.current.textContent = picture.name;
      this.current.title = `${this.options.words.openCurrent}: ${picture.saved}`;
      this.current.setAttribute("aria-label", this.current.title);
    }
  }

  decoded(blob: Blob): void {
    if (this.reference.hidden) return;
    this.original = blob;
    this.reference.disabled = false;
  }

  failed(): void {
    this.reference.title = this.options.words.failed("");
  }
}
