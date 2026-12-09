// A text file's lines as an editor shows them, wherever one is previewed
// (the user, 2026-12-09: every preview of a text file reads as a change's
// rows do, in their face and under their numbers, without their tints; none
// is set as a page of prose): each line numbered, in the code face, coloured
// for its language. Markdown's lines go on to the next row rather than run
// off sideways, as an editor wraps them, and so are drawn whole while they
// are few enough, in a box that scrolls where its holder bounds it, the
// header it opens with coloured as the YAML it is; so are
// the few lines of any file held here, a row a line. Every other file, and
// one of more lines than that, is a box that draws only the rows in view
// and reads them a screen at a time (`../longview`), a row a line.

import hljs from "highlight.js/lib/common";
import "./text-lines.css";
import { waiting } from "../app/waiting";
import { language } from "../conversation/diff";
import { isMarkdown } from "../conversation/file-kind";
import { LineViewport, type LinePaint, type LineSource } from "../longview";
import { handOnAtEdge } from "../scroll-handoff";

export interface TextLinesOptions {
  /** The file's path: its ending tells its language, and whether its lines
   *  wrap. */
  path: string;
  /** What the lines are called to assistive technology. */
  label: string;
  /** The lines are held here rather than read from a machine: few enough,
   *  they are drawn whole whatever the file is. */
  held?: boolean;
  /** The lines go unnumbered where this is false: a file's end, whose
   *  lines' places in the file are not known. */
  numbered?: boolean;
  /** Shown from its last line, and kept there as it grows. */
  end?: boolean;
  /** Said while the lines are read. */
  reading: string;
  /** Said where they cannot be read, and the failure's own words, for the
   *  pointer resting on that. */
  failed: string | ((error: unknown) => string);
  detail?: (error: unknown) => string;
  /** Said while the way to them is broken. */
  interrupted?: string;
}

/** The most lines, and the most of their text, drawn whole. */
const WHOLE_LINES = 2000;
const WHOLE_CHARS = 512 * 1024;
/** How many lines one read of the whole asks for: lines too long to draw
 *  whole are found out before all of them have come. */
const READ_LINES = 256;

export class TextLines {
  readonly element = document.createElement("div");
  private readonly request = new AbortController();
  private readonly paint: LinePaint;
  private readonly wraps: boolean;
  private readonly stops: (() => void)[] = [];
  /** The box of the lines drawn whole, and the lines as drawn in it. */
  private box: HTMLElement | null = null;
  private drawn: readonly string[] = [];
  private viewport: LineViewport | null = null;
  /** Said over the lines drawn whole while they cannot be read again. */
  private note: HTMLElement | null = null;
  /** A read of the whole is under way; the lines changed meanwhile. */
  private reading = false;
  private stale = false;
  /** The last line of the header the lines drawn whole open with; none
   *  without one. */
  private header = -1;

  constructor(
    private readonly source: LineSource,
    private readonly options: TextLinesOptions,
  ) {
    this.element.className = `tx-lines${options.numbered === false ? " tx-bare" : ""}`;
    this.paint = linePaint(options.path, options.numbered !== false, () => this.header);
    this.wraps = isMarkdown(options.path);
    this.stops.push(source.subscribe(() => this.changed()));
    if (this.whole()) {
      this.wait(options.reading);
      void this.read();
    } else this.scroll();
    // Before any line is drawn, a broken way is said in place of the wait;
    // once it is over, the lines drawn whole are read again, which says so
    // where they are gone.
    const hear = source.interruptions?.((broken) => {
      if (this.viewport) return;
      if (broken && !this.box) this.wait(options.interrupted ?? options.reading);
      else if (!broken && this.box) void this.read();
    });
    if (hear) this.stops.push(hear);
  }

  /** Restores the layout when it returns to the document. */
  shown(): void {
    this.viewport?.shown();
  }

  destroy(): void {
    this.request.abort();
    for (const stop of this.stops) stop();
    this.viewport?.destroy();
    this.viewport = null;
    this.element.remove();
  }

  /** Whether the lines are few enough, and of a kind, to be drawn whole. */
  private whole(): boolean {
    return !this.viewport && (this.wraps || !!this.options.held) && this.source.extent.length <= WHOLE_LINES;
  }

  private changed(): void {
    if (this.viewport) this.digits(this.viewport.element);
    else void this.read();
  }

  private wait(said: string): void {
    this.element.innerHTML = waiting({ label: said, shape: "lines", rows: 8 });
  }

  /** Reads every line and draws them, again while they change under the
   *  read; lines grown past what is drawn whole turn to the box that
   *  scrolls. */
  private async read(): Promise<void> {
    if (this.reading) {
      this.stale = true;
      return;
    }
    this.reading = true;
    const { signal } = this.request;
    try {
      again: for (;;) {
        this.stale = false;
        if (!this.whole()) return this.scroll();
        const { length } = this.source.extent;
        const lines: string[] = [];
        let chars = 0;
        for (let from = 0; from < length; from += READ_LINES) {
          const part = await this.source.read(from, Math.min(READ_LINES, length - from), signal);
          if (signal.aborted) return;
          if (this.stale) continue again;
          for (const line of part) chars += line.length;
          if (chars > WHOLE_CHARS) return this.scroll();
          lines.push(...part);
        }
        return this.draw(lines);
      }
    } catch (error) {
      if (signal.aborted) return;
      // What was drawn before stays, under the failure said.
      const { failed, detail } = this.options;
      const note = this.note ?? document.createElement("p");
      note.className = "tx-note";
      note.textContent = typeof failed === "function" ? failed(error) : failed;
      note.title = detail ? detail(error) : String(error);
      this.note = note;
      if (this.box) this.element.prepend(note);
      else this.element.replaceChildren(note);
    } finally {
      this.reading = false;
    }
  }

  /** The lines whole: a row each, only those that differ drawn again. */
  private draw(lines: readonly string[]): void {
    let box = this.box;
    // Read at its end, it stays there as lines come.
    const atEnd = box ? box.scrollTop + box.clientHeight >= box.scrollHeight - 1 : true;
    if (!box) {
      box = document.createElement("div");
      box.className = `tx-whole${this.wraps ? " tx-wrapped" : ""}`;
      box.tabIndex = 0;
      box.setAttribute("role", "region");
      box.setAttribute("aria-label", this.options.label);
      handOnAtEdge(box);
      this.box = box;
      this.drawn = [];
      this.element.replaceChildren(box);
    }
    this.note?.remove();
    this.note = null;
    this.digits(box);
    // A header that begins or ends elsewhere colours other lines: all are
    // drawn again.
    const header = this.wraps ? headerEnd(lines) : -1;
    if (header !== this.header) {
      this.header = header;
      this.drawn = [];
    }
    for (let index = 0; index < lines.length; index += 1) {
      const held = box.children[index];
      if (held && this.drawn[index] === lines[index]) continue;
      const row = document.createElement("div");
      row.className = "lv-line";
      this.paint(row, lines[index]!, index, null);
      if (held) held.replaceWith(row);
      else box.append(row);
    }
    while (box.childElementCount > lines.length) box.lastElementChild!.remove();
    this.drawn = lines;
    if (this.options.end && atEnd) box.scrollTop = box.scrollHeight;
  }

  /** The lines in a box that draws those in view. */
  private scroll(): void {
    if (this.viewport) return;
    const { label, reading, failed, interrupted, end } = this.options;
    const viewport = new LineViewport(this.source, { label, paint: this.paint, loading: reading, failed, ...(interrupted ? { interrupted } : {}), ...(end ? { follow: true } : {}) });
    this.digits(viewport.element);
    this.box = null;
    this.drawn = [];
    this.header = -1;
    this.note = null;
    this.viewport = viewport;
    this.element.replaceChildren(viewport.element);
  }

  /** The numbers' column is as wide as the last line's number. */
  private digits(holder: HTMLElement): void {
    holder.style.setProperty("--line-digits", String(Math.max(2, String(this.source.extent.length).length)));
  }
}

/** The last line of the header a Markdown file opens with, between two
 *  lines of three dashes; none without one. */
function headerEnd(lines: readonly string[]): number {
  if (lines[0]?.trimEnd() !== "---") return -1;
  for (let at = 1; at < lines.length; at += 1) if (lines[at]!.trimEnd() === "---") return at;
  return -1;
}

/** Draws a line under its number, unless `numbered` is false, in its
 *  language's colours where it has one. `header`: the last line of the
 *  header the lines open with, which are YAML whatever the file is. */
export function linePaint(path: string, numbered = true, header: () => number = () => -1): LinePaint {
  const own = language(path);
  return (row, line, index, match) => {
    const lang = index <= header() ? "yaml" : own;
    if (numbered) {
      const number = document.createElement("span");
      number.className = "lv-number";
      number.textContent = String(index + 1);
      number.setAttribute("aria-hidden", "true");
      row.append(number);
    }
    const text = document.createElement("span");
    text.className = "lv-text";
    if (match) {
      const mark = document.createElement("mark");
      mark.textContent = line.slice(match.start, match.end);
      text.append(line.slice(0, match.start), mark, line.slice(match.end));
    } else if (lang && line) text.innerHTML = hljs.highlight(line, { language: lang, ignoreIllegals: true }).value;
    else text.textContent = line;
    row.append(text);
  };
}

/** A text held here as the lines an editor numbers: the last line's ending
 *  begins no line of its own. */
export function linesOf(text: string): string[] {
  return text.replace(/\r?\n$/, "").split(/\r?\n/);
}
