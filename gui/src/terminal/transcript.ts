import { t } from "../labels";
import { commandDetail } from "../conversation/said";
import { controlName } from "../conversation/control-queue";
import type { Card } from "../conversation/cards/cards";
import { toolText } from "../conversation/find-content";
import type { Entry } from "../conversation/model";
import { outputPaint } from "../conversation/run-output";
import type { Context } from "../conversation/view";
import type { Content, Tool } from "../world/events";
import type { StepEnd } from "../world/run-facts";
import type { Transcript } from "./dialog";

export type Command = Extract<Entry, { kind: "tool" | "command" }>;

function lines(text: string): string[] {
  return text ? text.replace(/\r?\n$/, "").split(/\r?\n/) : [];
}

function exit(code: number) {
  return { status: t(`退出码 ${code}`, `Exit ${code}`), failed: code !== 0 };
}

function ended(end: StepEnd | null, running: boolean): Pick<Transcript, "status" | "failed" | "running"> {
  if (end?.kind === "exited") return exit(end.code);
  if (end?.kind === "stopped") return { status: t("已停止", "Stopped") };
  if (end) return { status: end.kind === "lost" ? t("结果未知", "Unknown") : t("未执行", "Not run"), failed: true };
  return running ? { status: t("运行中", "Running"), running: true } : { status: t("状态未知", "Unknown") };
}

function stateOf(tool: Tool) {
  const state = tool.run?.state;
  if (state?.kind === "ended" || (state?.kind === "exited" && !state.remaining)) {
    if ("code" in state.status) return exit(state.status.code);
    const id = state.status.signal;
    return { status: t(`信号 ${id}`, `Signal ${id}`), failed: true };
  }
  if (state?.kind === "failed" || tool.status === "declined")
    return { status: tool.status === "declined" ? t("未批准", "Declined") : t("运行失败", "Failed"), failed: true };
  if (state?.kind === "stopped") return { status: t("已停止", "Stopped") };
  if (state?.kind === "interrupted" || tool.status === "cut") return { status: t("已中断", "Interrupted") };
  if (state?.kind === "running" || state?.kind === "exited" || tool.status === "running") return ended(null, true);
  if (tool.does.as === "command" && tool.does.job) return { status: t("已转入后台", "Background job") };
  if (tool.does.as === "command" && tool.does.exit !== null) return exit(tool.does.exit);
  if (tool.status === "failed") return { status: t("运行失败", "Failed"), failed: true };
  return { status: tool.status === "done" ? t("已结束", "Finished") : t("结果未知", "Unknown") };
}

function control(entry: Extract<Entry, { kind: "command" }>): Transcript {
  const { row } = entry;
  const value = row.control;
  const args = value.do === "command" ? value.args : value.do === "rename" ? value.name
    : value.do === "goal" ? value.objective : value.do === "model" ? [value.model, value.effort].filter(Boolean).join(" ") : "";
  const failed = row.state === "failed" || row.result?.kind === "refused" || row.result?.kind === "fork_incomplete";
  const status = row.state === "running" ? t("运行中", "Running") : row.state === "uncertain" ? t("结果未知", "Unknown")
    : failed ? t("未完成", "Incomplete") : t("已结束", "Finished");
  return {
    command: [`/${controlName(row)}`, args].filter(Boolean).join(" "), status, failed, running: row.state === "running",
    lines: lines(row.result?.kind === "refused" ? row.result.said : commandDetail(row)),
  };
}

/** A remote step only owns its tail. Never present the output of the
 * enclosing script as if it were the output of one of several machines. */
export function transcript(entry: Command, context: Context, images: (output: Content[]) => string,
  part?: Card, stepId?: string): Transcript | null {
  if (entry.kind === "command") return control(entry);
  const { tool } = entry;
  const { does, run } = tool;
  if (does.as !== "command") return null;
  if (part?.kind === "job") {
    const { deed } = part;
    return {
      command: deed.script || part.of || "", machine: deed.machine, job: deed.job, ...ended(deed.end, false),
      lines: deed.tail, note: t("作业结束时返回的末尾输出", "Last lines reported by this job"),
    };
  }
  const step = stepId ? run?.steps?.find((item) => item.id === stepId && item.kind === "on") : undefined;
  if (stepId && step?.kind !== "on") return null;
  if (step?.kind === "on") {
    const outcome = step.end;
    const reason = outcome && "why" in outcome ? outcome.why : "";
    return {
      command: step.command, machine: step.to, job: step.sent ?? null, ...ended(outcome ?? null, !step.ended),
      lines: lines(step.tail ?? ""), note: reason || t("仅显示这台电脑返回的末尾输出", "Last lines reported by this computer"),
    };
  }
  const { shown, output } = toolText(tool, context.words);
  const message = run?.state.kind === "interrupted" ? run.state.reason : run?.state.kind === "failed" ? run.state.error : "";
  const visible = shown?.lines ?? lines(output || tool.output.filter((c) => c.type === "text").map((c) => c.text).join("\n"));
  const note = message || (shown?.cut ? t("对话中保留的输出片段", "Excerpt kept in the conversation") : "");
  const status = stateOf(tool);
  const result: Transcript = {
    command: does.command, machine: run?.machine ?? tool.machine ?? part?.machine ?? context.residentMachine, cwd: does.cwd,
    job: run?.job ?? does.job, lines: visible, ...status, note, media: images(tool.output),
  };
  if (shown?.cut) {
    result.paint = outputPaint(shown, false);
    result.omitted = new Set(shown.numbers.flatMap((number, index) => number === null ? [index] : []));
  }
  const open = context.lines;
  const ref = run?.output;
  const job = run?.job ?? does.job;
  if (open && job && ref && (result.running || does.job || ref.cut || shown?.cut || (!visible.length && ref.bytes > 0))) {
    result.stream = {
      key: JSON.stringify([ref.machine, ref.path, job]),
      open: () => open(ref.machine, ref.path, { kind: "output", job }),
    };
  }
  return result;
}
