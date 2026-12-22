// One login's page: which agent it is a login of, on which machine, and
// under that its four views. 「用量」: the account's own windows as its
// vendor reads them, in a place of their own; under them what the ledger
// reckons of its week; then what it used drawn by day, by week, over a
// year and by hour. 「调用」: its ledger, a request to a row. 「协助」: the
// people it works for and what share of its week each may use. 「设置」:
// what is set on the login itself. A login that assists me shows me all of
// that where I was given no limit, and lets me set the others' shares;
// where I was given one I see my own part alone. Everyone sees what the
// week is expected to hold and the share they were given of it.

import { t } from "../labels";
import { keepUsageDisplay } from "../app/usage/login-page";
import { copyLabel } from "./clipboard";
import { callsView } from "./calls";
import { assist } from "./assistance";
import { RETENTION_DAYS, type RetentionAnswer } from "../world/retention";
import { glyph } from "../conversation/glyphs";
import { bars, calendar, INKS, punch, readout, rise, type Column } from "./charts";
import {
  admin,
  byId,
  byTokens,
  daysKeptAt,
  daysOf,
  forget,
  deeds,
  expectOf,
  FABLE_TIMES,
  familyName,
  gapTold,
  grantsOf,
  pinned,
  plateOf,
  planNames,
  splitNames,
  usable,
  whenArrived,
  type Days,
  type Login,
  unread,
  type PlanLabel,
  type Series,
  type Split,
} from "./data";
import { agoSaid, count, dated, dollars, tokens, whole } from "./format";
import { allotted, fableSaid, lentSpent, modelWindows, official, reckoned } from "./home";
import { rule } from "./marks";
import { draw, linkOf, on, say, state, type Tab } from "./state";
import { retry, stale, status } from "./inventory";
import { chevron, choices, escape, familyMark, figure, machineOf, menu, toggle } from "./ui";
import { autoRow, pausedMark, pausedSaid, riskView, usePaused } from "./risk-tab";
import "./login.css";
import "./layout.css";
import { waitingInline } from "../app/waiting";

const current = (): Login | undefined => byId.get((state.place as { id: string }).id);
const shared = (login: Login) => grantsOf(login).length > 0 && !login.lent;

/** Said where what a page wants has not come, or could not be had. */
const waiting = (what: string | Error) =>
  what instanceof Error ? `<div class="lg-body lg-empty"><p>${t("读取失败","Could not load this login")}</p><p class="lg-soft" title="${escape(what.message)}">${escape(what.message.slice(0, 120))}</p></div>` : `<div class="lg-body lg-empty"><p class="lg-soft">${escape(what)}</p></div>`;

export function loginPage(): string {
  const login = current();
  if (!login) return `<div class="lg-page"><header class="lg-head lg-head-login"><a class="lg-back" href="${linkOf({ kind: "quota" })}" aria-label="${t("返回","Back")}" title="${t("返回智能体","Back to agents")}">${glyph("back", 18)}</a></header>${waiting(unread ? t("正在读取登录…","Loading login…") : t("该登录不在列表中", "This login is no longer listed"))}</div>`;
  // One who manages it with its owner sets the shares; one it assists, as
  // anyone who uses it, sets compacting their own idle conversations, and
  // nothing else of it.
  // One who holds its machine pauses its uses and reads what was sealed on
  // it (`risk-tab.ts`).
  // An Antigravity login assists no one and is never paused.
  const lends = login.family !== "antigravity";
  const en = document.documentElement.lang === "en";
  const risk: [Tab, string][] = login.holds && lends ? [["risk", en ? "Safety" : "风控"]] : [];
  const assists: [Tab, string][] = lends && (!login.lent || login.lent.manages) ? [["assist", en ? "Access" : "协助"]] : [];
  const tabs: [Tab, string][] = [["usage", en ? "Usage" : "用量"], ["calls", en ? "Calls" : "调用"], ...assists, ...risk, ["settings", en ? "Settings" : "设置"]];
  const wanted = (state.place as { tab: Tab }).tab;
  const tab = tabs.some(([id]) => id === wanted) ? wanted : "usage";
  const device = machineOf(login);
  const readOnly = stale(device, login);
  const currentState = status(device, login);
  // Existing grants belong to the hub and remain editable when a
  // computer is down. Host settings and pause controls need that computer.
  const body = readOnly && (tab === "settings" || tab === "risk")
    ? waiting(t("恢复连接并确认登录信息后可继续操作", "Waiting for current login details before making changes"))
    : tab === "usage" ? usage(login) : tab === "calls" ? callsView(login) : tab === "assist" ? assist(login, readOnly) : tab === "risk" ? riskView(login) : settings(login);
  const plan = login.plan ? `　${escape(login.plan)}` : "";
  // The reader's own use paused, no conversation begins on it: its head says
  // so where the way to begin one stands.
  const paused = usePaused(login);
  return `<div class="lg-page">
    <header class="lg-head lg-head-login">
      <a class="lg-back" href="${linkOf({ kind: "quota" })}" aria-label="${en ? "Back" : "返回"}" title="${en ? "Back to agents" : "返回智能体"}">${glyph("back", 18)}</a>
      <span class="lg-head-mark">${familyMark(login, 28)}</span>
      <div class="lg-ident"><h1 class="lg-title">${escape(login.who)}</h1><p>${escape(familyName(login.family))}　${escape(login.machine)}${currentState ? `　${escape(currentState)}` : plan}${login.token ? (en ? "　Token" : "　长期令牌") : ""}${login.lent ? `${en ? "　From " : "　来自 "}${escape(login.lent.by)}` : ""}</p></div>
      <div class="segmented">${tabs.map(([id, name]) => `<button type="button" class="segment${id === tab ? " chosen" : ""}" aria-label="${name}" data-login-tab="${id}" aria-pressed="${id === tab}" data-go="${linkOf({ kind: "login", id: login.id, tab: id })}">${id === "settings" || id === "risk" ? glyph(id === "risk" ? "shield" : "tune",18) : ""}<span>${name}</span></button>`).join("")}</div>
      <span class="lg-head-end">${readOnly ? retry(device) : paused ? pausedMark(t("已暂停", "Paused"), pausedSaid(paused)) : `<button type="button" class="lg-go" data-act="new-talk" data-id="${escape(login.id)}">${glyph("plus", 14)}${t("新对话", "New chat")}</button>`}</span>
    </header>
    ${body}
  </div>`;
}

// ---- 用量

/** Preserve token-only views for unmetered logins. */
const unitNow = (): "quota" | "tokens" => (byTokens(current()) ? "tokens" : state.unit);
/** An amount in the unit drawn. */
const amount = (value: number) => (unitNow() === "tokens" ? tokens(value) : dollars(value));

/** The ways this login's usage can be split, as its ledger tells them. */
const splitsOf = (login: Login, days: Days) => (Object.keys(days.parts[unitNow()]) as Split[]).filter((way) => way !== "person" || shared(login));

/** What is drawn: the whole, or its parts by what it is split by. */
function series(login: Login, days: Days): Series {
  const parts = state.split === "none" || !splitsOf(login, days).includes(state.split) ? null : days.parts[unitNow()][state.split];
  return parts ?? { names: [t("用量", "Usage")], values: [days.total[unitNow()]] };
}

/** What the week is expected to hold and how far its figure may stand from
 *  it, as everyone a login works for is told. */
const expectSaid = (login: Login) => `${t("预期周额度","Expected per week")} ${whole(expectOf(login).base)}　±${expectOf(login).swing}%`;

/** A group of the page's large figures under its own name. */
const group = (name: string, said: string, cells: string[], more = "") => {
  const drawn = cells.filter(Boolean);
  return drawn.length ? `<section class="lg-group${more}"><header class="lg-group-head"><h2>${name}</h2><small>${said}</small></header><div class="lg-now" data-count="${drawn.length}">${drawn.join("")}</div></section>` : "";
};
const big = (name: string, cell: string, said = "") => (cell ? `<div class="lg-big"><h3${said ? ` title="${said}"` : ""}>${name}</h3>${cell}</div>` : "");

/** The top of 「用量」. One who sees the login whole: the account's own
 *  quota as its vendor reads it, in its own place, with whatever the vendor
 *  gives and nothing reckoned; then what the ledger reckons of the week.
 *  One given a limit: their own part, the share it is, and what the week
 *  is expected to hold. */
function nowOf(login: Login): string {
  if (login.codexApi) return group("API", t("按 Codex 报告的 token 数记录，费用请查服务商账单。","Token counts from Codex. See the provider’s bill for charges."), []);
  const lent = login.lent;
  const days = usable(daysOf(login));
  if ((login.family === "claude" || login.codexBudget) && lent && !lent.manages) {
    const [week, fable] = allotted(login, 20);
    return group(t("我的额度", "My allowance"), `${t("来自","From")} ${escape(lent.by)}　${lent.until ? `${t("至","Until")} ${escape(lent.until)}` : t("不限期", "No expiry")}`, [
      big(t("份额", "Share"), figure(`${lent.limit ?? 100}%`, expectSaid(login)), t("每周开始时按上周读数与账本定出本周周额度，只在预期值的波动幅度内变动；本人额度为其份额", "Your share of the weekly allowance, estimated from last week’s readings and usage within the configured range.")),
      big(t("本周", "This week"), week!),
      login.codexBudget ? "" : big(`<span title="${fableSaid()}">Fable</span>`, fable ?? ""),
    ]);
  }
  if (login.family === "antigravity") {
    const note = [login.readAt, t("读数来自此登录目录，官方未提供账号标识", "Read from this login directory. Account identity unavailable.")].filter(Boolean).join("　");
    return group(t("模型组额度", "Model group limits"), escape(note), modelWindows(login, 20).map(({ name, cell }) => big(name, cell)), " lg-model-groups");
  }
  const [five, week] = official(login, 20);
  const read = login.readAt ? escape(login.readAt) : "";
  const real = group(t("官方额度", "Reported limits"), read, [big(t("5 小时", "5 hours"), five), big(t("7 天", "7 days"), week), login.credits ? big(t("余额", "Balance"), figure(escape(login.credits), "")) : ""]);
  if (byTokens(login)) return real;
  const [spent, fable] = reckoned(login, 20);
  const gap = days && login.week && !login.week.reset && gapTold(days.gap, login.week.used) ? days.gap : 0;
  const told = gap
    ? `　<span class="lg-caution" title="${gap > 0 ? t("可能来自官方 app、网页或其他设备，也可能是本周用法更耗额度", "This can include usage in the official app, on the web or on another device.") : t("可能是厂商重置了额度", "The provider may have reset the allowance.")}">${t(`官方读数${gap > 0 ? "高于" : "低于"}账本 ${Math.abs(Math.round(gap))} 点`,`Provider ${Math.abs(Math.round(gap))} pp ${gap > 0 ? "above" : "below"} estimate`)}</span>`
    : "";
  const extra = days?.weekCredits ? `　${document.documentElement.lang === "en" ? "Fast mode credits this week" : "本周快速模式额外用量"} ${dollars(days.weekCredits)}` : "";
  const spentByMe = lent && lentSpent(login);
  const mine = lent && spentByMe ? `　${t("本人已用","Your usage")} ${whole(spentByMe.week)}${lent.limit === null ? "" : ` / ${whole((plateOf(login) * lent.limit) / 100)}`}` : "";
  return (
    real +
    group(t("推算", "Estimates"), `${login.codexBudget ? t("订阅额度折算，非实际费用", "Subscription estimate, not a charge") : ""}${mine}${extra}${told}`, [big(t("周额度", "Weekly allowance"), figure(whole(plateOf(login)), expectSaid(login)), t("每周开始时按上周读数与账本定出，只在预期值的波动幅度内变动", "Estimated from last week’s readings and usage within the configured range.")), big(t("本周已用", "Used this week"), spent), login.codexBudget ? "" : big(`<span title="${fableSaid()}">Fable</span>`, fable)], " lg-reckoned")
  );
}

/** Each reading of a login's days, by when it came: the page's chart says
 *  which it draws, so a new reading draws the page again though nothing of
 *  its words changed. */
const readings = new WeakMap<object, number>();
let read = 0;
function readingOf(days: object): number {
  let at = readings.get(days);
  if (at === undefined) {
    at = ++read;
    readings.set(days, at);
  }
  return at;
}

function usage(login: Login): string {
  const fetched = daysOf(login);
  const days = usable(fetched);
  const keptAt = days ? daysKeptAt(login) : null;
  const aged = keptAt === null ? "" : `<p role="status" class="lg-soft lg-aged">${t("正在刷新，上次读取于","Refreshing. Last read")} ${agoSaid(keptAt, Date.now())}</p>`;
  const kinds: [typeof state.chart, string][] = [["days", t("按日", "Days")], ["weeks", t("按周", "Weeks")], ["year", t("全年", "Year")], ["hours", t("时段", "Hours")]];
  const splits = days && (state.chart === "days" || state.chart === "weeks") ? splitsOf(login, days) : [];
  const split = splits.length > 0 && state.split !== "none" && splits.includes(state.split);
  const stats = days
    ? `<header class="lg-stats-head">
        <div class="ledger-switch">${kinds.map(([id, name]) => `<button type="button" class="${id === state.chart ? "current" : ""}" data-act="chart" data-value="${id}">${name}</button>`).join("")}</div>
        <span class="lg-head-end">
          ${splits.length ? `<button type="button" class="lg-field"${split ? " data-set" : ""} data-act="split">${split ? `${t("按","By ")}${splitNames[state.split as Split]}` : t("分组", "Group by")}${chevron()}</button>` : ""}
          ${state.chart === "hours" || byTokens(login) ? "" : `<div class="ledger-switch small"><button type="button" class="${state.unit === "quota" ? "current" : ""}" data-act="unit" data-value="quota" title="${login.codexBudget ? t("按型号、缓存和速度折算", "Estimated by model, cache and speed") : t("按 API 价和 Fable 倍率折算", "Based on API price and Fable multiplier")}">${t("额度","Quota")}</button><button type="button" class="${state.unit === "tokens" ? "current" : ""}" data-act="unit" data-value="tokens">token</button></div>`}
        </span>
      </header>
      ${aged}
      <div class="lg-stats-body" data-kind="${split ? "split" : state.chart}"><div class="lg-chart" data-chart="${readingOf(days)}"></div>${split ? legend(login, days) : ""}</div>
      ${figures(days)}`
    : `<p class="lg-soft lg-wait">${fetched instanceof Error ? `${t("用量读取失败","Could not load usage")}<br>${escape(fetched.message.slice(0, 120))} <button type="button" class="text-button" data-act="retry-usage">${t("重试", "Retry")}</button>` : waitingInline(t(`正在读取 ${login.machine} 的用量记录`, `Loading usage records from ${login.machine}`))}</p>`;
  return `<div class="lg-body lg-sheet lg-usage-sheet">
    <div class="lg-current-week">${nowOf(login)}</div>
    ${rule(2)}
    <section class="lg-stats">${stats}</section>
  </div>`;
}

const SHOWN_DAYS = 30;
const SHOWN_WEEKS = 12;
const weekdays = [t("周一", "Mon"), t("周二", "Tue"), t("周三", "Wed"), t("周四", "Thu"), t("周五", "Fri"), t("周六", "Sat"), t("周日", "Sun")];

/** The days of each of the last weeks, the oldest first. */
function weeksOf(days: Days): number[][] {
  const last = days.dates.length - 1;
  return Array.from({ length: SHOWN_WEEKS }, (_, back) => {
    const end = last - (SHOWN_WEEKS - 1 - back) * 7;
    return Array.from({ length: 7 }, (_, day) => end - 6 + day).filter((index) => index >= 0);
  });
}

function legend(login: Login, days: Days): string {
  const { names, values } = series(login, days);
  const span = state.chart === "days" ? SHOWN_DAYS : SHOWN_WEEKS * 7;
  const sums = values.map((of) => of.slice(-span).reduce((sum, value) => sum + value, 0));
  const all = sums.reduce((sum, value) => sum + value, 0) || 1;
  return `<ul class="lg-legend">${names.map((name, index) => `<li><i style="background:${INKS[Math.min(index, INKS.length - 1)]}"></i><span>${escape(name)}</span><b>${amount(sums[index]!)}</b><small>${Math.round((sums[index]! / all) * 100)}%</small></li>`).join("")}</ul>`;
}

function figures(days: Days): string {
  const { dates, hours } = days;
  const total = days.total[unitNow()];
  const figure = (name: string, value: string, more = "") => `<div><dt>${name}</dt><dd>${value}${more ? `<small>${more}</small>` : ""}</dd></div>`;
  let shown = "";
  if (state.chart === "days") {
    const of = total.slice(-SHOWN_DAYS);
    const most = of.indexOf(Math.max(...of));
    const sum = of.reduce((a, b) => a + b, 0);
    shown = figure(t("近 30 天", "Last 30 days"), amount(sum)) + figure(t("日均", "Daily average"), amount(sum / SHOWN_DAYS)) + (most >= 0 && of[most]! > 0 ? figure(t("单日最高", "Peak day"), amount(of[most]!), dated(dates[dates.length - of.length + most]!, false)) : "");
  } else if (state.chart === "weeks") {
    const sums = weeksOf(days).map((week) => week.reduce((sum, day) => sum + total[day]!, 0));
    shown = figure(t("本周", "This week"), amount(sums[sums.length - 1] ?? 0)) + figure(t("上周", "Last week"), amount(sums[sums.length - 2] ?? 0)) + figure(t("周均", "Weekly average"), amount(sums.reduce((a, b) => a + b, 0) / Math.max(sums.length, 1)));
  } else if (state.chart === "year") {
    let run = 0;
    let longest = 0;
    for (const value of total) {
      run = value > 0 ? run + 1 : 0;
      longest = Math.max(longest, run);
    }
    shown = figure(t("近一年", "Last year"), amount(total.reduce((a, b) => a + b, 0))) + figure(t("使用天数", "Days active"), `${total.filter((value) => value > 0).length} ${t("天","days")}`) + figure(t("最长连续", "Longest streak"), `${longest} ${t("天","days")}`);
  } else {
    const all = hours.flat().reduce((a, b) => a + b, 0) || 1;
    const part = (from: number, to: number) => `${Math.round((hours.reduce((sum, day) => sum + day.slice(from, to).reduce((a, b) => a + b, 0), 0) / all) * 100)}%`;
    const most = Math.max(...hours.flat());
    const weekday = hours.findIndex((day) => day.includes(most));
    shown = (most > 0 ? figure(t("高峰时段", "Peak hour"), `${weekdays[weekday]} ${hours[weekday]!.indexOf(most)}${t(" 点",":00")}`) : "") + figure(t("0–6 点占比", "00–06 share"), part(0, 6)) + figure(t("9–18 点占比", "09–18 share"), part(9, 18), t("近 90 天", "Last 90 days"));
  }
  return `<dl class="lg-figures">${shown}</dl>`;
}

/** Whether the chart drawn next comes onto the page, as one just changed
 *  does, and not only stands there again. */
let coming = false;

/** Draws the page's chart at the width it has; `arriving`, its marks come
 *  onto the page. */
export function fillCharts(root: HTMLElement, arriving = false): void {
  const holder = root.querySelector<HTMLElement>("[data-chart]");
  const login = current();
  if (!holder || state.place.kind !== "login" || !login) return;
  const days = usable(daysOf(login));
  if (!days) return;
  const comes = arriving || coming;
  coming = false;
  const width = Math.max(240, Math.floor(holder.clientWidth));
  const { dates, hours } = days;
  const total = days.total[unitNow()];
  const { values } = series(login, days);
  /** What a column over these days says, and what each of its parts is. */
  const said = (title: string, at: number[]) => {
    const each = values.map((of) => at.reduce((sum, day) => sum + of[day]!, 0));
    return { said: `${title}　${amount(each.reduce((a, b) => a + b, 0))}`, ...(each.length > 1 ? { parts: each.map(amount) } : {}) };
  };
  const axis = (value: number) => (unitNow() === "tokens" ? tokens(value) : `$${count(value)}`);
  if (state.chart === "days") {
    const from = Math.max(0, dates.length - SHOWN_DAYS);
    const columns: Column[] = Array.from({ length: dates.length - from }, (_, index) => {
      const date = dates[from + index]!;
      return { values: values.map((of) => of[from + index]!), ...said(dated(date), [from + index]), ...(date.getDay() === 1 ? { tick: `${date.getMonth() + 1}/${date.getDate()}` } : {}) };
    });
    holder.innerHTML = bars(`${login.id}-days-${state.split}-${unitNow()}`, columns, width, 280, axis);
  } else if (state.chart === "weeks") {
    const columns: Column[] = weeksOf(days)
      .filter((week) => week.length)
      .map((week) => {
        const start = dates[week[0]!]!;
        return { values: values.map((of) => week.reduce((sum, day) => sum + of[day]!, 0)), ...said(t(`${dated(start, false)} 起一周`,`Week of ${dated(start, false)}`), week), tick: `${start.getMonth() + 1}/${start.getDate()}` };
      });
    holder.innerHTML = bars(`${login.id}-weeks-${state.split}-${unitNow()}`, columns, width, 280, axis);
  } else if (state.chart === "year") {
    holder.innerHTML = calendar(login.id, dates, total, width, (index) => `${dated(dates[index]!)}　${total[index]! > 0 ? amount(total[index]!) : t("无用量", "No usage")}`);
  } else {
    holder.innerHTML = punch(login.id, hours, width, (weekday, hour) => `${weekdays[weekday]} ${hour}${t(" 点",":00")}　${days.hoursAre === "requests" ? `${count(hours[weekday]![hour]!)} ${t("次请求","requests")}` : days.hoursAre === "tokens" ? tokens(hours[weekday]![hour]!) : dollars(hours[weekday]![hour]!)}`);
  }
  readout(holder, root.querySelector<HTMLElement>(".lg-legend"));
  if (comes) rise(holder);
}

/** Draws the page again with its chart changed: the new chart's marks come
 *  onto the page, and nothing else moves. */
function turned(): void {
  coming = true;
  draw();
}
// What was fetched comes in: a usage drawn for the first time rises.
whenArrived((key) => {
  const login = current();
  if (login && key === `days:${login.id}` && state.place.kind === "login" && state.place.tab === "usage") coming = true;
  draw();
});
on("retry-usage", () => {
  const login = current();
  if (!login) return;
  forget(login);
  draw();
});
on("chart", (button) => {
  state.chart = button.dataset.value as typeof state.chart;
  keepUsageDisplay(state);
  turned();
});
on("unit", (button) => {
  state.unit = button.dataset.value as typeof state.unit;
  keepUsageDisplay(state);
  turned();
});
on("split", (anchor) => {
  const login = current();
  const days = login && usable(daysOf(login));
  if (!login || !days) return;
  const ways = splitsOf(login, days);
  menu.open(anchor, t("分组", "Group by"), [{ act: "none", label: t("不分组", "No grouping"), checked: state.split === "none" }, { rule: true as const }, ...ways.map((way) => ({ act: way, label: `${t("按","By ")}${splitNames[way]}`, checked: way === state.split }))], (way) => {
    state.split = way as Split | "none";
    turned();
  });
});

// ---- 设置

/** What a login's week is reckoned by, in a line: this week's figure and
 *  what its owner expects; and, where the last weeks all came to one side
 *  of its reach, that what is expected wants a look. */
function expectLine(login: Login, weeks: number[]): string {
  const expect = expectOf(login);
  const side = pinned(weeks, expect);
  return `${t("本周","Week")} ${whole(plateOf(login))}　${t("预期","Expected")} ${whole(expect.base)} ±${expect.swing}%${side ? `　<span class="lg-caution">${t("近两周","Last two weeks ")}${side === "low" ? t("低于下沿", "below range") : t("高于上沿", "above range")}</span>` : ""}`;
}

const planChoices: [PlanLabel | "none", string][] = [["none", t("未设置", "Not set")], ["pro", planNames.pro], ["max", planNames.max], ["ultra", planNames.ultra], ["free", planNames.free]];

function settings(login: Login): string {
  const set = (name: string, said: string, control: string, more = "") => `<div class="lg-set"><div class="lg-set-what"><b>${name}</b><small>${said}</small></div>${control ? `<div class="lg-set-end">${control}</div>` : ""}${more}</div>`;
  const id = escape(login.id);
  const word = (act: string, text: string, danger = false) => `<button type="button" class="lg-word${danger ? " lg-danger" : ""}" data-act="${act}" data-id="${id}">${text}</button>`;
  // A recipient's settings have no history controls.
  const days = !login.lent ? usable(daysOf(login)) : null;
  const resets = days?.resets ?? null;
  const history = resets?.length
    ? `<div class="lg-item${state.editing === "resets" ? " open" : ""}"><div class="lg-fold"><div class="lg-fold-inner"><ul class="lg-resets">${resets.map((reset) => `<li><span>${escape(reset.at)}</span><span class="lg-soft">${escape(reset.how)}</span><span class="lg-soft">${reset.from}% → ${reset.to}%</span><span>${reset.undo ? `<button type="button" class="lg-word" data-act="undo-reset" data-id="${id}">${t("撤回","Undo")}</button>` : ""}</span></li>`).join("")}</ul></div></div></div>`
    : "";
  const claude = login.family === "claude";
  const models = login.models?.length ? login.models.join(t("、",", ")) : t("尚未读取", "Not read yet");
  const plan = login.token
    ? admin
      ? set(t("套餐", "Plan"), t("长期令牌不提供套餐，由管理员设置显示", "An administrator can label the plan for this token."), choices("plan", planChoices, login.planSet ?? "none", `data-id="${id}"`))
      : set(t("套餐", "Plan"), login.planSet ? `${planNames[login.planSet]}　${t("由管理员设置","Set by an administrator")}` : t("长期令牌不提供套餐", "Long-lived tokens do not report a plan."), "")
    : login.codexApi
      ? set(t("接入方式", "Connection"), "Codex API", "")
    : login.plan
      ? set(t("套餐", "Plan"), `${escape(login.plan)}　${t("由", "Reported by")} ${escape(familyName(login.family))}${t(" 报告", "")}`, "")
      : "";
  // Idle compaction is the World's own, whatever became of what attaching wrote.
  const compacts = login.standing !== "found" && (login.family === "claude" || login.family === "codex");
  const idle = `${compacts ? set(t("闲置自动压缩", "Compact when idle"), t("对话闲置够久后自动执行一次 /compact，只对你自己的对话生效", "Run /compact after inactivity in your own conversations."), toggle("idle-on", !!login.idle?.on, "", `data-id="${id}" aria-label="${t("闲置自动压缩","Compact when idle")}"`)) : ""}
    ${compacts && login.idle?.on ? set(t("压缩条件", "When to compact"), t(`闲置 ${login.idle.after_minutes} 分钟后，上下文至少 ${tenThousands(login.idle.min_tokens)}`, `Idle for ${login.idle.after_minutes} min with at least ${tokens(login.idle.min_tokens)} tokens`), word("idle-edit", t("编辑","Edit"))) : ""}`;
  // One it assists is told of their own pause here too, in a sentence.
  const paused = login.holds ? undefined : usePaused(login);
  if (login.lent) return `<div class="lg-body lg-sheet"><div class="lg-sets">${idle}${retentionRow(login, set)}${paused ? set(t("暂停", "Pause"), pausedSaid(paused), "") : ""}</div></div>`;
  return `<div class="lg-body lg-sheet"><div class="lg-sets">
    ${set(t("工作台", "Workbench"), t("在 Fastctx 中对话，记录用量与额度", "Use Fastctx conversations and track usage and limits."), toggle("bench", login.workbench, "", `data-id="${id}" aria-label="${t("工作台","Workbench")}"`))}
    ${set(t("接入", "Connection"), login.drift ? `${t("已接入","Connected")}　<span class="lg-caution">${escape(login.drift)}</span>` : t("已接入 Fastctx", "Connected to Fastctx"), `${login.drift ? word("attach", t("更新接入","Update")) : ""}${word("detach", t("移除","Remove"), true)}`)}
    ${plan}
    ${claude ? set(t("模型", "Models"), `${escape(models)}${login.modelsChanged ? t("　已修改", " (edited)") : ""}`, word("models", t("编辑","Edit"))) : login.family === "codex" ? set(t("自动命名对话", "Automatic titles"), t("为新对话生成标题，计一次请求", "Use one request to name each new conversation."), toggle("auto-title", login.autoTitle ?? true, "", `data-id="${id}" aria-label="${t("自动命名对话","Automatic titles")}"`)) : ""}
    ${idle}
    ${paused ? set(t("暂停", "Pause"), pausedSaid(paused), "") : ""}
    ${autoRow(login, set)}
    ${claude || login.codexBudget ? set(t("周额度", "Weekly allowance"), expectLine(login, (days?.weeks ?? []).map((week) => week.value)), word("expect", t("编辑","Edit"))) : ""}
    ${login.codexBudget ? set(t("额度折算", "Usage estimate"), t("按 LiteLLM 收录的标准 API 价折算，6.3 Astra ×1，其他型号 ×3。另计加速倍率，仅用于分配订阅额度。", "LiteLLM standard API rates ×1 for 6.3 Astra, ×3 for other models. Speed factors apply. Used only to allocate subscription usage."), "") : claude ? set(t("Fable 倍率", "Fable multiplier"), `× ${FABLE_TIMES}　${t("其他型号按 API 价计","Other models use API prices")}`, "") : login.family === "antigravity" ? set(t("计量", "Billing"), t("只记 Antigravity 自己报的用量，不估价", "Reported usage only. Antigravity does not provide prices."), "") : set(t("计量", "Billing"), t("按 Codex 报告的 token 数计量", "Token counts reported by Codex."), "")}
    ${claude || login.codexBudget ? set(t("重置用量", "Reset usage"), t("按厂商实际重置的比例调整本周用量", "Adjust this week’s usage after a full or partial provider reset."), word("reset-usage", t("重置","Reset"))) : ""}
    ${resets ? `<div class="lg-set lg-set-fold"><div class="lg-set-what"><b>${t("重置记录","Resets")}</b><small>${resets[0] ? `${t("最近","Latest")} ${escape(resets[0].at)}　${escape(resets[0].how)}` : t("暂无记录", "No records")}</small></div><span class="lg-set-end">${resets.length ? `<button type="button" class="lg-word" data-act="show-resets">${state.editing === "resets" ? t("收起", "Hide") : t("查看", "View")}</button>` : ""}</span>${history}</div>` : ""}
    ${login.codexApi ? "" : set(t("额度读数", "Reported limits"), login.readAt ? `${t("最近读取","Last read")} ${escape(login.readAt)}` : t("尚未读取", "Not read yet"), word("reread", t("重新读取","Refresh")))}
    ${login.family === "antigravity" ? set(t("Google 账号", "Google account"), t("更换账号会影响本机同一用户的所有 Antigravity 登录。凭据由系统保存。", "Switching accounts affects every Antigravity login for this user on this computer. The system stores the credentials."), word("sign-in", t("登录…","Sign in…"))) : ""}
    ${set(t("目录", "Folder"), escape(login.dir), word("copy-dir", t("复制","Copy")))}
    ${login.program ? set(t("程序", "Program"), escape(login.program), "") : ""}
  </div></div>`;
}

on("show-resets", (button) => {
  const item = button.closest(".lg-set")!.querySelector(".lg-item");
  if (!item) return;
  const open = item.classList.toggle("open");
  state.editing = open ? "resets" : null;
  button.textContent = open ? t("收起", "Hide") : t("查看", "View");
});
on("copy-dir", (button) => {
  const login = current();
  if (!login) return;
  void copyLabel(login.dir).then((copied) => {
    if (!copied || !button.isConnected) return;
    button.textContent = t("已复制", "Copied");
    window.setTimeout(() => (button.textContent = t("复制", "Copy")), 1600);
  });
});
on("reread", () => {
  const login = current();
  if (login && deeds) deeds.reread(login);
  else say(t("已请求重新读取额度", "Refreshing limits"));
});
on("sign-in", () => {
  const login = current();
  if (login && deeds?.signIn) deeds.signIn(login);
  else say(t("登录（样品未实现）", "Sign-in is unavailable in the preview"));
});
/** A switch on the login that the World keeps: flipped at once, put back
 *  where the World did not take it. */
function flip(button: HTMLElement, keep: (login: Login, on: boolean) => Promise<void>): void {
  const login = current();
  const on = button.getAttribute("aria-checked") !== "true";
  button.setAttribute("aria-checked", String(on));
  if (!login || !deeds) return;
  keep(login, on).catch((error: unknown) => {
    button.setAttribute("aria-checked", String(!on));
    say(error instanceof Error ? error.message : t("更改失败", "Change failed"));
  });
}
on("auto-title", (button) => flip(button, (login, on) => deeds!.autoTitle(login, on)));
on("idle-on", (button) => flip(button, (login, on) => deeds!.idleOn(login, on)));
on("idle-edit", () => {
  const login = current();
  if (login && deeds) deeds.idle(login);
  else say(t("压缩条件（样品未实现）", "Compaction options are unavailable in the preview"));
});

// ---- 对话保留（受协助的人看主人定的上限，给自己设得更短）

/** What each lent login's machine answered of how long it keeps the reader's
 *  idle conversations, or that it is being asked, or why it could not be. */
const retained = new Map<string, RetentionAnswer | "asking" | { failed: string }>();

function retentionRow(login: Login, set: (name: string, said: string, control: string) => string): string {
  if (!deeds?.retention) return "";
  const kept = retained.get(login.id);
  if (kept === undefined) {
    retained.set(login.id, "asking");
    void deeds.retention(login).then(
      (answer) => (retained.set(login.id, answer), draw()),
      (error: unknown) => (retained.set(login.id, { failed: error instanceof Error ? error.message : String(error) }), draw()),
    );
  }
  if (kept === undefined || kept === "asking") return set(t("对话保留", "Retention"), t("读取中…", "Loading…"), "");
  if ("failed" in kept) return set(t("对话保留", "Retention"), `${t("读取失败","Could not load retention")} ${escape(kept.failed)}`, "");
  const ceiling = kept.rule.assisted_days;
  const mine = kept.rule.accounts?.[0]?.days;
  const soon = kept.conversations.filter((one) => one.at && Date.parse(one.at) <= Date.now() + 7 * 86_400_000).length;
  const said = [
    ceiling ? t(`主人设定闲置 ${ceiling} 天后删除对话`, `The owner deletes conversations after ${ceiling} days of inactivity`) : t("主人没有设定保留期", "The owner has not set a retention period"),
    mine ? t(`你设定 ${mine} 天`, `Your setting is ${mine} days`) : "",
    soon ? t(`${soon} 段将在 7 天内到期`, `${soon} expiring within 7 days`) : "",
  ].filter(Boolean).join("　");
  const days = RETENTION_DAYS.filter((n) => ceiling === undefined || n <= ceiling);
  const control = choices("rt-mine", [["none", ceiling ? t("跟随主人", "Use owner’s setting") : t("不删除", "Keep")], ...days.map((n): [string, string] => [String(n), `${n} ${t("天","days")}`])], mine ? String(mine) : "none", `data-id="${escape(login.id)}"`);
  return set(t("对话保留", "Retention"), said, control);
}

on("rt-mine", (button) => {
  const login = current();
  if (!login || !deeds?.retention) return;
  const days = button.dataset.value === "none" || !button.dataset.value ? null : Number(button.dataset.value);
  void deeds.retention(login, days).then(
    (answer) => (retained.set(login.id, answer), draw()),
    (error: unknown) => say(error instanceof Error ? error.message : t("更改失败", "Change failed")),
  );
});

/** Tokens in tens of thousands, as the page writes context. */
function tenThousands(tokens: number): string {
  return `${Number((tokens / 10_000).toFixed(1))} 万`;
}
on("plan", (button) => {
  const login = current();
  if (!login) return;
  const plan = button.dataset.value === "none" ? null : (button.dataset.value as PlanLabel);
  if (deeds) void deeds.plan(login, plan).then(() => draw());
  else {
    login.planSet = plan;
    login.plan = plan ? planNames[plan] : null;
    draw();
  }
});
