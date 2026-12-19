import { escape } from "../conversation/prose";
import type { FileChange } from "./model";
import type { BookWindow, ReadWindow } from "./book-pages";
import type { FilesWords } from "./words";

/** One reader per machine or opened file. Refreshes received during a
 *  request collapse into a single reread. Earlier pages are user driven. */
export class BookReader {
  readonly element = document.createElement("div");
  private window: BookWindow | null = null;
  private active: Promise<void> | null = null;
  private repeat = false;
  private left = false;
  private failed: string | null = null;
  private failedPage = false;

  constructor(
    private readonly words: FilesWords,
    private readonly read: ReadWindow,
    private readonly machine: string,
    private readonly changed: (changes: FileChange[]) => void,
    private readonly path?: string,
  ) {
    this.element.className = "fb-book";
    this.element.setAttribute("role", "status");
    this.element.addEventListener("click", (event) => {
      const control = (event.target as HTMLElement).closest<HTMLElement>("button");
      if (control) void this.load(control.dataset.earlier !== undefined);
    });
  }

  stop(): void {
    this.left = true;
    this.window = null;
  }

  get ready(): boolean {
    return !!this.window;
  }

  get partial(): boolean {
    return !!(this.window?.next || this.window?.partial);
  }

  get problem(): boolean {
    return this.failed !== null;
  }

  load(earlier = false): Promise<void> {
    if (this.left) return Promise.resolve();
    if (this.active) {
      if (!earlier) this.repeat = true;
      return this.active;
    }
    this.failed = null;
    this.active = this.read(this.machine, this.window, earlier, this.path).then((window) => {
      if (this.left) return;
      this.window = window;
      this.changed(window.changes);
    }, (error: unknown) => {
      if (this.left) return;
      this.failed = error instanceof Error ? error.message : String(error);
      this.failedPage = earlier;
      if (!earlier) {
        this.window = null;
        this.changed([]);
      }
    }).finally(() => {
      this.active = null;
      if (this.left) return;
      this.render();
      if (this.repeat) {
        this.repeat = false;
        return this.load();
      }
    });
    this.render();
    return this.active;
  }

  private render(): void {
    const { tree, page } = this.words;
    const action = (label: string, earlier: boolean) =>
      `<button type="button" class="text-button"${earlier ? " data-earlier" : ""}>${escape(label)}</button>`;
    const note = this.active
      ? !this.window || this.window.next ? escape(tree.reading) : ""
      : this.failed !== null
        ? `<span>${escape(tree.failed)} ${escape(this.failed)}</span>${action(tree.retry, this.failedPage)}`
        : this.window?.next ? action(page.earlier, true) : this.window?.partial ? escape(page.partial) : "";
    this.element.hidden = !note;
    this.element.innerHTML = note;
  }
}
