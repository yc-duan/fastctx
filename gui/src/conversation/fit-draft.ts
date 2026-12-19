// A draft's box as tall as its words, up to the most its style allows.
//
// It is measured on a hidden copy of itself, beside it so the same style
// applies, never by collapsing the box: a box collapsed for a moment gives
// the conversation above it its room back, and at the foot of the
// conversation the browser scrolls it up a line to keep within the room,
// so each key pressed shook the page.

export class DraftFit {
  private mirror: HTMLTextAreaElement | null = null;
  private frame = 0;
  private width = 0;
  private height = 0;
  private watching = false;
  private readonly size = new ResizeObserver(() => this.resized());

  constructor(private readonly input: HTMLTextAreaElement) {}

  /** Fits the box to its words before the next frame is drawn: however
   *  often the words change meanwhile (a key, the shared draft's echo of
   *  it, a chip), it is measured once, as they stand then. Each measure
   *  reads the page's layout, which a key pressed made several times over
   *  in a long conversation (codex-17110933: 1,413 layouts for 100 keys). */
  fit(): void {
    if (this.frame) return;
    if (!this.watching) this.size.observe(this.input);
    this.watching = true;
    this.frame = requestAnimationFrame(() => {
      this.frame = 0;
      this.measure();
    });
  }

  stop(): void {
    cancelAnimationFrame(this.frame);
    this.frame = 0;
    this.size.disconnect();
    this.watching = false;
    this.width = this.height = 0;
  }

  private resized(): void {
    const { input, height } = this;
    const widthChanged = input.clientWidth !== this.width;
    this.width = input.clientWidth;
    this.height = input.clientHeight;
    if (!this.width) return;
    if (widthChanged) this.fit();
    // A keyboard, a queue or a tray can shorten the field without a key
    // press. Keep a visible insertion point in view across that change.
    if (!input.matches(":focus") || this.height >= height || input.selectionStart !== input.selectionEnd) return;
    if (input.selectionEnd === input.textLength) {
      if (input.scrollHeight - input.scrollTop <= height + 2) input.scrollTop = input.scrollHeight;
      return;
    }
    const copy = this.mirrorOf();
    copy.value = input.value.slice(0, input.selectionEnd);
    const bottom = copy.scrollHeight;
    if (bottom > input.scrollTop + this.height && bottom <= input.scrollTop + height + 2) input.scrollTop = bottom - this.height;
  }

  private measure(): void {
    const { input } = this;
    const width = input.isConnected ? input.getBoundingClientRect().width : 0;
    if (width === 0) return;
    const mirror = this.mirrorOf();
    mirror.style.width = `${width}px`;
    // A chip over the head of the input indents its first line.
    mirror.style.textIndent = input.style.textIndent;
    mirror.value = input.value;
    const height = `${mirror.scrollHeight}px`;
    if (input.style.height !== height) input.style.height = height;
  }

  private mirrorOf(): HTMLTextAreaElement {
    if (this.mirror?.isConnected) return this.mirror;
    const mirror = document.createElement("textarea");
    mirror.rows = this.input.rows;
    mirror.tabIndex = -1;
    mirror.setAttribute("aria-hidden", "true");
    mirror.className = this.input.className;
    Object.assign(mirror.style, {
      position: "absolute",
      top: "0",
      left: "0",
      height: "0",
      minHeight: "0",
      overflow: "hidden",
      visibility: "hidden",
      pointerEvents: "none",
      boxSizing: getComputedStyle(this.input).boxSizing,
    });
    this.input.after(mirror);
    this.mirror = mirror;
    return mirror;
  }
}
