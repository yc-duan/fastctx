// The same local job selector is used to preview and export. No command
// or output is fetched before the user opens this computer's archive.
import { invoke } from "@tauri-apps/api/core";
import { escape } from "../conversation/prose";
import { Terminal, type Transcript } from "../terminal/dialog";
import { t } from "../labels";
import { inShell } from "../world/bridge";
import { Sheet } from "./confirm";
import "./retained-jobs.css";

interface Job {
  selector: string;
  id: string;
  started_at: string;
  status: { kind: "exited"; code: number } | { kind: "running" | "killed" | "interrupted" | "unknown" };
  command: string;
  cwd: string;
  incomplete: boolean;
}
interface Inventory { total: number; jobs: Job[]; problems: number }
interface Preview { text: string; partial: boolean; more: boolean; lossy: boolean }

function standing(job: Job) {
  switch (job.status.kind) {
    case "running": return t("运行中", "Running");
    case "killed": return t("已停止", "Stopped");
    case "interrupted": return t("中断", "Interrupted");
    case "exited": return t(`退出码 ${job.status.code}`, `Exit ${job.status.code}`);
    case "unknown": return t("状态未知", "Unknown");
  }
}

export class RetainedJobs {
  private readonly sheet = new Sheet("retained-jobs", true);
  private readonly demo = import.meta.env.DEV && !inShell();
  private readonly body = this.sheet.body;
  private readonly message: HTMLElement;
  private readonly list: HTMLElement;
  private offset = 0;
  private listing: string | null = null;
  private generation = 0;
  private terminal: Terminal | null = null;

  constructor(row: HTMLElement) {
    const title = t("旧版作业", "0.x jobs");
    this.body.innerHTML = `${this.sheet.head(title, t("关闭", "Close"))}
      <div class="old-jobs-index scroller"></div>
      <div class="old-jobs-status" role="status"></div>
      <footer class="sheet-foot">
        <button type="button" class="text-button" data-older>${t("上一页", "Previous")}</button>
        <button type="button" class="text-button" data-newer>${t("下一页", "Next")}</button>
        <button type="button" class="text-button" data-read>${t("刷新", "Refresh")}</button>
      </footer>`;
    this.list = this.body.querySelector(".old-jobs-index")!;
    this.message = this.body.querySelector(".old-jobs-status")!;
    this.body.querySelector("[data-read]")!.addEventListener("click", () => void this.page(this.offset, true));
    this.sheet.dialog.addEventListener("close", () => this.clear());
    const show = () => {
      row.innerHTML = `<dt>${title}</dt><dd>${t("从这台电脑的 0.x 版本保留", "Retained from 0.x on this computer")}</dd>
        <dd class="sd-act"><button type="button" class="text-button" data-old-jobs>${t("查看", "Review")}</button></dd>`;
      row.hidden = false;
      row.querySelector("button")!.onclick = () => {
        this.sheet.show();
        void this.page(0);
      };
    };
    if (this.demo) {
      if (new URLSearchParams(location.search).has("legacy")) show();
    } else {
      invoke<Inventory>("retained_jobs", { offset: null }).then((found) => {
        if (found.total) show();
      }, show);
    }
  }

  close() {
    this.generation++;
    this.terminal?.dismiss();
    this.sheet.dismiss();
  }

  private release(listing: string | null) {
    if (!this.demo && listing) void invoke("retained_jobs_close", { listing }).catch(() => {});
  }

  private clear() {
    this.generation++;
    this.release(this.listing);
    this.listing = null;
    this.list.replaceChildren();
    this.terminal?.dismiss();
  }

  private async page(offset: number, refresh = false): Promise<void> {
    const gen = ++this.generation;
    if (refresh) this.release(this.listing);
    if (!this.listing || refresh) this.listing = crypto.randomUUID();
    const listing = this.listing;
    const reload = this.body.querySelector<HTMLButtonElement>("[data-read]")!;
    reload.disabled = true;
    this.list.inert = true;
    this.message.textContent = t("正在读取旧版记录…", "Reading retained jobs…");
    const earlier = this.body.querySelector<HTMLButtonElement>("[data-older]")!;
    const later = this.body.querySelector<HTMLButtonElement>("[data-newer]")!;
    earlier.disabled = later.disabled = true;
    try {
      const found = this.demo ? example : await invoke<Inventory>("retained_jobs", { offset, listing });
      if (gen !== this.generation) {
        if (listing !== this.listing) this.release(listing);
        return;
      }
      if (offset > 0 && offset >= found.total) return this.page(0);
      this.offset = offset;
      const rows = found.jobs.map((job) => {
        const button = document.createElement("button");
        button.type = "button";
        button.setAttribute("aria-haspopup", "dialog");
        button.innerHTML = `<span>${escape(job.id)}　${escape(standing(job))}${job.incomplete ? t("（部分输出）", " (partial)") : ""}</span>
          <small>${escape(job.started_at)}</small><code>${escape(job.command)}</code>`;
        button.onclick = () => {
          this.list.querySelector("[aria-current]")?.removeAttribute("aria-current");
          button.setAttribute("aria-current", "true");
          this.read(job);
        };
        return button;
      });
      this.list.replaceChildren(...rows);
      this.list.scrollTop = 0;
      earlier.disabled = offset === 0;
      later.disabled = offset + rows.length >= found.total;
      earlier.onclick = () => void this.page(Math.max(0, offset - 32));
      later.onclick = () => void this.page(offset + rows.length);
      const which = rows.length ? `${offset + 1}–${offset + rows.length} / ${found.total}` : t("没有旧版作业", "No retained jobs");
      const issues = found.problems ? t(`，${found.problems} 项无法读取`, `, ${found.problems} unreadable`) : "";
      this.message.textContent = which + issues;
    } catch (error) {
      if (gen === this.generation) this.message.textContent = String(error);
    } finally {
      if (gen === this.generation) {
        reload.disabled = false;
        this.list.inert = false;
      }
    }
  }

  private read(job: Job): void {
    const frame: Transcript = {
      job: job.id, command: job.command, cwd: job.cwd, machine: t("本机", "This computer"),
      status: standing(job), failed: job.status.kind === "exited" && job.status.code !== 0,
    };
    const read = async () => {
      const gen = ++this.generation;
      terminal.update({ ...frame, note: t("正在读取留存输出…", "Loading retained output…") });
      try {
        const output = this.demo ? { text: "notes.md\nreadme.txt\n", more: false, lossy: false, partial: false } :
          await invoke<Preview>("retained_output", { selector: job.selector });
        if (!terminal.open || gen !== this.generation) return;
        const note = [
          output.more ? t("仅显示开头", "Showing the beginning") : "",
          output.lossy ? t("部分字节不能显示为文字", "Some bytes are not text") : "",
          output.partial || job.incomplete ? t("只保留了部分输出", "Partial output") : "",
          this.demo ? t("示例预览", "Example only") : t("另存时保留原始字节", "Saves original bytes"),
        ].filter(Boolean).join(t("，", ". "));
        terminal.update({ ...frame, lines: output.text ? output.text.replace(/\r?\n$/, "").split(/\r?\n/) : [], note });
      } catch (error) {
        if (terminal.open && gen === this.generation) terminal.update({ ...frame, note: String(error) });
      }
    };
    const save = async () => {
      const partial = await invoke<boolean | null>("export_retained_output", { selector: job.selector });
      if (partial === null) return null;
      return partial ? t("已保存留存部分", "Saved available bytes") : t("输出已保存", "Output saved");
    };
    const terminal: Terminal = this.terminal = new Terminal(frame, {
      refresh: () => void read(),
      ...(!this.demo ? { save } : {}),
      closed: () => { if (this.terminal === terminal) this.terminal = null; },
    });
    void read();
  }
}

const example: Inventory = { total: 1, problems: 0, jobs: [{
  selector: "sample", id: "j-012345", started_at: "2026-04-02 10:01", command: "ls -1", cwd: "~/notes",
  status: { kind: "exited", code: 0 }, incomplete: false,
}] };
