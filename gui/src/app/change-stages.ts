// The same guide acts as a preview and then as a receipt. Only the
// node's observations can move a step from planned to running or done.
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { picture, thread } from "../film/picture";
import type { ChangePreview, ChangeStep, Step } from "../world/logins";
import type { AgentChangeTarget, AgentChangeWords } from "./agent-change";
import { previewPath } from "./change-diff";
import "./change-stages.css";

type Kind = Step["step"];
type Phase = Kind | "preview";
type State = "ahead" | "running" | "done" | "failed" | "unreported";

const program = picture("dc-stage-program", 92, 62, (r) => {
  r.block(4, 5, 69, 46, "raised", 6);
  r.line([39, 51], [39, 58], 2.8, "graphite");
  r.line([25, 58], [53, 58], 2.5, "graphite");
  r.scribble([16, 19], 43, "graphite");
  r.scribble([16, 30], 30, "ink");
  r.block(51, 24, 36, 29, "panel", 5);
  r.pen([[59, 33], [65, 38], [59, 44]], 2.7, "ink");
  r.line([68, 44], [78, 44], 2.6, "clay");
});
const command = picture("dc-stage-command", 92, 62, (r) => {
  r.block(8, 6, 76, 50, "raised", 7);
  r.blot([18, 14], 1.7, "graphite");
  r.blot([24, 14], 1.7, "graphite");
  r.pen([[20, 26], [27, 32], [20, 39]], 2.7, "ink");
  r.scribble([34, 32], 38, "ink");
  r.line([34, 44], [48, 44], 2.5, "clay");
});
const files = picture("dc-stage-files", 92, 62, (r) => {
  r.block(30, 2, 45, 50, "panel", 5);
  r.block(17, 9, 46, 50, "raised", 5);
  r.scribble([25, 20], 30, "graphite");
  r.block(23, 27, 34, 8, "clay", 3);
  r.scribble([25, 31], 28, "ink");
  r.scribble([25, 42], 22, "graphite");
  r.scribble([25, 50], 27, "graphite");
});
const check = picture("dc-stage-check", 92, 62, (r) => {
  r.block(9, 6, 64, 50, "raised", 6);
  r.scribble([18, 18], 39, "graphite");
  r.scribble([18, 28], 21, "ink");
  r.scribble([18, 41], 21, "graphite");
  r.block(42, 23, 28, 27, "panel", 13);
  r.ring([56, 36], 14, 2.3, "ink");
  r.line([67, 46], [80, 58], 5, "graphite");
  r.scribble([47, 36], 18, "clay");
});
const preview = picture("dc-stage-preview", 92, 62, (r) => {
  r.block(15, 7, 61, 48, "raised", 5);
  r.scribble([24, 18], 42, "ink");
  r.scribble([24, 30], 27, "graphite");
  r.scribble([24, 42], 37, "graphite");
  r.line([68, 18], [73, 12], 2, "clay");
});
const images: Record<Phase, string> = { preview, program, command, files, check };

function label(phase: Phase, into: boolean, english: boolean) {
  switch (phase) {
    case "preview": return english ? "Review" : "核对改动";
    case "program": return english ? "Program" : "准备程序";
    case "files": return english ? (into ? "Settings" : "Restore") : (into ? "写入配置" : "还原配置");
    case "command": return english ? "Commands" : "运行命令";
    case "check": return english ? "Host check" : "宿主核对";
  }
}

const shortLabel: Record<Phase, [string, string]> = {
  preview: ["预览", "Plan"],
  program: ["程序", "Setup"],
  command: ["命令", "Run"],
  files: ["配置", "Files"],
  check: ["核对", "Check"],
};

function group(phase: Phase, plan: Step[], records: ChangeStep[], ended: boolean): State {
  if (phase === "preview") return "done";
  const found = records.filter((row) => row.step.step === phase);
  if (found.some((s) => s.state.state === "failed")) return "failed";
  if (found.some((s) => s.state.state === "running")) return ended ? "unreported" : "running";
  if (found.length && found.length >= plan.filter((s) => s.step === phase).length) return "done";
  return ended ? "unreported" : "ahead";
}

export function displaySteps(host: HTMLElement, target: AgentChangeTarget, plan: Step[], records: ChangeStep[],
  preview: ChangePreview | null, phase: "asking" | "running" | "ended", words: AgentChangeWords) {
  const english = words.lines.english;
  const kinds = new Set<Phase>(plan.map((s) => s.step));
  for (const item of records) kinds.add(item.step.step);
  const order: Phase[] = ["preview", ...kinds];
  const removed = new Set(host.querySelectorAll<HTMLLIElement>("li"));
  order.forEach((step, index) => {
    const state = step === "preview" && !preview ? "ahead" : group(step, plan, records, phase === "ended");
    const name = label(step, target.into, english);
    const text = state === "failed" ? english ? "Failed" : "未通过"
      : state === "done" ? english ? "Done" : "已完成"
      : state === "running" ? english ? "In progress" : "正在进行"
      : state === "unreported" ? english ? "Not confirmed" : "未确认"
      : english ? "Planned" : "待执行";
    let row = host.querySelector<HTMLLIElement>(`[data-step="${step}"]`);
    if (!row) {
      row = document.createElement("li");
      row.dataset.step = step;
      row.innerHTML = `<span class="dc-stage-drawing" aria-hidden="true">${images[step]}<span class="dc-stage-mark"></span></span>
        <span class="dc-stage-name">${escape(name)}</span><span class="dc-stage-short">${shortLabel[step][english ? 1 : 0]}</span>
        <span class="dc-stage-join" aria-hidden="true">${thread}</span>`;
      host.insertBefore(row, host.children.item(index));
    }
    removed.delete(row);
    if (row.dataset.state !== state) {
      row.dataset.state = state;
      row.setAttribute("aria-label", [name, text].join(english ? ", " : "，"));
      row.title = `${name} ${text}`;
      row.querySelector(".dc-stage-mark")!.innerHTML = state === "done" ? glyph("check", 13) : state === "failed" ? glyph("close", 13) : "";
    }
  });
  for (const row of removed) row.remove();
}

export function summary(preview: ChangePreview, english: boolean): string {
  const paths = new Set(preview.files.map((file) => previewPath(file.path)));
  for (const card of preview.cards ?? []) for (const file of card.files) paths.add(previewPath(file.path));
  const count = paths.size;
  if (!count) return "";
  return english ? `${count} ${count === 1 ? "file" : "files"} in this change` : `涉及 ${count} 个文件`;
}

export function working(steps: ChangeStep[], words: AgentChangeWords): string {
  const now = steps.find((row) => row.state.state === "running")?.step;
  const en = words.lines.english;
  if (!now) return en ? "Waiting for the computer…" : "等待电脑回执…";
  switch (now.step) {
    case "program": return en ? "Preparing the program…" : "正在准备程序…";
    case "files": return en ? "Updating settings…" : "正在更新配置…";
    case "command": return en ? "Running commands…" : "正在运行命令…";
    case "check": return en ? "Checking the host…" : "正在核对宿主…";
  }
}
