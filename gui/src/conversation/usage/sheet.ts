// One sheet for the present context, a range of reported usage, and the
// actual calls made over that range. It never changes the reader's window
// until a specific call is opened.

import { Sheet } from "../../app/confirm";
import { arrive } from "../../app/arrive";
import type { Interval, ToolCall, ToolOrder, UsageQuery, UsageReport } from "../../world/conversation-usage";
import type { Conversation } from "../conversation";
import { glyph } from "../glyphs";
import { escape } from "../prose";
import { graph, UsageChart } from "./chart";
import { localUsage } from "./local";
import { account, current, ledger, type LiveUsage } from "./overview";
import { number, type Say, type UsageWords } from "./labels";
import { anchor, tools } from "./tools";
import "./sheet.css";
import "./tools.css";

const initial = (): UsageQuery => ({ range: null, order: "recent", tool: null, offset: 0 });
type Pane = "overview" | "tools";

export class UsageSheet {
  private readonly sheet = new Sheet("cu-report", true);
  private readonly say: Say;
  private query = initial();
  private pane: Pane = "overview";
  private chart: UsageChart | null = null;
  private report: UsageReport | null = null;
  private limited = false;
  private owner = "";
  private version = "";
  private epoch = 0;
  private busy = false;
  private refresh = 0;
  private dirty = false;
  private scroll = 0;
  private pendingSince = 0;
  private examined = 0;
  private jumping = false;
  private selection: number | null = null;
  private readonly filter: HTMLElement;
  private readonly search: HTMLInputElement;
  private filtering = 0;

  constructor(
    private readonly conversation: Conversation,
    private readonly words: UsageWords,
    english: boolean,
    private readonly live: () => LiveUsage,
    private readonly openCall: (call: ToolCall, current: () => boolean) => Promise<boolean>,
  ) {
    const say = this.say = (zh: string, en: string) => english ? en : zh;
    const { dialog, body } = this.sheet;
    dialog.setAttribute("aria-label", say("会话用量", "Conversation usage"));
    body.innerHTML = `<header class="cu-head">
      <h2 class="sheet-title">${say("会话用量", "Conversation usage")}</h2>
      <div class="segmented cu-tabs">
        <button type="button" class="segment chosen" data-pane="overview" aria-pressed="true">${say("总览","Overview")}</button>
        <button type="button" class="segment" data-pane="tools" aria-pressed="false">${say("工具调用","Tool calls")}<span></span></button>
      </div>
      <button class="icon-button sheet-close" type="button" aria-label="${escape(words.close)}">${glyph("close",18)}</button>
    </header>
    <div class="cu-notice" role="status" hidden></div>
    <div class="cu-find" hidden>
      ${glyph("search",16)}
      <input type="search" maxlength="100" aria-label="${say("筛选调用","Filter calls")}" placeholder="${say("筛选工具、操作或机器","Filter by tool, action or machine")}">
      <button data-clear-filter class="icon-button" type="button" aria-label="${say("取消筛选","Clear filter")}">${glyph("close",16)}</button>
    </div>
    <div class="cu-page"></div>`;
    this.filter = body.querySelector(".cu-find")!;
    this.search = this.filter.querySelector("input")!;
    this.search.addEventListener("input", event => {
      if (event instanceof InputEvent && event.isComposing) return;
      this.queueFilter();
    });
    this.search.addEventListener("compositionend", () => this.queueFilter());
    dialog.addEventListener("keydown", event => {
      if (this.pane !== "tools" || event.isComposing) return;
      if ((event.metaKey || event.ctrlKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "f") {
        event.preventDefault(); event.stopPropagation();
        this.showFilter();
      } else if (!this.filter.hidden && event.key === "Escape") {
        event.preventDefault(); event.stopPropagation();
        this.clearFilter();
      }
    });
    // A search submitted by the on-screen keyboard must not dismiss the dialog.
    body.addEventListener("submit", event => event.preventDefault());
    body.addEventListener("click", (event) => this.click(event));
    dialog.addEventListener("close", () => { if (!dialog.open) this.stop(); });
  }

  get open(): boolean { return this.sheet.dialog.open; }

  show(again = false): void {
    this.stop();
    if (!again || this.owner !== this.conversation.searchIdentity) {
      this.pane = "overview";
      this.selection = null;
      this.search.value = "";
      this.query = initial();
      this.scroll = 0;
    }
    this.owner = this.conversation.searchIdentity;
    this.report = null;
    this.limited = false;
    this.selectTab();
    this.notice("");
    this.sheet.show();
    this.sheet.body.querySelector<HTMLButtonElement>(".cu-tabs .chosen")?.focus({ preventScroll: true });
    this.load();
  }

  close(): void { this.sheet.close(); }
  dispose(): void { this.stop(); this.sheet.dismiss(); }

  private stop(): void {
    this.epoch++;
    this.chart?.destroy();
    this.chart = null;
    clearTimeout(this.refresh);
    clearTimeout(this.filtering);
    this.filtering = 0;
    this.dirty = this.busy = this.jumping = false;
    this.sheet.body.removeAttribute("aria-busy");
    this.refresh = 0;
    this.sheet.body.querySelector(".cu-page")!.replaceChildren();
  }

  /** Only changes to the watched conversation schedule work. No polling
   * while closed, idle, or waiting for a previous response. */
  changed(): void {
    if (!this.open) return;
    if (this.conversation.searchIdentity !== this.owner) { this.show(); return; }
    const key = this.stamp();
    if (key === this.version) return;
    this.dirty = true;
    this.schedule();
  }

  private stamp(): string {
    const now = this.live();
    return [this.conversation.searchVersion, now.latest.length, now.latest.at(-1)?.at, now.context?.used,
      now.context?.window, now.usage?.limits_at, now.usage?.cost_usd].join(":");
  }

  private schedule(): void {
    if (!this.dirty || this.busy || this.refresh || this.filtering || this.jumping || !this.open) return;
    this.refresh = window.setTimeout(() => {
      this.refresh = 0;
      if (this.chart?.selecting || this.jumping) return this.schedule();
      const calls = this.sheet.body.querySelector(".cu-calls");
      const first = this.report?.calls[0];
      if (this.pane === "tools" && this.report && (this.report.offset || calls?.scrollTop)) {
        this.query = { ...this.query, offset: this.report.offset, anchor: anchor(first, this.query.order, "at") ?? null };
      }
      this.load();
    }, 1200);
  }

  private load(reset = false): void {
    if (!this.open) return;
    clearTimeout(this.refresh);
    this.refresh = 0;
    this.version = this.stamp();
    this.dirty = false;
    this.busy = true;
    this.jumping = false;
    const epoch = ++this.epoch;
    this.pendingSince = performance.now();
    this.examined = 0;
    if (reset) this.scroll = 0;
    if (!this.report) this.waiting(0);
    this.sheet.body.setAttribute("aria-busy", "true");
    void this.read(epoch, reset);
  }

  private waiting(examined: number): void {
    const { say } = this;
    const title = examined ? say(`已核对 ${number(examined)} 条记录`, `Checked ${number(examined)} records`) :
      say("正在统计整段对话…", "Reading the full conversation…");
    this.sheet.body.querySelector(".cu-page")!.innerHTML = `<div class="cu-empty" role="status">${title}</div>`;
  }

  private async read(epoch: number, reset: boolean): Promise<void> {
    const current = () => this.open && epoch === this.epoch && this.owner === this.conversation.searchIdentity;
    const { say, conversation } = this;
    try {
      const request = conversation.usage(this.query);
      const answer = request ? await request : null;
      if (!current()) return;
      if (answer?.state === "preparing") {
        // A large archive can take time on slow disks. Time out a
        // stalled source, never a scan that is still moving forward.
        if (answer.examined > this.examined) {
          this.examined = answer.examined;
          this.pendingSince = performance.now();
        }
        if (performance.now() - this.pendingSince > 60_000) throw new Error(say("历史仍在整理", "History is still being prepared"));
        if (!this.report) this.waiting(answer.examined);
        this.refresh = window.setTimeout(() => {
          this.refresh = 0;
          if (current()) void this.read(epoch, reset);
        }, answer.examined ? 75 : 750);
        return;
      }
      if (this.chart?.selecting) { this.dirty = true; return; }
      this.limited = answer?.state === "unsupported" || (!answer && (conversation.paged || conversation.gaps().length > 0));
      this.report = answer?.state === "ready" ? answer.report : localUsage(conversation, this.query);
      this.notice(answer?.state === "unsupported"
        ? say("节点或中枢版本较早，暂时只统计已加载的记录。", "This node or hub is older. Only loaded records can be counted.")
        : "");
      this.draw(reset ? "quiet" : null, reset);
    } catch (error) {
      if (!current()) return;
      this.limited = true;
      this.report = localUsage(conversation, this.query);
      this.draw(null, reset);
      this.notice(say("完整记录暂不可用", "Full history unavailable"), true, String(error));
    } finally {
      if (current() && !this.refresh) {
        this.busy = false;
        this.sheet.body.removeAttribute("aria-busy");
        this.schedule();
      }
    }
  }

  private notice(text: string, retry = false, reason = ""): void {
    const status = this.sheet.body.querySelector<HTMLElement>(".cu-notice")!;
    status.hidden = !text;
    status.title = reason;
    status.innerHTML = escape(text) + (retry ? ` <button type="button" class="text-button" data-retry>${this.say("重试","Retry")}</button>` : "");
  }

  private queueFilter(): void {
    clearTimeout(this.filtering);
    this.filtering = window.setTimeout(() => {
      this.filtering = 0;
      const search = this.search.value.trim();
      if ((this.query.search ?? "") === search) { this.schedule(); return; }
      this.query = { ...this.query, search, anchor: null, offset: 0, tool: null };
      this.load(true);
    }, 200);
  }

  private showFilter(): void {
    this.filter.hidden = false;
    this.search.focus();
    this.search.select();
  }

  private clearFilter(): void {
    clearTimeout(this.filtering);
    this.filtering = 0;
    this.search.value = "";
    this.filter.hidden = true;
    if (this.query.search) {
      this.query = { ...this.query, search: "", anchor: null, offset: 0, tool: null };
      this.load(true);
    } else this.schedule();
    this.sheet.body.querySelector<HTMLElement>(".cu-toolbar [data-filter]")?.focus();
  }

  private selectTab(): void {
    this.filter.hidden = this.pane !== "tools" || !this.search.value;
    for (const button of this.sheet.body.querySelectorAll<HTMLElement>("[data-pane]")) {
      const chosen = button.dataset.pane === this.pane;
      button.classList.toggle("chosen", chosen);
      button.setAttribute("aria-pressed", String(chosen));
    }
  }

  private range(range: Interval | null): void {
    this.selection = null;
    this.query = { ...this.query, range, anchor: null, offset: 0, tool: null };
    this.scroll = 0;
    this.load();
  }

  private draw(how: "right" | "left" | "quiet" | null, reset = false): void {
    const { report, words, say } = this;
    if (!report) return;
    const page = this.sheet.body.querySelector<HTMLElement>(".cu-page")!;
    const active = document.activeElement as HTMLElement | null;
    const control = active && page.contains(active) ? ["order", "tool", "offset", "useCall"].find(k => active.dataset[k] !== undefined) : null;
    const old = page.querySelector<HTMLElement>(".cu-calls");
    const top = reset ? 0 : old?.scrollTop ?? this.scroll;
    const scrollY = reset ? 0 : page.scrollTop;
    const x = page.querySelector(".cu-groups")?.scrollLeft ?? 0;
    const focused = active && page.contains(active) ? active.matches(".cu-plot") ? ".cu-plot"
      : active.dataset.grip ? `[data-grip="${active.dataset.grip}"]` : null : null;
    const [first, end] = report.range;
    const count = end - first;
    const live = this.live();
    // The live subscription can lead the durable timeline. Don't add the
    // live tail to a report: they overlap and may have different identities.
    const last = live.latest.at(-1);
    const behind = !this.limited && !report.previous_copy && last && report.latest_at !== undefined &&
      (report.latest_at === null || last.at > report.latest_at + 1500);
    const label = this.limited ? say("仅已加载部分","Loaded records only") : this.query.range && count ?
      `#${number(first+1)}–${number(end)}` : behind ? say("记录更新中", "Updating history") : say("整段对话","Full conversation");
    const span = report.at ? words.span(report.at[1] - report.at[0]) : "";
    const length = !count ? "" : report.aggregate ?
      say(`${number(count)} 条用量记录，含 ${report.aggregate} 条合并统计`, `${number(count)} readings incl. ${report.aggregate} combined totals`) :
      words.requests(count,span);
    const back = this.query.range ? `<button type="button" class="text-button cu-all" data-all>${glyph("back", 15)}${say("查看全部", "Reset range")}</button>` : "";
    const source = say("按本段对话的宿主记录统计，不含其他会话和后台任务。未逐次上报时使用合并用量。", "Based on this conversation’s host reports, excluding other conversations and background tasks. Combined totals are used when individual figures are unavailable.");
    const refresh = say("最近的请求尚未计入，点此刷新", "Recent requests not yet counted. Refresh");
    const heading = behind ? `<button type="button" class="cu-sync" data-retry title="${refresh}" aria-label="${refresh}"><b>${label}</b>${glyph("reread",15)}</button>`
      : `<b title="${escape(source)}">${label}</b>`;
    const scope = `<div class="cu-scope">${heading}<span>${escape(length)}</span>
      ${report.compactions ? `<span class="cu-compressed"><i></i>${report.compactions} ${escape(words.compactions(report.compactions))}</span>` : ""}
      ${back}</div>`;
    const total = this.sheet.body.querySelector<HTMLElement>('[data-pane="tools"] span')!;
    total.textContent = report.tools ? " " + number(report.tools) : "";
    if (!reset && this.chart && !this.chart.selecting) this.selection = this.chart.selected;
    this.chart?.destroy();
    this.chart = null;
    if (this.pane === "overview") {
      page.innerHTML = current(live, report, words, say) + scope +
        (count ? graph(report, say) + ledger(report, words, say) : `<p class="cu-empty">${escape(words.none)}</p>`) +
        account(live.usage, words, say);
      const chart = page.querySelector<HTMLElement>(".cu-chart");
      if (chart) this.chart = new UsageChart(chart, report, say, range => this.range(range), this.selection);
    } else {
      page.innerHTML = scope + tools(report, this.query, say);
      page.querySelector(".cu-calls")!.scrollTop = top;
      page.querySelector(".cu-groups")!.scrollLeft = x;
    }
    const notes = [
      report.previous_copy && say("显示上次同步的完整副本。", "Showing the last complete copy."),
      report.missing > 0 && say(`有 ${number(report.missing)} 条记录无法解析，未计入。`, `${number(report.missing)} unreadable records excluded.`),
    ].filter(Boolean);
    if (notes.length) this.notice(notes.join(" "));
    page.scrollTop = scrollY;
    if (focused) page.querySelector<HTMLElement>(focused)?.focus({preventScroll:true});
    if (control) Array.from(page.querySelectorAll<HTMLButtonElement>("button")).find(b => b.dataset[control] === active!.dataset[control])?.focus({preventScroll:true});
    if (how) arrive(page,how);
  }

  private click(event: MouseEvent): void {
    const button = (event.target as Element).closest<HTMLButtonElement>("button");
    if (!button) return;
    const d = button.dataset;
    if ("filter" in d) return this.showFilter();
    if ("clearFilter" in d) return this.clearFilter();
    if (d.pane && d.pane !== this.pane) {
      if (this.chart) this.selection = this.chart.selected;
      this.pane = d.pane as Pane;
      this.selectTab();
      this.draw(this.pane === "tools" ? "right" : "left", true);
    } else if ("retry" in d) this.load();
    else if ("all" in d) this.range(null);
    else if (d.order || d.tool !== undefined || d.offset !== undefined) {
      let relative = null;
      if (d.offset !== undefined && this.report) {
        const next = Number(d.offset) > this.report.offset;
        relative = anchor(next ? this.report.calls.at(-1) : this.report.calls[0], this.query.order, next ? "after" : "before");
      }
      this.query = { ...this.query, offset: Number(d.offset ?? 0), anchor: relative ?? null,
        order: (d.order ?? this.query.order) as ToolOrder, tool: d.tool !== undefined ? d.tool || null : this.query.tool };
      this.load(true);
    } else if (d.useCall !== undefined) {
      if (this.busy || this.jumping) return;
      const row = this.report?.calls[Number(d.useCall)];
      if (!row) return;
      this.scroll = this.sheet.body.querySelector(".cu-calls")?.scrollTop ?? 0;
      const epoch = this.epoch;
      this.jumping = true;
      const current = () => this.epoch === epoch && this.open && this.pane === "tools" && this.owner === this.conversation.searchIdentity;
      void this.openCall(row, current).then((opened) => {
        if (this.epoch !== epoch) return;
        this.jumping = false;
        this.schedule();
        if (!current()) return;
        if (opened) this.close();
        else this.notice(this.say("没有找到这次调用，请重新读取。", "Call not found. Refresh the report."), true);
      });
    }
  }
}
