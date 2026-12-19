import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import type { Sheet } from "../app/confirm";
import { usage } from "./usage";
import type { Space } from "../world/data";
import { clearHistory, cacheLimits } from "./cleanup";
import type { Context, Options, Panel } from "./context";
import { retention } from "./retention";
import { temporary } from "./scratch";
import { busy, problem, render, sayError, type Words } from "./shared";
import { recordings } from "./recordings";

function partial(space: Space, t: Words): string {
  const errors = [space.unread?.first, ...(space.local?.issues ?? [])].filter(Boolean);
  if (!space.unread?.entries && !errors.length) return "";
  const note = space.unread?.entries
    ? t(`${space.unread.entries} 项未计入，用量可能偏低`, `${space.unread.entries} items excluded. The total may be low.`)
    : t("部分记录未计入", "Some records could not be included");
  return `<details class="stg-errors"><summary>${glyph("warning", 15)}${note}</summary><p>${escape(errors.join("\n"))}</p></details>`;
}

export class SpacePanel implements Panel {
  readonly element = document.createElement("section");
  private space: Space | null = null;
  private sheet?: Sheet;
  private closed = false;
  private serial = 0;
  private saving = false;
  constructor(
    private readonly options: Options,
    private ctx: Context | null,
    private readonly t: Words,
    private readonly report: (s: string, bad?: boolean) => void
  ) {
    this.element.className = "stg-space scroller";
    this.element.innerHTML = busy(t);
    this.element.addEventListener("click", (e) => {
      const target = (e.target as Element).closest<HTMLElement>("[data-stg]");
      if (target) this.click(target);
    });
    this.element.addEventListener("change", (event) => {
      const input = event.target;
      if (!(input instanceof HTMLInputElement) || !this.space || this.closed) return;
      const guest = input.name === "guest";
      const days = Number(input.value);
      const current = guest ? this.space.local?.guest_days : this.space.output_days;
      const old = this.element.querySelector<HTMLInputElement>(`input[name="${input.name}"][value="${current}"]`);
      if (old) old.checked = true;
      if (current !== days) this.setDays(guest, this.space, days);
    });
    void this.measure();
  }
  leave(): void {
    this.closed = true;
    this.sheet?.close();
  }
  private async measure() {
    const ticket = ++this.serial;
    this.element.setAttribute("aria-busy", "true");
    try {
      const result = await this.options.ask({ do: "list", kept: false });
      if (this.closed || ticket !== this.serial) return;
      if (result.data !== "listed") throw new Error("could not measure disk usage");
      this.space = result;
      this.changed();
    } catch (error) {
      if (this.closed || ticket !== this.serial) return;
      this.element.innerHTML = problem(error, this.t);
    } finally {
      if (ticket === this.serial) this.element.removeAttribute("aria-busy");
    }
  }
  account(ctx: Context | null): void {
    this.ctx = ctx;
    this.changed();
  }

  refresh(): void {
    void this.measure();
  }

  changed(): void {
    const { space, t, ctx } = this;
    if (!space) return;
    render(
      this.element,
      `<div class="stg-device-columns">${usage(space, t, ctx, this.options.desktop)}</div>
       ${partial(space, t)}`
    );
  }
  private readonly reread = () => {
    if (!this.closed) void this.measure();
  };
  private click(target: HTMLElement): void {
    const { options, ctx, t, space } = this;
    if (!space || this.closed) return;
    switch (target.dataset.stg) {
      case "originals":
        ctx?.show("files", ctx.view.devices.find((d) => d.here)?.id);
        break;
      case "cache":
        options.confirm.ask({
          title: t("清理浏览缓存", "Clear viewer cache"),
          what: t(
            "清理本机暂存的内容和预览。不会删除对话或原件，再次打开时可能需要联网。",
            "Clear local previews and cached content. Conversations and originals stay. Reopening them may require a connection."
          ),
          go: t("清理缓存", "Clear cache"),
          gentle: true,
          act: () => options.cache.clear(),
          done: () => {
            this.report(t("浏览缓存已清理", "Viewer cache cleared"));
            this.reread();
          },
        });
        break;
      case "copies":
        if (ctx) void clearHistory(ctx, null, this.reread);
        break;
      case "scratch":
        if (space.local)
          this.sheet = temporary(options, t, space.local.rooms, (note, bad) => {
            this.report(note, bad);
            this.reread();
          });
        break;
      case "limits":
        if (ctx) this.sheet = cacheLimits(ctx);
        break;
      case "retention":
        if (ctx) this.sheet = retention(ctx);
        break;
      case "recordings":
        this.sheet = recordings(space.conversations, t);
        break;
    }
  }
  private setDays(guest: boolean, space: Space, days: number): void {
    const { t, options } = this;
    const current = guest ? space.local?.guest_days : space.output_days;
    const title = guest ? t("跨机任务临时文件", "Remote working files") : t("完整命令输出", "Full command output");
    if (this.saving) return;
    const act = async () => {
      if (this.closed) throw new Error("the page was closed");
      if (this.saving) throw new Error("a change is already in progress");
      this.saving = true;
      const controls = this.element.querySelector<HTMLElement>(".stg-life");
      if (controls) controls.inert = true;
      try {
        const reply = await options.ask(guest ? { do: "guest_days", days } : { do: "output_days", days });
        if (reply.data !== (guest ? "guest_days" : "output_days")) throw new Error("the change was not confirmed");
      } finally {
        this.saving = false;
        if (controls) controls.inert = false;
      }
    };
    const done = () => {
      if (this.closed) return;
      if (this.space !== space) {
        this.reread();
        return;
      }
      if (guest && space.local) space.local.guest_days = days;
      else space.output_days = days;
      this.changed();
      this.report(t("保留期限已更新", "Retention updated"));
    };
    if (days && (!current || days < current)) {
      const what = guest
        ? t(
            `清理连续 ${days} 天未使用的跨机任务临时文件。已过期的文件也会清理，无法恢复。`,
            `Delete working files of remote tasks inactive for ${days} days. This includes files already past the limit and cannot be undone.`
          )
        : t(
            `清理 ${days} 天前的完整命令输出，包括已经过期的输出。对话中的内容会保留。`,
            `Clear full command output older than ${days} days, including existing output. Conversation text stays.`
          );
      options.confirm.ask({ title, what, go: t("缩短期限", "Apply limit"), act, done });
    } else void act().then(done, (err) => this.report(sayError(err, t), true));
  }
}
