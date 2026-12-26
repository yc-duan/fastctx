import { bar } from "../../pen/bar";
import type { Measures, ToolCall, ToolOrder, UsageQuery, UsageReport } from "../../world/conversation-usage";
import { glyph, type GlyphName } from "../glyphs";
import { escape } from "../prose";
import { bytes, clock, elapsed, number, type Say } from "./labels";

function mark(name: string): GlyphName {
  const tool = name.split("/").at(-1)!.toLowerCase();
  if (/^(run|exec|bash|shell|command)/.test(tool)) return "command";
  if (/read|view|inspect/.test(tool)) return "read";
  if (/edit|patch|write/.test(tool)) return "edit";
  if (/search|grep|glob/.test(tool)) return "search";
  if (/agent|colleague/.test(tool)) return "delegate";
  if (/image/.test(tool)) return "image";
  if (/^sound\.|audio/.test(tool)) return "sound";
  return "tool";
}

export function anchor(call: ToolCall | undefined, order: ToolOrder, direction: "at" | "before" | "after"): UsageQuery["anchor"] {
  if (!call?.place) return null;
  const value = order === "duration" ? call.duration_ms : order === "output" ? call.text_bytes : null;
  return { at: call.at, place: call.place, value, direction };
}

function row(call: ToolCall, i: number, say: Say, dates: boolean): string {
  const state = { failed: say("失败", "Failed"), cut: say("中断", "Stopped"), declined: say("拒绝", "Declined"),
    unknown: say("结果未知", "Unknown"), running: say("运行中", "Running"), done: "" }[call.status];
  const detail = [state, clock(call.at, dates), call.subject && call.name, call.machine].filter(Boolean).map((x) => escape(x!)).join("　");
  const line = call.subject || call.name;
  return `<button type="button" class="cu-call" data-use-call="${i}" title="${escape(line)}　${clock(call.at,true)}">
    <span class="cu-call-mark${state && call.status !== "running" ? " cu-issue" : ""}">${glyph(call.status === "running" ? "clock" : state ? "warning" : mark(call.name), 18)}</span>
    <span class="cu-call-what"><span dir="auto">${escape(line)}</span><small>${detail}</small></span>
    <span class="cu-took">${elapsed(call.duration_ms, say)}</span><span class="cu-volume" title="${call.text_bytes === null ? say("原记录没有返回量", "Size unavailable") : number(call.text_bytes) + " B"}">${bytes(call.text_bytes)}</span>
    ${glyph("back",14)}</button>`;
}

export function tools(report: UsageReport, query: UsageQuery, say: Say): string {
  const issues = query.order === "problems";
  const count = issues ? report.problems : report.filtered ?? report.tools;
  const time = query.order === "duration" && !!report.measures;
  const volume = query.order === "output" && !!report.measures;
  const weight = (n: number, m?: Measures) => time ? m?.elapsed_ms ?? 0 : volume ? m?.text_bytes ?? 0 : n;
  const base = Math.max(1, weight(count, report.measures));
  const choice = (name: string | null, n: number, m?: Measures) => {
    const title = name ?? say("全部工具", "All tools");
    const measured = time ? m?.timed ?? 0 : volume ? m?.sized ?? 0 : n;
    const total = weight(n, m);
    const amount = time ? elapsed(measured ? total : null, say) : volume ? bytes(measured ? total : null) : number(n);
    const missing = measured < n ? say(`，其中 ${number(n - measured)} 次未报告`, `, ${number(n - measured)} unreported`) : "";
    const hint = title + "　" + say(`${number(n)} 次调用`, `${number(n)} calls`) + missing;
    return `<button type="button" class="cu-group" data-tool="${escape(name ?? "")}" title="${escape(hint)}" aria-pressed="${query.tool === name}">
      <span>${escape(title)}</span><b>${amount}${missing ? "⁺" : ""}</b>
      ${bar({ seed: "tools:" + name, parts: [{share: total / base}], thick: 5 })}
    </button>`;
  };
  const orders: [ToolOrder, string][] = [["recent", say("最近", "Recent")], ["duration", say("耗时", "Time")],
    ["output", say("返回量", "Size")], ["problems", say("异常", "Issues")]];
  const total = report.matching;
  const end = report.offset + report.calls.length;
  const groups = report.groups.filter(g => !issues || g.problems || g.name === query.tool);
  const known = groups.reduce((a,b) => a + (issues ? b.problems : b.count), 0);
  const filter = say("筛选工具、操作或机器", "Filter by tool, action or machine");
  const dates = !!report.at && new Date(report.at[0]).toDateString() !== new Date(report.at[1]).toDateString();
  const next = end < total;
  const note = time ? say("按调用等待时间累加，不含后续后台运行。", "Time waiting on calls, not subsequent background work.") :
    volume ? say("只合计返回的文本字节，不是 token 数。", "Text returned, in bytes, not tokens.") :
    say("按完成时间归入区间，返回量只计文本字节。", "Grouped by finish time. Size counts text bytes only.");
  const missing = time ? report.measures!.timed < count : volume && report.measures!.sized < count;
  const detail = note + (missing ? say(" ⁺ 有未上报的调用。", " ⁺ Some calls had no measurement.") : "");
  return `<div class="cu-tools">
    <div class="cu-groups">${choice(null, count, report.measures)}${groups.map(g => choice(g.name, issues ? g.problems : g.count, g.measures)).join("")}
      ${known < count ? `<button type="button" class="text-button cu-other" data-filter>${say("搜索其他工具","Find other tools")}</button>` : ""}
    </div>
    <div class="cu-rows">
      <div class="cu-toolbar"><div class="cu-order segmented">${orders.map(([k, text]) =>
        `<button type="button" data-order="${k}" class="segment${query.order === k ? " chosen" : ""}" aria-pressed="${query.order === k}">${text}${k === "problems" && report.problems ? " " + number(report.problems) : ""}</button>`).join("")}</div>
        <button type="button" class="icon-button" data-filter aria-label="${filter}" title="${filter}">${glyph("search",18)}</button></div>
      <div class="cu-columns"><span>${say("操作", "Action")}</span><span>${say("耗时", "Time")}</span><span title="${note}">${say("返回量", "Text size")}</span></div>
      <div class="cu-calls" tabindex="0">${report.calls.map((c,i) => row(c,i,say,dates)).join("") ||
        `<p class="cu-empty">${query.search ? say("没有符合条件的调用", "No matching calls") : issues ? say("没有失败、拒绝或中断的调用","No failed, declined or interrupted calls") : say("没有工具调用", "No tool calls")}</p>`}</div>
      <div class="cu-pages"><small title="${detail}">${detail}</small>${report.offset || next ? `<div>
        <button class="icon-button" type="button" data-offset="${Math.max(0,report.offset - 30)}" aria-label="${say("上一页", "Previous page")}" ${report.offset ? "" : "disabled"}>${glyph("back",17)}</button>
        <span>${number(report.offset + 1)}–${number(end)} / ${number(total)}</span>
        <button class="icon-button" type="button" data-offset="${end}" aria-label="${say("下一页", "Next page")}" ${next ? "" : "disabled"}>${glyph("back",17)}</button>
      </div>` : ""}</div>
    </div></div>`;
}
