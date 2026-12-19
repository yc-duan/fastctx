import { glyph, type GlyphName } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { t } from "../labels";
import { Horizontal } from "./horizontal";
import { LineViewport, type LineCursor, type LineMatch, type LinePaint, type LineSource } from "../longview";

export function action(id: string, icon: GlyphName, label: string): string {
  return `<button type="button" class="icon-button" data-term="${id}" aria-label="${escape(label)}" title="${escape(label)}">${glyph(icon, 16)}</button>`;
}

export const outputTools = () => `<div class="term-tools" hidden>
  <label>${glyph("search", 16)}<input type="search" enterkeyhint="search" aria-label="${t("搜索输出", "Find in output")}" placeholder="${t("搜索输出", "Find in output")}"></label>
  ${action("previous", "chevron", t("上一个", "Previous match"))}
  ${action("next", "chevron", t("下一个", "Next match"))}
  <input inputmode="numeric" enterkeyhint="go" aria-label="${t("跳转到行", "Go to line")}" placeholder="${t("行号", "Line")}">
  <span role="status"></span>
</div>`;

/** One bounded view of the current stream. Searching and reading both
 * belong to the source, which may live on a different computer. */
export class Output {
  private readonly viewport: LineViewport;
  private readonly horizontal: Horizontal;
  private readonly tools: HTMLElement;
  private readonly find: HTMLInputElement;
  private readonly line: HTMLInputElement;
  private readonly message: HTMLElement;
  private readonly latest: HTMLButtonElement;
  private readonly unsubscribe: () => void;
  private readonly resized: ResizeObserver;
  private request: AbortController | null = null;
  private match: LineMatch | null = null;

  constructor(private readonly root: HTMLElement, readonly source: LineSource, follow: boolean, paint?: LinePaint) {
    const view = this.viewport = new LineViewport(source, {
      label: t("命令输出", "Command output"), numbers: false, follow,
      loading: t("正在读取…", "Loading…"), failed: t("无法读取输出", "Could not read output"),
      interrupted: t("连接中断，正在重连…", "Disconnected, reconnecting…"),
      ...(paint ? { paint } : {}),
    });
    view.element.classList.add("no-pull");
    root.querySelector(".term-screen")!.replaceChildren(view.element);
    this.horizontal = new Horizontal(view);
    this.tools = root.querySelector(".term-tools")!;
    this.find = this.tools.querySelector("input[type=search]")!;
    this.line = this.tools.querySelector("input[inputmode=numeric]")!;
    this.message = this.tools.querySelector("span[role=status]")!;
    this.latest = root.querySelector("[data-term=latest]")!;
    this.find.oninput = () => this.reset();
    this.tools.onkeydown = (e) => {
      if (e.isComposing) return;
      if (e.key === "Enter") {
        e.preventDefault();
        if (e.target === this.line) this.jump();
        else if (e.target === this.find) void this.search(e.shiftKey ? -1 : 1);
        else (e.target as HTMLButtonElement).click();
      }
    };
    this.tools.querySelector<HTMLButtonElement>("[data-term=previous]")!.onclick = () => void this.search(-1);
    this.tools.querySelector<HTMLButtonElement>("[data-term=next]")!.onclick = () => void this.search(1);
    this.latest.onclick = () => {
      this.reset();
      this.viewport.setTop(this.viewport.length * this.viewport.rowHeight);
      this.pin();
      this.viewport.element.focus({ preventScroll: true });
    };
    view.element.addEventListener("scroll", this.pin, { passive: true });
    this.resized = new ResizeObserver(this.pin);
    this.resized.observe(view.element);
    this.unsubscribe = source.subscribe(({ from }) => {
      if (this.match && this.match.line >= from) this.reset();
      this.pin();
    });
    view.shown();
    this.pin();
  }

  private pin = (): void => {
    const { element, length } = this.viewport;
    this.latest.hidden = element.scrollHeight - element.scrollTop - element.clientHeight < 2;
    this.root.querySelector(".term-count")!.textContent = length ? t(`${length.toLocaleString()} 行`, length === 1 ? "1 line" : `${length.toLocaleString()} lines`) : "";
  };

  toggle(show = this.tools.hidden): void {
    this.tools.hidden = !show;
    this.root.querySelector("[data-term=find]")!.setAttribute("aria-expanded", String(show));
    if (show) {
      this.find.focus();
      this.find.select();
    } else {
      this.reset();
      this.viewport.element.focus({ preventScroll: true });
    }
  }

  private reset(): void {
    this.request?.abort();
    this.request = null;
    this.message.textContent = "";
    this.match = null;
    this.viewport.setMatch(null);
  }

  private jump(): void {
    const text = this.line.value.trim();
    const number = Number(text);
    this.reset();
    if (!/^\d+$/.test(text) || number < 1 || number > this.viewport.length) {
      this.message.textContent = t("超出行数", "Out of range");
      return;
    }
    this.viewport.jump(number - 1);
    this.viewport.element.focus({ preventScroll: true });
  }

  private async search(direction: 1 | -1): Promise<void> {
    const query = this.find.value;
    if (!query) return;
    this.request?.abort();
    const request = this.request = new AbortController();
    const { source, match } = this;
    const start: LineCursor = { line: direction === 1 ? 0 : source.extent.length - 1 };
    const from = !match ? start : direction === 1 ? { line: match.line, offset: match.start + 1 }
      : match.start ? { line: match.line, offset: match.start - 1 } : { line: match.line - 1 };
    this.message.textContent = t("查找中…", "Searching…");
    try {
      const locate = (cursor: LineCursor) => cursor.line < 0 || !source.extent.length
        ? null : source.find(query, cursor, direction, request.signal);
      let found = await locate(from);
      if (!found && match && !request.signal.aborted) found = await locate(start);
      if (request.signal.aborted) return;
      this.match = found;
      if (found) this.viewport.jump(found.line, found);
      else this.viewport.setMatch(null);
      this.message.textContent = found ? t(`第 ${found.line + 1} 行`, `Line ${found.line + 1}`) : t("无匹配", "No match");
    } catch {
      if (!request.signal.aborted) this.message.textContent = t("查找失败", "Search failed");
    }
  }

  async visible(signal: AbortSignal): Promise<string> {
    const { start, end } = this.viewport.range;
    return end > start ? (await this.source.read(start, end - start, signal)).join("\n") : "";
  }

  destroy(): void {
    this.request?.abort();
    this.unsubscribe();
    this.resized.disconnect();
    this.horizontal.destroy();
    this.viewport.destroy();
    this.message.textContent = "";
    this.line.value = "";
  }
}
