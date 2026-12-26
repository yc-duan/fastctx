import type { Usage } from "../../world/control";
import type { UsageReport } from "../../world/conversation-usage";
import { pages, picture } from "../../film/picture";
import { bar } from "../../pen/bar";
import type { Point } from "../../pen/shapes";
import { escape } from "../prose";
import { warmUntil, type ModelRequest } from "../requests";
import { tokensShort } from "../usage-badge";
import { hit, input, number, type Say, type UsageWords } from "./labels";

export interface LiveUsage {
  context: { used: number; window: number | null } | null;
  usage: Usage | null;
  latest: readonly ModelRequest[];
}

/** The little desk meter follows the actual context, not the sum of
 * prompts. Do not draw a scale without a known context limit. */
function meter(fraction: number | null): string {
  if (fraction === null) return `<div class="cu-meter cu-pages-mark" aria-hidden="true">${pages}</div>`;
  return picture("cu-meter", 108, 75, (r) => {
    const polar = (n: number, radius: number): Point => {
      const a = Math.PI * (1.065 + 0.87 * n);
      return [54 + Math.cos(a) * radius, 61 + Math.sin(a) * radius];
    };
    r.pen(Array.from({length: 45}, (_, i) => polar(i / 44, 48)), 2.7, "graphite");
    r.pen(Array.from({length: 9}, (_, i) => polar(0.82 + i * 0.0225, 48)), 4, "clay");
    for (let i = 0; i <= 10; i++) r.line(polar(i / 10, 42), polar(i / 10, i % 5 ? 38 : 33), i % 5 ? 2 : 3, "ink");
    r.line([8, 65], [99, 65], 2.5, "ink");
    r.layer("cu-needle", () => {
      const tip = polar(Math.min(1, Math.max(0, fraction)), 36);
      r.line([54, 60], tip, 4.3, "clay");
      r.blot([54, 60], 6.4, "clay");
      r.blot([54, 60], 2.1, "ink");
    });
  });
}

export function current(live: LiveUsage, report: UsageReport | null, words: UsageWords, say: Say): string {
  const last = live.latest.at(-1);
  const latest = report?.latest_at != null && (!last || report.latest_at > last.at) ? report.latest : last ?? report?.latest ?? null;
  const context = live.context ?? live.usage?.context;
  const used = context?.used ?? (latest && input(latest));
  const capacity = context?.window;
  const ratio = used !== null && capacity ? used / capacity : null;
  const warm = latest === last ? warmUntil(live.latest) : null;
  const life = warm ? warm.until - Date.now() : null;
  const now = used !== null ? tokensShort(used) : "—";
  const value = (title: string, figure: string, detail: string, suffix = "") =>
    `<div class="cu-figure" title="${escape(detail)}"><span>${escape(title)}</span><strong>${escape(figure)}${suffix}</strong></div>`;
  const age = life === null ? "" : life > 0 ? words.left(life) : words.cold;
  return `<div class="cu-now">
    ${meter(ratio)}
    ${value(say("当前上下文", "Context"), now, used !== null ? words.contextTitle(used,capacity ?? null) : "", capacity ? `<small> / ${tokensShort(capacity)}</small>` : "")}
    ${value(say("最近缓存命中", "Latest hit"), hit(latest), words.hitTitle(hit(latest)))}
    ${warm ? value(say("缓存剩余", "Cache left"), age, life && life > 0 ? words.warmTitle(age, words.ttl(warm.ttl)) : words.coldTitle)
      : latest ? value(say("最近输出", "Last output"), tokensShort(latest.output), number(latest.output) + " tokens") : ""}
  </div>`;
}

export function account(usage: Usage | null, words: UsageWords, say: Say): string {
  if (!usage || (!usage.limits.length && usage.cost_usd == null)) return "";
  const minutes = usage.limits_at ? Math.max(0, Math.floor((Date.now() - Date.parse(usage.limits_at)) / 60000)) : null;
  const limits = usage.limits.map((limit, i) => {
    const end = limit.resets_at ? new Date(limit.resets_at) : null;
    const past = end && end.getTime() <= Date.now();
    const percent = past || limit.used_percent === null ? null : Number(limit.used_percent);
    const name = words.window(limit.name);
    const amount = percent === null ? "—" : Math.round(percent) + "%";
    const when = past ? words.reset : end ? words.resetsIn(end.getTime() - Date.now()) : "";
    return `<div class="cu-limit" title="${escape([name, end && words.resets(end), past && limit.used_percent !== null && words.usedBefore(String(limit.used_percent)), minutes !== null && words.asOf(minutes)].filter(Boolean).join("\n"))}">
      <span>${escape(name)}</span>
      ${bar({ seed: "limit:" + i, parts: [{ share: Math.min(1, Math.max(0, (percent ?? 0) / 100)), fill: percent !== null && percent >= 90 ? "var(--caution)" : "var(--pen-graphite)" }], thick: 6 })}
      <span>${amount}</span><span>${escape(when)}</span></div>`;
  }).join("");
  const price = usage.cost_usd == null ? "" : `<span class="cu-cost" title="${escape(words.costWhy)}">${escape(words.cost(Number(usage.cost_usd)))}</span>`;
  return `<div class="cu-account"><div class="cu-caption">${limits ? say("账号额度", "Account limits") : ""}${price}</div>${limits}</div>`;
}

export function ledger(report: UsageReport, words: UsageWords, say: Say): string {
  const { tokens } = report;
  const part = (label: string, n: number) => `<div class="cu-item" title="${escape(label)}　${number(n)} tokens"><span>${escape(label)}</span><b>${number(n)}</b></div>`;
  const weighted = `<div class="cu-item" title="${say("读缓存 ÷ 输入总量", "Cache reads divided by total input")}"><span>${say("加权命中率","Cache hit rate")}</span><b>${hit(tokens)}</b></div>`;
  return `<div class="cu-ledger">
    ${part(say("总输入", "Total input"), input(tokens))}
    ${weighted}
    ${part(words.kinds.output, tokens.output)}
    ${part(words.kinds.fresh, tokens.fresh)}
    ${part(words.kinds.read, tokens.read)}
    ${part(words.kinds.write, tokens.write)}
  </div>`;
}
