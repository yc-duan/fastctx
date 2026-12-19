import { still } from "../../film/still";
import { escape } from "../../conversation/prose";
import type { Brief, State } from "../../world/background";
import { complete, current, next, waiting, phone, interview, memory } from "./originals";
import { checklist, comparison, writing, research, lesson, journey } from "./paper";
import { audio, code, data, design, experiment, network, release, repair, transfer } from "./work";
import "./brief.css";

const covers = new Map(
  Object.entries({
    phone,
    memory,
    interview,
    writing,
    research,
    comparison,
    code,
    design,
    network,
    transfer,
    lesson,
    journey,
    experiment,
    release,
    audio,
    data,
    repair,
    checklist,
  }),
);
const marks: Record<State, [string, string, string, string]> = {
  done: ["d", complete, "已完成", "Done"],
  focus: ["h", current, "本版重点", "Focus"],
  next: ["w", next, "待办", "Next"],
  waiting: ["q", waiting, "等待", "Waiting"],
};

/** Only the plan's time is known. A summary is not a live report from the agent. */
function moment(at: number, english: boolean): string {
  const saved = new Date(at);
  const sameDay = saved.toDateString() === new Date().toDateString();
  return saved.toLocaleString(english ? "en" : "zh-CN", {
    ...(sameDay ? {} : { month: "short", day: "numeric" }),
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  });
}

export function card(brief: Brief, at: number, english: boolean): string {
  const rows = brief.steps.map(({ text, state }) => {
    const [name, mark, zh, en] = marks[state];
    return `<li class="${name}"><span class="sr">${english ? en : zh} </span>${mark}<span>${escape(text)}</span></li>`;
  });
  const time = moment(at, english);
  const art = brief.picture;
  const cover = art === null ? null
    : typeof art === "string" ? covers.get(art) ?? checklist
    : art.strokes ? still(art.strokes) : checklist;
  return `<article class="brief" aria-label="${english ? "Plan summary" : "计划概览"}">
    <div class="summary-paper${cover === null ? " summary-text" : ""}">
      ${cover === null ? "" : `<figure aria-hidden="true">${cover}</figure>`}
      <div class="summary-list"><div class="lead"><h2>${escape(brief.title)}</h2>
        <time datetime="${new Date(at).toISOString()}">${english ? "Plan updated" : "计划更新于"} ${escape(time)}</time>
      </div><ul>${rows.join("")}</ul></div>
    </div></article>`;
}
