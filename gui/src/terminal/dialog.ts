import { Sheet } from "../app/confirm";
import { detailOf } from "../app/problem";
import { glyph } from "../conversation/glyphs";
import type { OpenedLines } from "../conversation/run-output";
import { t } from "../labels";
import { MemoryLines, type LinePaint } from "../longview";
import { action, Output, outputTools } from "./output";
import "./terminal.css";

export interface Transcript {
  command: string;
  machine?: string | null;
  job?: string | null;
  cwd?: string | null;
  inputNote?: string;
  status: string;
  running?: boolean;
  failed?: boolean;
  lines?: readonly string[];
  paint?: LinePaint;
  omitted?: ReadonlySet<number>;
  /** Markup produced by the conversation's own image renderer. */
  media?: string;
  note?: string;
  more?: HTMLElement;
  /** Remains stable across timeline updates for the same output. */
  stream?: { key: string; open(): Promise<OpenedLines> };
}

interface Actions {
  host?: HTMLElement;
  closed?(): void;
  save?(): Promise<string | null>;
  refresh?(): void;
}

const closeLines = (lines: OpenedLines) => void lines.close().catch(() => {});
let current: Terminal | null = null;

export function closeTerminal(): void {
  current?.dismiss();
}

/** A read-only terminal. A command can finish while the reader is open.
 * The dialog, not the row that launched it, owns the live output handle. */
export class Terminal {
  private readonly sheet = new Sheet("command-terminal", true);
  private readonly body = this.sheet.body;
  private readonly local = new MemoryLines([]);
  private readonly lifetime = new AbortController();
  private readonly find = <E extends HTMLElement = HTMLElement>(selector: string) => this.body.querySelector<E>(selector)!;
  private output: Output | null = null;
  private full: OpenedLines | null = null;
  private release: (() => void) | null = null;
  private interrupted = false;
  private key: string | null = null;
  private ticket = 0;
  private loading = false;
  private problem = "";
  private preview = false;
  private messageTimer = 0;
  private frame: Transcript;

  constructor(frame: Transcript, private readonly actions: Actions = {}) {
    closeTerminal();
    current = this;
    this.frame = frame;
    const title = t("命令", "Command");
    this.sheet.dialog.setAttribute("aria-label", title);
    this.body.innerHTML = `<header class="term-head">
        ${glyph("terminal", 19)}<h2 class="term-host"></h2><span class="term-id"></span>
        <span class="term-state" role="status"></span>
        ${action("close", "close", t("关闭", "Close"))}
      </header>
      <div class="term-input">
        <div class="term-bar"><span>${t("输入", "Input")}</span><span class="term-input-note"></span><span class="term-cwd" dir="auto"></span>
          ${action("copy-input", "copy", t("复制命令", "Copy command"))}</div>
        <div class="term-script" role="region" aria-label="${t("命令输入", "Command input")}" tabindex="0"><span aria-hidden="true">$</span><pre dir="ltr"></pre></div>
      </div>
      <div class="term-bar term-output-head">
        <span class="term-label"></span><span class="term-count"></span>
        <button type="button" class="text-button" data-term="switch" hidden></button>
        ${action("find", "search", t("搜索输出", "Search output"))}
        ${action("copy-output", "copy", t("复制输出", "Copy output"))}
        ${actions.refresh ? action("refresh", "reread", t("刷新", "Refresh")) : ""}
        ${actions.save ? action("save", "save", t("另存原始输出", "Save original output")) : ""}
      </div>
      ${outputTools()}
      <div class="term-console">
        <div class="term-screen"></div>
        <span class="term-empty"></span>
        <button type="button" class="term-latest" data-term="latest" hidden>${glyph("chevron", 15)}${t("回到末尾", "Jump to end")}</button>
      </div>
      <div class="term-media scroller" hidden></div>
      <footer class="term-foot">
        <div class="term-note" role="status"></div>
        <button type="button" class="text-button" data-term="retry" hidden>${t("重试", "Retry")}</button>
        <div class="term-more"></div>
        <span class="term-message" role="status"></span>
      </footer>`;
    this.body.onsubmit = (event) => event.preventDefault();
    this.body.addEventListener("click", (event) => {
      const button = (event.target as Element).closest<HTMLButtonElement>("[data-term]");
      if (button) this.press(button.dataset.term!);
    });
    this.body.addEventListener("keydown", (e) => {
      if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && e.key.toLowerCase() === "f") {
        e.preventDefault();
        e.stopPropagation();
        this.output?.toggle(true);
      } else if (!e.isComposing && e.key === "Escape" && !this.find(".term-tools").hidden) {
        e.preventDefault();
        e.stopPropagation();
        this.output?.toggle(false);
      }
    });
    this.sheet.dialog.addEventListener("close", () => this.dispose(), { once: true });
    addEventListener("hashchange", this.dismiss, { signal: this.lifetime.signal });
    actions.host?.append(this.sheet.dialog);
    // Do not shrink a live console under the reader when the job finishes.
    if (!frame.stream && !frame.running && !frame.media) this.body.classList.add("term-recorded");
    this.sheet.show();
    this.find(".term-script").focus({ preventScroll: true });
    this.update(frame);
  }

  get open(): boolean {
    return !this.lifetime.signal.aborted && this.sheet.dialog.open;
  }

  update(frame: Transcript): void {
    if (!this.open) return;
    const prior = this.frame;
    this.frame = frame;
    const host = this.find(".term-host");
    host.title = host.textContent = frame.machine || t("命令", "Command");
    this.find(".term-id").textContent = frame.job ?? "";
    const cwd = this.find(".term-cwd");
    cwd.title = cwd.textContent = frame.cwd ?? "";
    this.find(".term-input-note").textContent = frame.inputNote ?? "";
    const script = this.find("pre");
    if (script.textContent !== frame.command) script.textContent = frame.command || t("未提供命令", "Command unavailable");
    this.find<HTMLButtonElement>("[data-term=copy-input]").disabled = !frame.command;
    const media = this.find(".term-media");
    this.body.classList.toggle("term-picture-only", !!frame.media && !frame.lines?.length && !frame.stream);
    if (prior.media !== frame.media || (!media.childElementCount && frame.media)) media.innerHTML = frame.media ?? "";
    media.hidden = !frame.media;
    const more = this.find(".term-more");
    if (frame.more !== more.firstChild) more.replaceChildren(...(frame.more ? [frame.more] : []));
    const key = frame.stream?.key ?? null;
    if (this.key !== key) {
      this.releaseStream();
      this.key = key;
      this.preview = false;
      if (frame.stream) void this.connect(frame.stream);
    }
    const lines = frame.lines ?? [];
    if (this.body.classList.contains("term-recorded")) {
      if (frame.running || frame.stream || frame.media) this.body.classList.remove("term-recorded");
      else this.body.style.setProperty("--term-rows", String(Math.min(32, Math.max(lines.length, 4))));
    }
    if (!this.output || prior.lines !== frame.lines || frame.running !== prior.running) {
      this.local.replace(lines, !frame.running);
    }
    this.draw(prior.paint !== frame.paint && !this.full);
  }

  noMoreSteps(): void {
    this.update({ ...this.frame, running: false, status: t("仅有记录", "Recorded"),
      note: t("这一步已从实时列表折叠，保留上次收到的输出。", "This step is no longer listed. Showing its last recorded output.") });
  }

  private async connect(stream: NonNullable<Transcript["stream"]>): Promise<void> {
    const request = ++this.ticket;
    this.loading = true;
    this.problem = "";
    try {
      const lines = await stream.open();
      if (this.ticket !== request || !this.open) return closeLines(lines);
      if (lines.extent.missing) {
        closeLines(lines);
        throw new Error(t("原始输出已不可用", "The original output is no longer available"));
      }
      this.full = lines;
      const heard = lines.subscribe(() => {
        if (!lines.extent.missing) return this.status();
        this.releaseStream();
        this.problem = t("原始输出已不可用", "The original output is no longer available");
        this.draw();
      });
      const resumed = lines.interruptions?.((event) => {
        this.interrupted = !!event;
        this.status();
      });
      this.release = () => { heard(); resumed?.(); };
    } catch (error) {
      if (this.ticket !== request || !this.open) return;
      this.problem = error && typeof error === "object" && "message" in error ? String(error.message) : detailOf(error);
    }
    if (this.ticket !== request || !this.open) return;
    this.loading = false;
    this.draw();
  }

  private draw(force = false): void {
    const source = this.preview || !this.full ? this.local : this.full;
    if (force || this.output?.source !== source) {
      const focused = this.find(".term-screen").contains(document.activeElement);
      this.output?.destroy();
      this.output = new Output(this.body, source, !!this.frame.running || !source.extent.complete, source === this.local ? this.frame.paint : undefined);
      if (focused) this.find(".lv-viewport").focus({ preventScroll: true });
    }
    this.status();
  }

  private status(): void {
    const { frame, full, output } = this;
    const live = full && !full.extent.complete;
    const complete = full?.extent.complete && frame.running;
    const status = this.find(".term-state");
    status.classList.toggle("is-live", !this.interrupted && (!!live || (!full && !!frame.running && !this.problem)));
    status.classList.toggle("is-failed", !!frame.failed);
    const label = this.interrupted ? t("重连中…", "Reconnecting…")
      : this.problem && frame.running ? t("状态未知", "Unknown")
      : complete ? t("输出已结束", "Output ended") : live ? t("运行中", "Running") : frame.status;
    if (status.textContent !== label) status.textContent = label;
    const raw = full && output?.source === full;
    const has = !!output?.source.extent.length;
    this.find(".term-label").textContent = raw && this.local.extent.length ? t("完整输出", "Full output") : t("输出", "Output");
    const toggle = this.find("[data-term=switch]");
    toggle.hidden = !full || !this.local.extent.length;
    toggle.textContent = raw ? t("查看回执", "Show excerpt") : t("查看完整输出", "Full output");
    const copy = this.find<HTMLButtonElement>("[data-term=copy-output]");
    copy.disabled = !has;
    copy.title = raw ? t("复制可见行", "Copy visible lines") : t("复制输出", "Copy output");
    copy.setAttribute("aria-label", copy.title);
    const empty = this.find(".term-empty");
    empty.hidden = has || !!frame.media || this.interrupted;
    empty.textContent = this.loading ? t("正在读取…", "Loading…")
      : this.problem ? t("无法读取输出", "Could not read output")
      : live || (!full && frame.running) ? t("等待输出…", "Waiting for output…") : t("没有输出", "No output");
    const note = this.find(".term-note");
    note.textContent = this.problem ? (has ? t("未能读取完整输出，保留已收到的片段。", "Only the recorded excerpt is available.") : this.problem)
      : this.loading && has ? t("正在读取完整输出…", "Opening full output…") : !raw ? frame.note ?? "" : "";
    note.title = this.problem;
    this.find("[data-term=retry]").hidden = !this.problem;
    this.find("[data-term=save]")?.toggleAttribute("disabled", this.loading || !!this.problem);
  }

  private press(act: string): void {
    switch (act) {
      case "close": this.sheet.close(); break;
      case "refresh": this.actions.refresh?.(); break;
      case "save": if (this.actions.save) void this.save(this.actions.save); break;
      case "find": this.output?.toggle(); break;
      case "switch": this.preview = !this.preview; this.draw(); break;
      case "copy-input": void this.copy(true); break;
      case "copy-output": void this.copy(false); break;
      case "retry":
        if (this.frame.stream && !this.loading) {
          void this.connect(this.frame.stream);
          this.status();
        }
        break;
    }
  }

  private flash(text: string): void {
    if (!this.open) return;
    const message = this.find(".term-message");
    message.textContent = text;
    clearTimeout(this.messageTimer);
    this.messageTimer = window.setTimeout(() => { message.textContent = ""; }, 2200);
  }

  private async copy(input: boolean): Promise<void> {
    try {
      const { frame, output } = this;
      const text = input ? frame.command : output?.source === this.local
        ? frame.lines?.filter((_, i) => !frame.omitted?.has(i)).join("\n")
        : await output?.visible(this.lifetime.signal);
      if (!this.open || text === undefined) return;
      await navigator.clipboard.writeText(text);
      this.flash(t("已复制", "Copied"));
    } catch {
      this.flash(t("无法复制，请选择文字手动复制", "Select the text to copy manually"));
    }
  }

  private async save(save: () => Promise<string | null>): Promise<void> {
    if (this.sheet.busy) return;
    this.sheet.busy = this.body.inert = true;
    try {
      const result = await save();
      if (result) this.flash(result);
    } catch (error) {
      this.flash(detailOf(error));
    } finally {
      this.sheet.busy = this.body.inert = false;
    }
  }

  private releaseStream(): void {
    this.ticket++;
    this.release?.();
    this.release = null;
    this.interrupted = false;
    if (this.full) closeLines(this.full);
    this.full = null;
    this.problem = "";
    this.loading = false;
  }

  dismiss = (): void => {
    this.dispose();
    this.sheet.dismiss();
  };

  private dispose(): void {
    if (this.lifetime.signal.aborted) return;
    this.lifetime.abort();
    clearTimeout(this.messageTimer);
    this.output?.destroy();
    this.releaseStream();
    if (current === this) current = null;
    this.actions.closed?.();
  }
}
