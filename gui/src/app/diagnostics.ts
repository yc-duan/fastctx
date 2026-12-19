import { invoke } from "@tauri-apps/api/core";
import { TextLines, linesOf } from "../files/text-lines";
import { t } from "../labels";
import { MemoryLines } from "../longview";
import { readingTimes } from "../measurements";
import { inShell } from "../world/bridge";
import { exportText } from "../world/files";
import { Sheet } from "./confirm";
import "./diagnostics.css";

type Snapshot = {
  format: number;
  version: string;
  platform: string;
  node?: {
    status: string;
    readings?: { status: string };
    checks?: { status: string };
  };
  device?: { online: number; connecting: number; stopped: number };
};

const name = "fastctx-report.json";

export function diagnosticsRow(): string {
  return `<dl class="facts">
    <dt>${t("诊断报告", "Diagnostics")}</dt>
    <dd>${t("本机状态和操作耗时", "Device status and response times")}</dd>
    <dd class="sd-act"><button class="text-button" type="button" data-report>${t("查看", "Review")}</button></dd>
  </dl>`;
}

function summary(report: Snapshot): string {
  if (report.device) {
    const { online, connecting, stopped } = report.device;
    const total = online + connecting + stopped;
    return total
      ? t(`已连接 ${online} / ${total} 个网络`, `Connected to ${online} of ${total} networks`)
      : t("未登录网络", "No networks signed in");
  }
  const service = report.node;
  switch (service?.status) {
    case "connected":
      return service.checks?.status === "ok" && service.readings?.status === "ok"
        ? t("已读取本机服务", "Local service reached")
        : t("仅读到部分服务数据", "Partial service data");
    case "offline": return t("本机服务未运行", "Local service offline");
    case "timeout": return t("本机服务未响应", "Local service timed out");
    case "incompatible": return t("本机服务版本不兼容", "Incompatible service version");
    case "refused": return t("本机服务拒绝读取", "Local service declined the read");
    default: return t("无法连接本机服务", "Local service unavailable");
  }
}

/** The visible, copyable and saved report all come from one snapshot. */
export class Diagnostics {
  private readonly sheet = new Sheet("diagnostic-report", true);
  private readonly preview = import.meta.env.DEV && !inShell();
  private lines?: TextLines;
  private text = "";
  private serial = 0;

  constructor() {
    const sheet = this.sheet;
    sheet.body.innerHTML = `${sheet.head(t("诊断报告","Diagnostic report"),t("关闭","Close"))}
      <p class="dr-about">${t("不含账号、路径、日志和对话。报告留在本机，由你决定是否分享。",
        "No accounts, paths, logs or conversations. This report stays on your device until you share it.")}</p>
      <div class="dr-top"><span role="status"></span><button type="button" class="text-button" data-refresh>${t("刷新","Refresh")}</button></div>
      <div class="dr-body"></div>
      <div class="dr-status" role="status"></div>
      <footer class="sheet-foot">
        <button type="button" class="text-button" data-copy-report>${t("复制","Copy")}</button>
        <button type="button" class="sheet-go" data-save>${t("保存 JSON","Save JSON")}</button>
      </footer>`;
    sheet.body.querySelector("[data-refresh]")!.addEventListener("click", () => void this.collect());
    sheet.body.querySelector("[data-copy-report]")!.addEventListener("click", () => void this.share(false));
    sheet.body.querySelector("[data-save]")!.addEventListener("click", () => void this.share(true));
    sheet.dialog.addEventListener("close", () => {
      this.serial++;
      this.text = "";
      this.lines?.destroy();
      sheet.body.querySelector(".dr-body")!.replaceChildren();
    });
  }

  open(): void {
    this.sheet.show();
    void this.collect();
  }

  close(): void {
    this.sheet.close();
  }

  private say(message: string, failed = false): void {
    const status = this.sheet.body.querySelector<HTMLElement>(".dr-status")!;
    status.classList.toggle("wrong", failed);
    status.textContent = message;
  }

  private controls(waiting: boolean): void {
    for (const button of this.sheet.body.querySelectorAll<HTMLButtonElement>("button:not(.sheet-close)")) {
      button.disabled = waiting || (!this.text && !button.hasAttribute("data-refresh")) ||
        (this.preview && button.hasAttribute("data-save"));
    }
  }

  private async collect(): Promise<void> {
    const current = ++this.serial;
    const label = this.sheet.body.querySelector(".dr-top span")!;
    this.controls(true);
    label.textContent = t("正在读取本机状态…", "Reading local status…");
    this.say("");
    try {
      const report: Snapshot = this.preview
        ? {format: 1, version:"preview", platform:"browser"}
        : await invoke<Snapshot>("diagnostic_report");
      if (this.serial !== current) return;
      const timings = readingTimes();
      this.text = JSON.stringify({...report,window_timings_ms:timings}, null, 2) + "\n";
      const first = timings.first_visible_row?.last;
      label.textContent = [
        this.preview ? t("浏览器预览", "Browser preview") : summary(report),
        first === undefined ? "" : t(`上次打开对话 ${first} ms`, `Last conversation opened in ${first} ms`),
      ].filter(Boolean).join("　");
      this.lines?.destroy();
      this.lines = new TextLines(new MemoryLines(linesOf(this.text)), {
        held:true, label:name, path:name,
        reading:t("正在显示…","Loading…"), failed:t("显示失败","Cannot display the report"),
      });
      this.sheet.body.querySelector(".dr-body")!.replaceChildren(this.lines.element);
      if (this.preview) this.say(t("仅显示当前窗口的实测耗时。", "Only this window’s measured timings are shown."));
    } catch {
      if (this.serial !== current) return;
      label.textContent = t("读取失败","Could not read status");
      this.say(this.text ? t("仍显示上一份报告。", "The previous report is still shown.") : t("请刷新重试。","Refresh to try again."), true);
    } finally {
      if (this.serial === current) this.controls(false);
    }
  }

  private async share(save: boolean): Promise<void> {
    const data = this.text;
    if (!data || this.sheet.busy) return;
    this.sheet.busy = true;
    this.controls(true);
    this.say("");
    try {
      if (!save) {
        await navigator.clipboard.writeText(data);
        this.say(t("已复制到剪贴板。","Copied to the clipboard."));
        return;
      }
      async function* contents() { yield data; }
      const result = await exportText(contents(), name);
      if (result.kind === "failed") this.say(result.reason, true);
      else if (result.kind === "saved") this.say(t("报告已保存。","Report saved."));
    } catch {
      this.say(save ? t("保存失败，仍可重试。", "Could not save. Try again.") :
        t("无法访问剪贴板，请手动复制或保存。","Clipboard unavailable. Select the text or save the file."), true);
    } finally {
      this.sheet.busy = false;
      this.controls(false);
    }
  }
}
