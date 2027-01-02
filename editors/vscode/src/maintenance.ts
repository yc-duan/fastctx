import * as vscode from "vscode";
import { execFile, spawn } from "node:child_process";
import { promisify, isDeepStrictEqual } from "node:util";
import { createHash } from "node:crypto";
import { createInterface } from "node:readline";
import * as os from "node:os";
import { label } from "./surface";
import type { Runtime } from "./native";
import type { Programs } from "./platform";

type Step = { id: string; kind: string; what: string; where?: string };
type Plan = { everything: boolean; steps: Step[]; keeps: Step[]; hub?: { name: string } };
type Progress = { step: string; result: string } | { left: unknown[] };
const options = { cwd: os.homedir(), shell: false, windowsHide: true } as const;
const execute = promisify(execFile);

// VS Code is not a Fastctx package. Never pass its PID, executable,
// extension directory or application data as an uninstall target.
function args(action: string, everything: boolean): string[] {
  if (typeof everything !== "boolean") throw new Error("Invalid uninstall mode.");
  return ["uninstall", action, "--json", "--graphical", ...(everything ? ["--everything"] : [])];
}

async function preview(kernel: string, everything: boolean) {
  const { stdout } = await execute(kernel, args("plan", everything), { ...options, maxBuffer: 16 << 20, encoding: "utf8" });
  const raw = stdout.trim();
  const plan: Plan = JSON.parse(raw);
  if (plan.everything !== everything || !Array.isArray(plan.steps) || !Array.isArray(plan.keeps))
    throw new Error("Invalid uninstall preview.");
  // The CLI prints the exact serialized Plan used by Plan::fingerprint.
  return { plan, digest: createHash("sha256").update(raw).digest("hex") };
}

async function remove(kernel: string, plan: Plan, digest: string, post: (event: Progress) => void) {
  const child = spawn(kernel, [...args("run", plan.everything), "--reviewed", digest], {
    ...options, stdio: ["ignore", "pipe", "pipe"],
  });
  const remaining = new Set(plan.steps.filter(step => step.kind !== "logout").map(step => step.id));
  let diagnostic = "";
  let invalid = false;
  let finished = false;
  child.stderr.setEncoding("utf8").on("data", (text: string) => { diagnostic = (diagnostic + text).slice(-2000); });
  const lines = createInterface({ input: child.stdout, crlfDelay: Infinity });
  lines.on("line", line => {
    try {
      const event: Progress = JSON.parse(line);
      if ("left" in event && Array.isArray(event.left)) finished = true;
      else if ("step" in event) {
        if (event.result === "done") remaining.delete(event.step);
      } else throw new Error("Unexpected uninstall event.");
      post(event);
    } catch { invalid = true; }
  });
  const code = await new Promise<number | null>((resolve, reject) => {
    child.once("error", reject);
    child.once("close", resolve);
  });
  const ready = !invalid && finished && !remaining.size;
  const error = !invalid && finished && code === 0 && ready ? null : diagnostic.trim() ||
    label("未能确认全部本机步骤，请重新检查卸载清单。", "Not all local steps were confirmed. Review the removal list again.");
  return { ready, error };
}

async function consent(plan: Plan) {
  const erase = plan.everything;
  const apply = erase ? label("彻底移除", "Remove everything") : label("保留数据并卸载", "Uninstall and keep data");
  const what = erase
    ? label("要移除本机 Fastctx 和本机数据吗？", "Remove Fastctx and its local data?")
    : label("要卸载本机 Fastctx 并保留数据吗？", "Uninstall Fastctx but keep its data?");
  let detail = label(
    "会停止本机节点、智能体和作业，影响所有窗口和其他使用此节点的设备。不会卸载 VS Code 或自动移除扩展。",
    "This stops the local node, agents and jobs used by every window and other devices. VS Code and this extension stay installed.",
  );
  if (erase && plan.hub) {
    detail += "\n" + label("还将删除本机托管的网络：", "This also deletes the network hosted here: ") + plan.hub.name;
    const typed = await vscode.window.showInputBox({
      title: what, prompt: label("输入要删除的网络名：", "Type the network name to delete: ") + plan.hub.name,
      ignoreFocusOut: true,
    });
    if (typed !== plan.hub.name) return false;
  }
  return await vscode.window.showWarningMessage(what, { modal: true, detail }, apply) === apply;
}

export class Maintenance {
  private busy = false;
  private complete?: boolean;
  private shown?: Plan;

  constructor(private readonly runtime: Runtime) {}

  async plan(kernel: string, all: boolean) {
    const { plan } = await preview(kernel, all);
    this.shown = plan;
    return plan;
  }

  async run(programs: Programs, reviewed: unknown, post: (value: Progress) => void, current: () => boolean) {
    if (this.busy) throw new Error("Another uninstall is in progress.");
    this.busy = true;
    try {
      if (!this.shown || !isDeepStrictEqual(reviewed, this.shown)) throw new Error("the removal list changed");
      const { plan, digest } = await preview(programs.kernel, this.shown.everything);
      if (!isDeepStrictEqual(reviewed, plan)) throw new Error("the removal list changed");
      if (!current() || !await consent(plan) || !current() || !vscode.workspace.isTrusted)
        throw new Error(label("已取消。", "Cancelled."));
      delete this.complete;
      await this.runtime.pause(plan.everything);
      const result = await remove(programs.kernel, plan, digest, post);
      if (result.ready) {
        this.complete = plan.everything;
        this.runtime.removalFinished();
      }
      return result;
    } finally {
      this.busy = false;
    }
  }

  async finish(everything: boolean) {
    if (this.complete === undefined || everything !== this.complete) throw new Error("Local removal is not complete.");
    await vscode.commands.executeCommand("workbench.extensions.search", "@id:Fastctx.fastctx");
  }

  /** After an interrupted removal the normal node may not start. The
   * operator can review the list again without reactivating it first. */
  async recover(programs: Programs, everything: boolean) {
    if (this.busy || !this.runtime.paused) return;
    const restore = label("重新启用", "Re-enable");
    const retry = label("重新查看卸载清单", "Review removal again");
    const decision = await vscode.window.showWarningMessage(
      label("本机 Fastctx 已暂停", "Local Fastctx is paused"),
      { modal: true, detail: this.runtime.mustFinish
        ? label("上次彻底移除尚未结束，请先查看清单。", "A complete removal was interrupted. Review the pending removal first.")
        : label(
          "重新启用会使用扩展内核，恢复保留的登录和智能体接入，并在需要安装时添加终端命令。不会恢复已删除的数据，或自动安装开机服务。",
          "Re-enable using the bundled kernel and restore retained integrations. A fresh install adds the terminal command. Deleted data will not return and the startup service is not installed automatically.",
        ) }, ...(this.runtime.mustFinish ? [retry] : [restore, retry]),
    );
    if (decision === restore) {
      if (this.busy || !vscode.workspace.isTrusted) return;
      this.busy = true;
      try {
        await execute(programs.bridge, ["--restore"], { ...options, maxBuffer: 1 << 20 });
        await this.runtime.resume();
      } finally { this.busy = false; }
    } else if (decision === retry) {
      const plan = await this.plan(programs.kernel, everything);
      const describe = (rows: Step[]) => rows.map(item => item.what + (item.where ? "\n  " + item.where : "")).join("\n");
      const document = await vscode.workspace.openTextDocument({
        content: [label("移除", "Remove"), describe(plan.steps), label("保留", "Keep"), describe(plan.keeps)].join("\n\n"),
        language: "plaintext",
      });
      await vscode.window.showTextDocument(document, { preview: true });
      const run = label("按清单继续", "Continue with this list");
      if (await vscode.window.showInformationMessage(label("请核对卸载清单。", "Review the removal list."), run) !== run) return;
      const result = await this.run(programs, plan, () => {}, () => this.runtime.paused);
      if (!result.ready || result.error) throw new Error(result.error ?? "Removal incomplete.");
      await this.finish(everything);
    }
  }
}
