import { escape } from "../conversation/prose";
import type { LoginChange, Step } from "../world/logins";
import type { AgentChangeTarget, AgentChangeWords } from "./agent-change";
import { Sketch } from "../pen/sketch";

export const zhResult = {
  review: "重新查看改动",
  check: "检查 run",
  bench: "打开工作台",
  talk: "新对话",
  partial: "配置已写入，宿主核对未通过",
  caution: "部分完成",
  interrupted: "未完成",
  unconfirmed: "结果待核对",
  openFailed: "工作台已开启，宿主核对未通过",
  closedFailed: "工作台已关闭，宿主核对未通过",
  leftovers: "以下内容未能清理",
  incomplete: "没有收到最终结果，请先核对当前配置",
};
export const enResult: typeof zhResult = {
  review: "Review changes again",
  check: "Check run",
  bench: "Open workbench",
  talk: "New chat",
  partial: "Settings saved. The host check failed.",
  caution: "Partial",
  interrupted: "Incomplete",
  unconfirmed: "Unconfirmed",
  openFailed: "The workbench is open. The host check failed.",
  closedFailed: "The workbench is closed. The host check failed.",
  leftovers: "Some items could not be removed",
  incomplete: "No final result received. Check the current settings.",
};

/** Show only the steps the selected host will take. Once the node replies
 *  its record replaces this estimate, including any skipped steps. */
export function plannedSteps(target: AgentChangeTarget, commands: string[]): Step[] {
  const steps: Step[] = [];
  if (target.into) steps.push({ step: "program" });
  for (const command of commands) steps.push({ step: "command", command });
  steps.push({ step: "files" });
  const verify = target.agent === "claude" || (target.agent === "codex" && (target.workbench ?? target.active));
  if (target.into && verify) steps.push({ step: "check", scope: "" });
  return steps;
}

export function changeProblem(title: string, detail: string): string {
  const reason = detail && detail !== title ? `<span>${escape(detail)}</span>` : "";
  return `<div class="dc-error" role="alert"><strong>${escape(title)}</strong>${reason}</div>`;
}

export function review(words: AgentChangeWords): string {
  return `<button class="sheet-go" type="button" data-change="review">${escape(words.result.review)}</button>`;
}

export function resultOf(target: AgentChangeTarget, words: AgentChangeWords, change: LoginChange | null, problem: string | null) {
  const saved = change?.end?.end === "done" ? change.end : null;
  const warnings = change?.steps.flatMap(({ state }) => state.state === "failed" ? [state.reason] : []) ?? [];
  const active = saved?.workbench ?? target.workbench;
  const stampText = target.workbench !== undefined ? words.disclose.benchStamp(active ?? target.workbench) : target.into ? words.done : words.removedDone;
  const title = active === undefined ? words.result.partial : active ? words.result.openFailed : words.result.closedFailed;
  const issue = !saved
    ? changeProblem(problem ? words.failed(problem) : words.result.incomplete, problem ?? "")
    : warnings.length ? changeProblem(title, [...new Set(warnings)].join("\n")) : "";
  const cleanup = saved?.leftovers?.length ? changeProblem(words.result.leftovers, saved.leftovers.join("\n")) : "";
  const note = issue + cleanup;
  const problemLabel = saved ? words.result.caution : change?.end?.end === "failed" ? words.result.interrupted : words.result.unconfirmed;
  const stamp = note ? `<span class="dc-stage-issue">${escape(problemLabel)}</span>` : `<p class="agent-change-stamp dc-stamp" role="status">${stampDrawing()}<span>${escape(stampText)}</span></p>`;
  const actions = [`<button type="button" class="text-button" data-change="close">${escape(words.close)}</button>`];
  if (!saved || note) actions.push(review(words));
  else if (target.into && target.workbench !== false) {
    const canStart = !issue && (active ?? target.active) === true;
    if (!issue && !canStart && target.active !== undefined) {
      actions.push(`<button type="button" class="text-button" data-change="bench">${escape(words.result.bench)}</button>`);
    }
    actions.push(`<button type="button" class="${canStart ? "text-button" : "sheet-go"}" data-change="check">${escape(words.result.check)}</button>`);
    if (canStart) actions.push(`<button type="button" class="sheet-go" data-change="talk">${escape(words.result.talk)}</button>`);
  }
  return { note, stamp, actions: actions.join("") };
}

function stampDrawing(): string {
  return new Sketch("change-stamp")
    .ring([12, 12], 9, 1.5, "clay")
    .stroke(
      [
        [7.5, 12.3],
        [10.6, 15.2],
        [16.6, 8.8],
      ],
      1.8,
      "clay",
      0.2,
    )
    .svg(24, 24, "agent-change-stampmark");
}
