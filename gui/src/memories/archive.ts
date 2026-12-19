import { arrive } from "../app/arrive";
import { layerOpened, layerStands, type Layer } from "../app/back";
import { glyph } from "../conversation/glyphs";
import type { Bookmark } from "./visit";
import type { Entry } from "../world/memories";
import type { Articles } from "./articles";
import { article, blank, matches, progress, topic, type Filter } from "./collection";
import { icon, type Words } from "./shared";

const PAGE = 24;
const SPLIT = 720;

/** The directory is local. Changing pages never downloads a page of bodies.
 * The reader owns only the open article, including across a revision. */
export class Archive {
  private shelf: Articles | null = null;
  private found: Entry[] = [];
  private offset = 0;
  private hiddenTop = 0;
  private explicit = false;
  private wide = false;
  private readonly topics: HTMLElement;
  private readonly reader: HTMLElement;
  private readonly paper: HTMLElement;
  private readonly pager: HTMLElement;
  private readonly resize: ResizeObserver;
  private readonly last = new Map<HTMLElement, string>();
  private lastArticle?: Entry | null;
  private lastHead: Entry | undefined;
  private lastError = "";
  private lastProof = false;
  private readonly layer: Layer = {
    isOpen: () => this.explicit && !this.wide && !this.root.hidden && this.root.isConnected,
    close: () => this.back(),
  };

  constructor(private readonly root: HTMLElement, private readonly t: Words, private readonly redraw: () => void) {
    this.topics = root.querySelector(".mem-entries")!;
    this.reader = root.querySelector(".mem-reader")!;
    this.pager = root.querySelector(".mem-pages")!;
    this.reader.innerHTML = `<div class="mem-read-nav">
        <button type="button" class="mem-back text-button" data-mem="back">${glyph("back", 16)}${t("目录", "Topics")}</button>
        <span class="mem-place"></span>${icon("previous", "back", t("上一篇", "Previous topic"))}
        ${icon("next", "back", t("下一篇", "Next topic"))}
      </div><div class="mem-paper scroller" tabindex="0"></div>`;
    this.paper = this.reader.querySelector(".mem-paper")!;
    this.topics.onkeydown = (event) => {
      const index = this.indexOf((event.target as HTMLElement).closest<HTMLElement>(".mem-topic"));
      if (index < 0 || event.altKey || event.ctrlKey || event.metaKey) return;
      const direction = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
      if (!direction) return;
      event.preventDefault();
      this.focusRow(index + direction);
    };
    this.pager.onkeydown = (event) => {
      const input = event.target;
      if (!(input instanceof HTMLInputElement) || event.isComposing) return;
      if (event.key !== "Enter" && event.key !== "Escape") return;
      event.preventDefault();
      event.stopPropagation();
      if (event.key === "Enter" && /^\d+$/.test(input.value.trim())) this.move(Number(input.value) - 1);
      input.value = String(this.offset / PAGE + 1);
      input.blur();
    };
    this.pager.addEventListener("focusout", (event) => {
      if (event.target instanceof HTMLInputElement) {
        event.target.value = String(this.offset / PAGE + 1);
        queueMicrotask(() => { if (this.shelf && this.root.isConnected) this.redraw(); });
      }
    });
    this.resize = new ResizeObserver(([entry]) => {
      if (!entry.contentRect.width || this.wide === (entry.contentRect.width >= SPLIT)) return;
      this.wide = !this.wide;
      this.redraw();
    });
    this.resize.observe(root);
  }

  destroy(): void {
    this.resize.disconnect();
    this.clear();
  }

  position(): Pick<Bookmark, "listTop" | "articleTop"> {
    return { listTop: this.wide ? this.topics.scrollTop : this.hiddenTop, articleTop: this.paper.scrollTop };
  }

  restore(shelf: Articles, head: Entry, mark: Bookmark): void {
    this.explicit = true;
    void shelf.returnTo(head).then((article) => {
      if (!article) return;
      requestAnimationFrame(() => {
        if (this.shelf !== shelf || shelf.article !== article || !this.explicit || !this.root.isConnected) return;
        // The first response can arrive before the first ResizeObserver
        // delivery. Settle the pane layout before restoring either offset.
        const wide = this.root.clientWidth >= SPLIT;
        if (wide !== this.wide) {
          this.wide = wide;
          this.redraw();
        }
        this.hiddenTop = mark.listTop;
        if (wide) this.topics.scrollTop = mark.listTop;
        this.paper.scrollTop = mark.articleTop;
        const link = this.paper.querySelector<HTMLElement>(`[data-citation="${mark.citation}"]`);
        link?.focus({ preventScroll: true });
        if (this.wide) this.topics.querySelector('[aria-current="true"]')?.scrollIntoView({ block: "nearest" });
        const box = this.paper.getBoundingClientRect();
        const where = link?.getBoundingClientRect();
        if (where && (where.bottom <= box.top || where.top >= box.bottom)) link?.scrollIntoView({ block: "nearest" });
      });
    });
  }

  reset(): void {
    this.offset = 0;
    this.hiddenTop = 0;
    this.topics.scrollTop = 0;
    this.explicit = false;
    this.shelf?.release();
  }

  clear(): void {
    this.reset();
    this.shelf = null;
    this.found = [];
    this.lastHead = undefined;
    this.lastArticle = null;
    this.lastError = "";
    this.last.clear();
    this.topics.replaceChildren();
    this.pager.replaceChildren();
    this.paper.replaceChildren();
    this.root.querySelector(".mem-scan")!.replaceChildren();
    this.root.querySelector(".mem-place")!.textContent = "";
    this.root.querySelector(".mem-count")!.textContent = "";
    this.root.classList.remove("is-reading", "is-split");
  }

  private patch(node: HTMLElement, html: string): void {
    if (this.last.get(node) === html) return;
    const active = document.activeElement;
    const action = active instanceof HTMLElement && node.contains(active) ? active.dataset.mem : null;
    node.innerHTML = html;
    this.last.set(node, html);
    if (action) node.querySelector<HTMLElement>(`[data-mem="${action}"]`)?.focus({ preventScroll: true });
  }

  draw(shelf: Articles, filter: Filter): void {
    this.shelf = shelf;
    const { root, t } = this;
    const found = this.found = matches(shelf, filter);
    const at = found.findIndex((e) => e.id === shelf.selected);
    const head = found[at];
    if (!head && (!shelf.search || shelf.search.stage === "done")) this.explicit = false;
    if (at >= 0) this.offset = Math.floor(at / PAGE) * PAGE;
    const pages = Math.ceil(found.length / PAGE);
    this.offset = Math.min(this.offset, Math.max(0, pages - 1) * PAGE);
    const visible = found.slice(this.offset, this.offset + PAGE);
    const split = this.wide && !!found.length;
    root.classList.toggle("is-split", split);
    root.classList.toggle("is-reading", this.explicit && !!head);
    if (this.layer.isOpen()) layerStands(this.layer);
    if (!root.hidden && split && !head && !shelf.search && !shelf.selected) {
      void shelf.open(visible[0], "read");
      return;
    }

    const count = shelf.book.entries.length;
    root.querySelector(".mem-count")!.textContent = filter !== "all" || shelf.search
      ? `${found.length} / ${count}` : t(`${count} 条`, String(count));
    this.patch(root.querySelector(".mem-scan")!, progress(shelf, t));
    const active = document.activeElement;
    const focus = active instanceof HTMLElement && this.topics.contains(active) ? active.dataset.entry : null;
    this.patch(this.topics, found.length ? visible.map((e) => topic(e, head === e, t)).join("") : blank(shelf, filter, t));
    if (focus) this.topics.querySelector<HTMLElement>(`[data-entry="${focus}"]`)?.focus({ preventScroll: true });
    const typing = this.pager.querySelector("input") === document.activeElement;
    if (!typing) this.patch(this.pager, pages <= 1 ? "" : `<span>${this.offset + 1}–${this.offset + visible.length} / ${found.length}</span>
      ${icon("prev-page", "back", t("上一页", "Previous page"), this.offset === 0)}
      <label><input aria-label="${t("页码", "Page")}" inputmode="numeric" maxlength="6" value="${this.offset / PAGE + 1}"> / ${pages}</label>
      ${icon("next-page", "back", t("下一页", "Next page"), this.offset + PAGE >= found.length)}`);
    this.reader.classList.toggle("is-empty", !head);
    this.reader.querySelector(".mem-place")!.textContent = head ? `${at + 1} / ${found.length}` : "";
    this.reader.querySelector<HTMLButtonElement>("[data-mem=previous]")!.disabled = at <= 0;
    this.reader.querySelector<HTMLButtonElement>("[data-mem=next]")!.disabled = at + 1 >= found.length;
    if (!head) {
      this.lastHead = undefined;
      this.lastArticle = null;
      this.patch(this.paper, split ? `<p class="mem-muted">${t("选择一个主题阅读", "Choose a topic to read")}</p>` : "");
      return;
    }
    if (head === this.lastHead && shelf.article === this.lastArticle && shelf.proof === this.lastProof && shelf.error === this.lastError) return;
    const changed = this.lastHead?.id !== head.id;
    this.lastHead = head;
    this.lastArticle = shelf.article;
    this.lastProof = shelf.proof;
    this.lastError = shelf.error;
    this.patch(this.paper, article(shelf, head, t));
    if (changed) {
      this.paper.scrollTop = 0;
      if (split) arrive(this.paper, "quiet");
    }
  }

  private indexOf(row: HTMLElement | null): number {
    return row ? this.found.findIndex((e) => e.id === Number(row.dataset.entry)) : -1;
  }

  private move(page: number): void {
    if (!this.shelf || !this.found.length) return;
    const offset = Math.max(0, Math.min(page, Math.ceil(this.found.length / PAGE) - 1)) * PAGE;
    if (this.offset === offset) return;
    this.shelf.release();
    this.offset = offset;
    this.explicit = false;
    this.topics.scrollTop = 0;
    this.redraw();
    arrive(this.topics, "quiet");
  }

  private focusRow(at: number): void {
    const entry = this.found[at];
    if (!entry) return;
    if (at < this.offset || at >= this.offset + PAGE) this.move(Math.floor(at / PAGE));
    const row = this.topics.querySelector<HTMLElement>(`[data-entry="${entry.id}"]`);
    row?.focus({ preventScroll: true });
    row?.scrollIntoView({ block: "nearest" });
  }

  read(head: Entry): void {
    const shelf = this.shelf;
    if (!shelf) return;
    const opening = !this.explicit;
    if (opening && !this.wide) this.hiddenTop = this.topics.scrollTop;
    this.explicit = true;
    if (shelf.selected !== head.id || !shelf.reading || shelf.error) void shelf.open(head, "read");
    else this.redraw();
    if (this.wide) {
      this.topics.querySelector(`[data-entry="${head.id}"]`)?.scrollIntoView({ block: "nearest" });
    } else if (opening) {
      layerOpened(this.layer);
      arrive(this.reader, "forward");
      this.reader.querySelector<HTMLElement>(".mem-back")?.focus({ preventScroll: true });
    }
  }

  private back(): void {
    const at = this.found.findIndex((e) => e.id === this.shelf?.selected);
    this.explicit = false;
    this.root.classList.remove("is-reading");
    this.topics.scrollTop = this.hiddenTop;
    arrive(this.topics.parentElement!, "back");
    this.focusRow(at);
  }

  press(button: HTMLButtonElement, act: string): boolean {
    const shelf = this.shelf;
    if (!shelf) return false;
    switch (act) {
      case "back": this.back(); break;
      case "prev-page": this.move(this.offset / PAGE - 1); break;
      case "next-page": this.move(this.offset / PAGE + 1); break;
      case "read": {
        const head = this.found[this.indexOf(button.closest("[data-entry]"))];
        if (head) this.read(head);
        break;
      }
      case "previous":
      case "next": {
        const at = this.found.findIndex((e) => e.id === shelf.selected);
        const head = this.found[at + (act === "next" ? 1 : -1)];
        if (head) this.read(head);
        break;
      }
      case "proof": {
        const head = this.lastHead;
        if (!head) break;
        void shelf.open(head, "proof").then(() => {
          if (shelf === this.shelf && shelf.selected === head.id && shelf.proof)
            this.paper.querySelector(".mem-sources")?.scrollIntoView({ block: "nearest" });
        });
        break;
      }
      default: return false;
    }
    return true;
  }
}
