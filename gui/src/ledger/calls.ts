// Request history and filters for one login.
import { glyph } from "../conversation/glyphs";
import { t as text, english } from "../labels";
import { byId, byTokens, callsOf, deeds, forget, grantsOf, NOW, plateOf, usable, type Call, type CallsPage, type CallsQuery, type Login, type Outcome, type Source } from "./data";
import { clock, count, dated, dollars, seconds, tokens } from "./format";
import { doubleRule, rule } from "./marks";
import { draw, on, say, state } from "./state";
import { chevron, escape, menu, menuUnder } from "./ui";
import { cancelExports, exportButton, exportCalls } from "./calls-export";
import "./calls.css";

const current = (): Login | undefined => byId.get((state.place as { id: string }).id);
const shared = (login: Login) => grantsOf(login).length > 0 && !login.lent;



const sourceNames: Record<Source, string> = { main: "主循环", agent: "子代理", background: "后台" };
const sourceName = (source: Source) => text(sourceNames[source], { main: "Main", agent: "Subagent", background: "Background" }[source]);
/** What Claude Code made a request for, by its own name for it
 *  (`query_source`), as the list says it; another name is shown as it is. */
const purposeNames: Record<string, string> = {
  compact: "压缩上下文",
  generate_session_title: "起标题",
  rename_generate_name: "起名",
  prompt_suggestion: "提示建议",
  side_question: "旁问",
  away_summary: "离开时的摘要",
  agent_summary: "子代理摘要",
  tool_use_summary_generation: "工具结果摘要",
  organize_memories: "整理记忆",
  dream: "Dream 整理档案",
  review_goal: "复核目标",
  summarize_plan: "概括计划",
  extract_memories: "提取记忆",
  extract_memories_first_look: "提取记忆",
  web_search_tool: "网页搜索",
  web_fetch_apply: "网页读取",
  hook_prompt: "钩子",
  hook_agent: "钩子",
  resume_cache_warm: "续接时预热缓存",
  insights: "洞察",
  model_validation: "校验型号",
  mcp_datetime_parse: "解析时间",
  feedback: "反馈",
  agent_classifier: "子代理分类",
  agent_namer: "子代理命名",
  subagent_config_classifier: "子代理配置分类",
  auto_mode: "自动模式",
  auto_mode_critique: "自动模式",
  auto_mode_setup_propose: "自动模式",
};
/** A background request's purpose as the list says it, where its host
 *  named one. */
const purposeOf = (row: Call): string | null => (row.purpose ? (english() ? row.purpose.replaceAll("_", " ") : purposeNames[row.purpose] ?? row.purpose) : null);
const outcomeNames: Record<Outcome, string> = { done: "完成", failed: "出错", stopped: "中断", held: "拦截", unknown: "未记录" };
const outcomeName = (outcome: Outcome) => text(outcomeNames[outcome], { done: "Completed", failed: "Failed", stopped: "Interrupted", held: "Blocked", unknown: "Unknown" }[outcome]);
/** The ranges ready to choose; the ledger keeps a request's row 30 days. */
const presets = ["全部", "今天", "昨天", "最近 7 天", "最近 30 天"];
const labelOf = (preset: string) => text(preset, ["All", "Today", "Yesterday", "Last 7 days", "Last 30 days"][presets.indexOf(preset)] ?? preset);
const DAY = 86400000;
const dayFrom = (date: Date, days: number) => new Date(date.getFullYear(), date.getMonth(), date.getDate() + days);
const HOUR = 3600000;

/** The time the list is set to, as a range of instants. */
function rangeOf(): { from: Date | null; until: Date | null } {
  if (state.range) return { from: state.range.from, until: dayFrom(state.range.until, 1) };
  const midnight = new Date(NOW.getFullYear(), NOW.getMonth(), NOW.getDate());
  if (state.time === "今天") return { from: midnight, until: null };
  if (state.time === "昨天") return { from: dayFrom(midnight, -1), until: midnight };
  // A span that rolls with the clock begins on the hour: asked for by the
  // minute it would be another list each time the page is drawn, never the
  // one already read.
  const hour = NOW.getTime() - (NOW.getTime() % HOUR);
  if (state.time === "最近 7 天") return { from: new Date(hour - 7 * DAY), until: null };
  if (state.time === "最近 30 天") return { from: new Date(hour - 30 * DAY), until: null };
  return { from: null, until: null };
}

const queryOf = (): CallsQuery => ({ page: state.page, size: state.size, ...(state.turn ? { from: null, until: null } : rangeOf()), who: state.who, model: state.model, source: state.source, outcome: state.outcome, turn: state.turn });

/** The rows last drawn, for a press on one of them. */
let drawnRows: Call[] = [];
/** The list last read, and what it was the list of: while the same list is
 *  asked for again (its span moved on with the clock), it stays drawn. */
let lastCalls: { of: string; page: CallsPage } | null = null;
/** The models and people last seen in the login's ledger, to filter by. */
let seen: { models: string[]; people: string[] } = { models: [], people: [] };

let knownLogin = "";
let closePop: (() => void) | null = null;

export function closeRange(): void {
  closePop?.();
}

export function clearCalls(): void {
  cancelExports();
  closeRange();
  drawnRows = [];
  knownLogin = "";
  lastCalls = null;
  seen = { models: [], people: [] };
  Object.assign(state, { page: 1, who: null, model: null, source: null, outcome: null, turn: null, opened: null, editing: null });
}

on("export-calls", () => {
  const login = current();
  if (login) void exportCalls(login, queryOf());
});
on("retry-calls", () => {
  const login = current();
  if (login) forget(login);
  draw();
});

function field(act: string, name: string, value: string | null): string {
  return `<button type="button" class="lg-field"${value ? " data-set" : ""} data-act="${act}">${escape(value ?? name)}${chevron()}</button>`;
}

export function callsView(login: Login): string {
  if (knownLogin !== login.id) {
    seen = { models: [], people: [] };
    knownLogin = login.id;
    lastCalls = null;
  }
  const priced = !byTokens(login);
  const fetched = callsOf(login, queryOf());
  const of = JSON.stringify({ login: login.id, ...queryOf(), from: null, until: null, time: state.time, range: state.range });
  const read: CallsPage | null = usable(fetched);
  if (read) lastCalls = { of, page: read };
  const page: CallsPage | null = read ?? (fetched === null && lastCalls?.of === of ? lastCalls.page : null);
  if (page) seen = { models: page.models, people: page.people };
  const many = shared(login) || seen.people.length > 0 || !!state.who;
  const rows = page?.rows ?? [];
  const open = state.opened === null ? null : drawnRows[state.opened];
  if (open?.key && page) {
    const index = rows.findIndex((item) => item.key === open.key);
    state.opened = index < 0 ? null : index;
  }
  drawnRows = rows;
  const cols = `${many ? "4.4em 4.6em" : "4.4em"} 8.2em minmax(0, 1fr) 5.2em 5em 5.6em 4.6em 1.2em`;
  let last = "";
  const input = (row: Call) => row.fresh + row.cacheRead + row.cacheWrite;
  const output = (row: Call) => row.output + (row.reasoning ?? 0);
  const list = rows.map((row, index) => {
    const day = dated(row.at);
    const group = day === last ? "" : `<div class="lg-day">${day}</div>`;
    last = day;
    const talk = row.talk ?? (row.who !== null ? text("一段对话", "Conversation") : "");
    const purpose = row.source === "main" ? "" : purposeOf(row) ?? (row.agent || sourceName(row.source));
    const description = [purpose, talk].filter(Boolean).join("　");
    const status = outcomeName(row.outcome);
    const mark = row.outcome === "done" ? "" : row.outcome === "unknown" ? "?"
      : glyph(row.outcome === "failed" ? "cross" : row.outcome === "stopped" ? "stop" : "lock", 14);
    const held = row.outcome === "held";
    const showTokens = (amount: number) => held ? "" : row.missingTokens ? "—" : tokens(amount);
    const amount = priced ? held ? "" : row.missingPrice ? "—" : dollars(row.fast === "credits" ? row.api : row.quota) : showTokens(input(row) + output(row));
    const person = row.who ?? text("我", "Me");
    const expanded = state.opened === index;
    return `${group}<div class="lg-item${expanded ? " open" : ""}">
      <div class="lg-row lg-cols" role="button" aria-expanded="${expanded}" tabindex="0" data-act="open-call" data-index="${index}" data-row="${escape(row.key ?? String(index))}">
        <span title="${clock(row.at)}">${clock(row.at).slice(0, 5)}</span>
        ${many ? `<span class="lg-clip lg-call-who" title="${escape(person)}">${escape(person)}</span>` : ""}
        <span class="lg-clip lg-call-model" title="${escape(row.model)}">${escape(row.model)}</span>
        <span class="lg-clip lg-call-purpose">${many ? `<span class="lg-small-person">${escape(person)}　</span>` : ""}${escape(description)}</span>
        <span class="lg-num lg-call-in">${showTokens(input(row))}</span>
        <span class="lg-num lg-call-out">${showTokens(output(row))}</span>
        <span class="lg-num lg-call-amount">${row.fast === "credits" ? `<span class="lg-extra">${text("额外", "Extra")}</span>` : ""}${amount}</span>
        <span class="lg-num lg-call-time">${!held && row.took ? seconds(row.took) : "—"}</span>
        <span class="lg-mark-end" data-outcome="${row.outcome}" title="${status}" aria-label="${status}">${mark}</span>
      </div>
      <div class="lg-fold"${expanded ? "" : " inert"}><div class="lg-fold-inner">${expanded ? detail(login, row, index) : ""}</div></div>
    </div>`;
  }).join("");
  const total = page ? (page.total ?? rows.length) : 0;
  const pageSum = (of: (row: Call) => number) => rows.reduce((all, row) => all + of(row), 0);
  const sum = page?.sum ?? { input: pageSum(input), output: pageSum(output), quota: pageSum((row) => row.quota), credits: pageSum((row) => row.fast === "credits" ? row.api : 0) };
  const pages = Math.max(1, Math.ceil(total / state.size));
  const near = [...new Set([1, 2, state.page - 1, state.page, state.page + 1, pages])].filter((one) => one >= 1 && one <= pages).sort((a, b) => a - b);
  const pager = near
    .map((one, index) => `${index && one - near[index - 1]! > 1 ? `<button type="button" class="lg-gap" data-act="jump" data-pages="${pages}" title="${text("跳转到指定页", "Go to page")}">…</button>` : ""}<button type="button"${one === state.page ? ` class="current"` : ""} data-act="page" data-value="${one}">${count(one)}</button>`)
    .join("");
  const none = fetched instanceof Error ? `<div class="lg-none"><p>${text("读取失败", "Could not read calls")}<br>${escape(fetched.message)}</p><button type="button" data-act="retry-calls" class="lg-word">${text("重试", "Retry")}</button></div>`
    : page ? `<p class="lg-none">${text("无匹配记录", "No matching calls")}</p>` : `<p class="lg-none lg-soft">${text("正在读取…", "Loading…")}</p>`;
  const time = state.turn ? `<button type="button" class="lg-field" data-set data-act="f-turn">${text("对话中的一轮", "One turn")}${glyph("close", 12)}</button>`
    : field("f-time", text("时间", "Time"), state.time === "全部" ? null : labelOf(state.time));
  const user = many ? field("f-who", text("用户", "User"), state.who === "我" ? text("我", "Me") : state.who) : "";
  const n = count(page?.sum ? total : rows.length);
  const jump = text("跳转到指定页", "Go to page");
  return `<div class="lg-body lg-calls-view">
    <div class="lg-bar">
      ${time}${user}${field("f-model", text("型号", "Model"), state.model)}${field("f-source", text("来源", "Source"), state.source && sourceName(state.source))}${field("f-outcome", text("结果", "Status"), state.outcome && outcomeName(state.outcome))}
      ${exportButton(login, total > 0)}
    </div>
    <div class="lg-sheet"><div class="lg-list lg-calls" style="--cols:${cols}">
      <div class="lg-heads lg-cols"><span>${text("时间", "Time")}</span>${many ? `<span>${text("用户", "User")}</span>` : ""}<span>${text("型号", "Model")}</span><span>${text("对话", "Conversation")}</span><span class="lg-num">${text("输入", "Input")}</span><span class="lg-num">${text("输出", "Output")}</span><span class="lg-num">${priced ? text("额度", "Quota") : text("合计", "Total")}</span><span class="lg-num">${text("耗时", "Duration")}</span><span></span></div>${rule(1)}
      ${list || none}
    </div></div>
    <footer class="lg-foot" style="--cols:${cols}"${page ? "" : " hidden"}>
      ${doubleRule()}
      <div class="lg-sum lg-cols"><span class="lg-sum-name">${page?.sum ? text("合计", "Total") : text("本页", "Page")}<small>${n}${text(" 次", " calls")}</small>${sum.credits ? `<small class="lg-extra">${text("另计", "Extra")} ${dollars(sum.credits)}</small>` : ""}</span><span class="lg-num lg-call-in">${tokens(sum.input)}</span><span class="lg-num lg-call-out">${tokens(sum.output)}</span><span class="lg-num lg-call-amount">${priced ? dollars(sum.quota) : tokens(sum.input + sum.output)}</span><span></span><span></span></div>
      <div class="lg-pages"><button type="button" class="lg-field lg-size" data-act="size">${text(`每页 ${state.size} 行`, `${state.size} per page`)}${chevron()}</button><button type="button" data-act="page" data-value="${Math.max(1, state.page - 1)}" aria-label="${text("上一页", "Previous page")}"${state.page === 1 ? " disabled" : ""}>${glyph("back", 14)}</button>${pager}<button type="button" class="lg-short-page" data-act="jump" data-pages="${pages}" aria-label="${jump}">${count(state.page)} / ${count(pages)}</button><button type="button" class="lg-next" data-act="page" data-value="${Math.min(pages, state.page + 1)}" aria-label="${text("下一页", "Next page")}"${state.page >= pages ? " disabled" : ""}>${glyph("back", 14)}</button></div>
    </footer>
  </div>`;
}

/** The rest of what one request was, under its row. */
function detail(login: Login, row: Call, index: number): string {
  const fact = (name: string, value: string) => `<dt>${name}</dt><dd>${value}</dd>`;
  const part = (row.quota / plateOf(login)) * 100;
  const unpriced = byTokens(login);
  const speed = row.first > 0 && row.took > row.first && row.output ? `${Math.round(row.output / Math.max(row.took - row.first, 0.1))} token/s` : "";
  const reason = row.source === "agent" ? row.agent : purposeOf(row);
  const fast = row.fast ? text("快速模式，", "Fast mode, ") +
    (row.fast === "credits" ? text("额外用量", "Extra usage") : row.fast === "api" ? "API" : text("计费方式未知", "Billing unknown")) : "";
  const total = (value: number) => row.missingTokens ? "—" : count(value);
  const price = row.missingPrice ? "—" : dollars(row.api);
  const spent = row.quota === 0 ? "0%" : part < 0.001 ? "&lt; 0.001%" : `${part.toFixed(3)}%`;
  return `<div class="lg-detail">
    <dl>
      ${fact(text("型号", "Model"), escape(row.model))}
      ${fact(text("来源", "Source"), escape([sourceName(row.source), reason].filter(Boolean).join("　")))}
      ${row.effort ? fact(text("推理强度", "Effort"), escape(row.effort)) : ""}
      ${fact(text("结果", "Status"), outcomeName(row.outcome))}
    </dl>
    <dl>
      ${fact(text("新输入", "New input"), total(row.fresh))}
      ${fact(text("缓存读", "Cache read"), total(row.cacheRead))}
      ${!unpriced || row.cacheWrite ? fact(text("缓存写", "Cache write"), total(row.cacheWrite)) : ""}
      ${fact(text("输出", "Output"), total(row.output))}
      ${unpriced || row.reasoning ? fact(text("推理", "Reasoning"), total(row.reasoning ?? 0)) : ""}
    </dl>
    ${unpriced ? "" : `<dl>
      ${fact(login.codexBudget ? text("折算额度", "Estimated usage") : text("API 价", "API value"), row.unlisted ? text("暂无报价", "Unpriced") : price)}
      ${row.speedFactor === undefined ? "" : fact(text("型号倍率", "Model factor"), `× ${row.times}`) + fact(text("速度倍率", "Speed factor"), `× ${row.speedFactor}`)}
      ${fast ? fact(text("计费", "Billing"), fast) : ""}
      ${login.codexBudget || row.times === 1 || row.fast === "credits" ? "" : fact(text("Fable 倍率", "Fable factor"), `× ${row.times}`)}
      ${fact(text("占周额度", "Weekly share"), row.missingPrice ? "—" : spent)}
    </dl>`}
    <dl>
      ${fact(text("结束", "Ended"), clock(row.at))}
      ${row.first ? fact(text("首字耗时", "First token"), seconds(row.first)) : ""}
      ${fact(text("总耗时", "Duration"), row.took ? (row.approximate ? "≈ " : "") + seconds(row.took) : "—")}
      ${speed ? fact(text("输出速度", "Speed"), speed) : ""}
    </dl>
  </div>${row.opens ? `<div class="lg-detail-end"><button type="button" class="lg-word" data-act="open-turn" data-index="${index}">${text("查看对话", "Open chat")}${row.talk ? "　" + escape(row.talk) : ""}</button></div>` : ""}`;
}

/** The list drawn again from its first page, its rows coming in. */
function refiltered(): void {
  state.page = 1;
  state.opened = null;
  draw();
  document.querySelector(".lg-calls")?.classList.add("turned");
  document.querySelector(".lg-calls-view .lg-sheet")?.scrollTo({ top: 0 });
}

/** Sets one of the list's filters from a menu under its field. */
function filter<K extends "who" | "model" | "source" | "outcome">(key: K, title: string, options: [string | null, string][]): (anchor: HTMLElement) => void {
  return (anchor) =>
    menuUnder(anchor, title, options.map(([value, label]) => ({ act: value ?? "", label, checked: (state[key] ?? "") === (value ?? "") })), (value) => {
      (state[key] as string | null) = value || null;
      refiltered();
    });
}
on("f-who", (anchor) => {
  const login = current();
  if (login) filter("who", text("用户", "User"), [[null, text("全部用户", "All users")], ["我", text("我", "Me")], ...[...new Set([...grantsOf(login).map((grant) => grant.person), ...seen.people])].map((person): [string, string] => [person, person])])(anchor);
});
on("f-turn", () => {
  state.turn = null;
  refiltered();
});
on("f-model", (anchor) => filter("model", text("型号", "Model"), [[null, text("全部型号", "All models")], ...seen.models.map((model): [string, string] => [model, model])])(anchor));
on("f-source", (anchor) => filter("source", text("来源", "Source"), [[null, text("全部来源", "All sources")], ...(["main", "agent", "background"] as const).map((key): [string, string] => [key, sourceName(key)])])(anchor));
on("f-outcome", (anchor) => filter("outcome", text("结果", "Status"), [[null, text("全部结果", "All statuses")], ...(Object.keys(outcomeNames) as Outcome[]).map((key): [string, string] => [key, outcomeName(key)])])(anchor));

/** The time filter: ranges ready to choose beside a month to pick a first
 *  and a last day in. */
on("f-time", (anchor) => {
  closeRange();
  const pop = document.createElement("div");
  pop.className = "lg-pop";
  pop.setAttribute("role", "dialog");
  pop.setAttribute("aria-label", text("时间范围", "Date range"));
  let month = new Date(NOW.getFullYear(), NOW.getMonth(), 1);
  let first: Date | null = null;
  const oldest = new Date(NOW.getFullYear(), NOW.getMonth(), NOW.getDate() - 30);
  const said = (day: Date) => dated(day, false);
  const paint = () => {
    const lead = (month.getDay() + 6) % 7;
    const length = new Date(month.getFullYear(), month.getMonth() + 1, 0).getDate();
    const cells = Array.from({ length }, (_, index) => {
      const day = new Date(month.getFullYear(), month.getMonth(), index + 1);
      return `<button type="button" data-day="${index + 1}" class="${first && day.getTime() === first.getTime() ? "chosen" : ""}"${day > NOW || day < oldest ? " disabled" : ""}>${index + 1}</button>`;
    });
    pop.innerHTML = `<div class="lg-pop-list">${presets.map((name) => `<button type="button" class="${state.time === name ? "chosen" : ""}" data-preset="${name}">${labelOf(name)}</button>`).join("")}</div>
      <div class="lg-cal">
        <header><button type="button" data-month="-1" aria-label="${text("上个月", "Previous month")}" ${month <= oldest ? "disabled" : ""}>${glyph("back", 14)}</button><b>${month.toLocaleDateString(english() ? "en-US" : "zh-CN", { year: "numeric", month: "long" })}</b><button type="button" class="lg-next" data-month="1" aria-label="${text("下个月", "Next month")}" ${new Date(month.getFullYear(), month.getMonth() + 1, 1) > NOW ? "disabled" : ""}>${glyph("back", 14)}</button></header>
        <div class="lg-cal-grid">${(english() ? ["M", "T", "W", "T", "F", "S", "S"] : ["一", "二", "三", "四", "五", "六", "日"]).map((name) => `<i>${name}</i>`).join("")}${"<span></span>".repeat(lead)}${cells.join("")}</div>
        <p>${first ? text(`${said(first)} 起，选择结束日期`, `From ${said(first)}, pick an end date`) : text("选择起始日期（保留 30 天）", "Pick a start date (last 30 days)")}</p>
      </div>`;
  };
  const close = () => {
    closePop = null;
    pop.remove();
    window.removeEventListener("resize", position);
    document.removeEventListener("pointerdown", outside, true);
    document.removeEventListener("keydown", escaped, true);
  };
  const outside = (event: Event) => {
    if (!pop.contains(event.target as Node)) close();
  };
  const escaped = (event: KeyboardEvent) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      close();
      anchor.focus({ preventScroll: true });
    }
  };
  pop.addEventListener("click", (event) => {
    const target = (event.target as HTMLElement).closest<HTMLElement>("button");
    if (!target) return;
    if (target.dataset.preset) {
      state.time = target.dataset.preset;
      state.range = null;
      close();
      refiltered();
    } else if (target.dataset.month) {
      month = new Date(month.getFullYear(), month.getMonth() + Number(target.dataset.month), 1);
      paint();
    } else if (target.dataset.day) {
      const day = new Date(month.getFullYear(), month.getMonth(), Number(target.dataset.day));
      if (!first) {
        first = day;
        paint();
        return;
      }
      const [from, to] = day < first ? [day, first] : [first, day];
      state.time = from.getTime() === to.getTime() ? said(from) : `${said(from)} – ${said(to)}`;
      state.range = { from, until: to };
      close();
      refiltered();
    }
  });
  const position = () => {
    const box = anchor.getBoundingClientRect();
    pop.style.left = Math.max(8, Math.min(box.left, window.innerWidth - pop.offsetWidth - 8)) + "px";
    pop.style.top = Math.max(8, Math.min(box.bottom + 6, window.innerHeight - pop.offsetHeight - 8)) + "px";
  };
  closePop = close;
  document.body.append(pop);
  paint();
  position();
  pop.querySelector<HTMLButtonElement>("button.chosen, button")?.focus({ preventScroll: true });
  document.addEventListener("pointerdown", outside, true);
  document.addEventListener("keydown", escaped, true);
  window.addEventListener("resize", position);
});

on("size", (anchor) =>
  menu.open(anchor, text("每页行数", "Rows per page"), [20, 50, 100].map((size) => ({ act: String(size), label: text(`${size} 行`, `${size} rows`), checked: size === state.size })), (size) => {
    state.size = Number(size);
    refiltered();
  }),
);
function toPage(page: number): void {
  state.page = page;
  state.opened = null;
  draw();
  document.querySelector(".lg-calls")?.classList.add("turned");
  document.querySelector(".lg-calls-view .lg-sheet")?.scrollTo({ top: 0 });
}
on("page", (button) => toPage(Number(button.dataset.value)));
/** The gap between page numbers becomes a field for the page to go to. */
on("jump", (gap) => {
  const pages = Number(gap.dataset.pages);
  const input = document.createElement("input");
  input.className = "lg-jump";
  input.inputMode = "numeric";
  input.placeholder = text("页码", "Page");
  input.setAttribute("aria-label", text("跳转到指定页", "Go to page"));
  gap.replaceWith(input);
  input.focus();
  input.addEventListener("keydown", (event) => {
    if (event.key === "Escape") draw();
    if (event.key !== "Enter") return;
    const page = Math.round(Number(input.value));
    if (page >= 1) toPage(Math.min(pages, page));
    else draw();
  });
  input.addEventListener("blur", () => window.setTimeout(() => input.isConnected && draw(), 0));
});
on("open-call", (row) => {
  const index = Number(row.dataset.index);
  const open = state.opened !== index;
  state.opened = open ? index : null;
  draw();
  if (open) {
    const item = document.querySelector<HTMLElement>(".lg-calls .lg-item.open");
    if (item && item.getBoundingClientRect().top < item.parentElement!.parentElement!.getBoundingClientRect().top) {
      item.scrollIntoView({ block: "start" });
    }
  }
});
on("open-turn", (button) => {
  const login = current();
  const row = drawnRows[Number(button.dataset.index)];
  if (login && row && deeds) deeds.openTurn(login, row);
  else say("查看对话（样品未实现）");
});
