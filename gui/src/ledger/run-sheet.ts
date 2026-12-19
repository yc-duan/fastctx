import { ChoiceField, choiceField } from "../app/choice-field";
import { Sheet } from "../app/confirm";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { machine } from "../film/picture";
import type { RunCheck } from "../world/run-check";
import { type Machine, machines } from "./data";
import { t } from "../labels";
import { line } from "./tool-art";
import "./run-sheet.css";

export type Check = (target: string) => Promise<RunCheck>;

function failure(result: RunCheck): string {
  switch (result.stage) {
    case "node": return t("无法连接本机服务", "Could not reach the local service");
    case "start": return t("无法启动 MCP 服务", "Could not start the MCP server");
    case "initialize": return t("MCP 初始化失败", "MCP initialization failed");
    case "tools": return t("未能取得 run 工具", "The run tool is unavailable");
    default: return t("未收到目标机器的确认", "No confirmation from the target");
  }
}

export class RunSheet {
  private readonly sheet = new Sheet("at-check");
  private source: Machine | null = null;
  private target: Machine | null = null;
  private test: Check | null = null;
  private example = false;
  private current = 0;
  private running = false;
  private result: RunCheck | null = null;

  constructor() {
    this.sheet.dialog.addEventListener("close", () => this.current++);
    this.sheet.body.addEventListener("click", (event) => {
      const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
      if (button?.hasAttribute("data-execute")) void this.execute();
      if (button?.hasAttribute("data-clip")) void this.copy(button);
    });
  }

  open(selected: Machine, check: Check | null, example: boolean) {
    this.current++;
    this.test = check;
    this.example = example;
    this.source = (check && machines.find((m) => m.here)) || selected;
    this.target = selected;
    this.running = false;
    this.result = null;
    this.render();
    this.sheet.show();
  }

  close(): void {
    this.current++;
    this.sheet.close();
  }

  private async execute(): Promise<void> {
    if (this.running || !this.target || !this.test) return;
    const ticket = ++this.current;
    this.running = true;
    this.result = null;
    this.render();
    const target = this.target.id;
    try {
      const report = await this.test(target);
      if (this.current === ticket) this.result = report;
    } catch (error) {
      if (this.current === ticket) this.result = {
        stage: "node", target, from: null, server: null, elapsed_ms: 0, problem: String(error),
      };
    } finally {
      if (this.current === ticket) {
        this.running = false;
        this.render();
        this.sheet.body.querySelector<HTMLButtonElement>("[data-execute]")?.focus({ preventScroll: true });
      }
    }
  }

  private async copy(button: HTMLButtonElement) {
    try {
      await navigator.clipboard.writeText(button.dataset.clip!);
      button.innerHTML = glyph("check", 16) + t("已复制", "Copied");
    } catch {
      const code = button.parentElement?.querySelector("code");
      if (code) getSelection()?.selectAllChildren(code);
      button.textContent = t("请手动复制", "Copy manually");
    }
  }

  private render(): void {
    const { sheet, source, target, test, result, running } = this;
    if (!source || !target) return;
    const verified = result && result.stage === "verified" && !result.problem;
    const title = t("检查 run", "Check run");
    const sample = this.example && test ? t("演示环境中不会执行命令", "Preview only. No command will run.") : "";
    const platform = test ? t("从此电脑", "From this computer") : t("在此电脑的终端", "In a terminal on");
    const note = test
      ? t("启动 Fastctx 的 MCP 服务，通过 run 打印目标机器名。检查会记入活动，不调用模型。", "Start the Fastctx MCP server and use run to print the target computer’s name. This appears in Activity and uses no model.")
      : t("这台设备只用于查看和操作。在所选电脑的终端运行下面的命令，也可以把它复制到另一台装有 Fastctx 的电脑上。", "Run this command in a terminal on the selected computer or copy it to another computer with Fastctx installed.");
    const command = `fastctx doctor run ${target.id}`;
    const status = running
      ? t("正在检查 MCP 和命令执行…", "Checking MCP and command execution…")
      : verified
        ? t(`${escape(result.target ?? target.id)} 已确认执行`, `${escape(result.target ?? target.id)} confirmed execution`)
        : result ? failure(result) : "";
    const detail = result
      ? verified
        ? `Fastctx ${escape(result.server ?? "")} (${result.elapsed_ms.toLocaleString()} ms)`
        : escape(result.problem ?? "")
      : "";
    sheet.body.innerHTML = `${sheet.head(title, t("关闭","Close"))}
      <div class="at-path ${running ? "checking" : ""}${verified ? " verified" : ""}">
        <div>${machine(source.kind)}<small>${platform}</small><strong title="${escape(source.id)}">${escape(source.id)}</strong></div>
        ${line}
        <div>${machine(target.kind)}<small>${t("执行位置","Run on")}</small>
          ${choiceField("location", t("执行位置", "Run on"))}
        </div>
      </div>
      <div class="at-instructions">
        <p>${note}</p>
        <div class="at-command"><code dir="ltr">${escape(command)}</code><button type="button" data-clip="${escape(command)}">${glyph("copy", 16)}${t("复制","Copy")}</button></div>
        <div role="status" class="at-result${result && !verified ? " issue" : ""}">${status ? `<strong>${verified ? glyph("check", 18) : ""}${status}</strong>` : ""}${detail ? `<span>${detail}</span>` : ""}</div>
      </div>
      <footer class="at-check-foot">
        <span>${sample || t("在智能体中新开会话后即可试用 run。", "Start a new session in your agent to try run.")}</span>
        ${test ? `<button type="button" class="sheet-go" data-execute ${running ? "disabled" : ""}>${running ? t("检查中","Checking") : result ? t("再次检查","Check again") : t("开始检查","Run check")}</button>` : ""}
      </footer>`;
    const position = new ChoiceField(sheet.body, "location", (value) => {
      if (this.running) return;
      this.target = machines.find((m) => m.id === value && !m.owner) ?? this.target;
      this.result = null;
      this.render();
      sheet.body.querySelector<HTMLButtonElement>(".choice-field")?.focus({ preventScroll: true });
    });
    position.set(machines.filter((m) => !m.owner).map((m) => ({
      value: m.id, label: m.online ? m.id : m.id + t("（离线）", " (offline)"),
    })), target.id, !running);
  }
}
