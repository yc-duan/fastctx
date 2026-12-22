// The agents' first page, in its two views. 「额度」: the logins one works
// with, whichever machine each is on, under the agent each is a login of,
// with how full their windows are, in percent and in quota dollars; then
// the logins of others that assist me. 「接入」: one machine's agents and
// the logins found there, each line's plug saying whether Fastctx is
// connected to it.

import { connection, toolbar } from "./connect";
import { selected } from "./machines";
import { t } from "../labels";
import { agentGlyph, glyph } from "../conversation/glyphs";
import { waiting } from "../app/waiting";
import { status, retry, stale } from "./inventory";
import { daysOf, deeds, FABLE_LINE, familyName, knownDays, logins, machines, NOW, plateOf, unread, usable, type Login } from "./data";
import { resetsSaid, whole } from "./format";
import { rule } from "./marks";
import { pausedCount, pausedMark, pausedSaid, usePaused } from "./risk-tab";
import { linkOf, on, say, state } from "./state";
import { escape, gauge, machineOf } from "./ui";

export function homePage(): string {
  const machine = selected();
  const limits = (deeds?.showLimits?.() ?? true) && (logins.some((login) => login.workbench || login.lent) ||
    machines.some((device) => device.loading || !!device.silent || device.partial));
  const attach = state.place.kind === "attach" || !limits;
  const tab = (active: boolean, url: string, text: string) =>
    `<button type="button" class="segment${active ? " chosen" : ""}" aria-pressed="${active}" data-go="${escape(url)}">${text}</button>`;
  const switcher = !unread && limits && machine ? `<div class="segmented">
    ${tab(attach,linkOf({kind:"attach",machine:machine.id}), t("接入","Connect"))}
    ${tab(!attach,linkOf({kind:"quota"}),t("额度","Limits"))}</div>` : "";
  const content = unread ? `<div class="lg-body lg-sheet">${waiting({label:t("正在读取","Loading"),shape:"rows",rows:4})}</div>`
    : attach ? connection(machine) : quotaBody();
  return `<div class="lg-page lg-headed">
    <header class="page-head lg-head at-head">
      <div class="page-head-title"><h1 class="page-title">${t("智能体","Agents")}</h1></div>
    </header>
    <div class="lg-section-nav">${unread ? '<span class="lg-wait-switch" aria-hidden="true"></span>' : switcher}
      ${attach && !unread && (machine || state.machine) ? toolbar(machine) : ""}
    </div>${content}
  </div>`;
}

/** Whether the reader sees the whole Claude ledger estimate. */
const seesWhole = (login: Login) => !login.lent || !!login.lent.manages;
/** Fable's part of a login's week, of a hundred: as the World says, or as
 *  its usage reckons it once fetched, where its machine told none. */
export function fablePart(login: Login): number | undefined {
  if (login.weekEnds && login.weekEnds <= NOW) return undefined;
  if (login.fable !== undefined) return login.fable;
  if (login.family !== "claude" || !seesWhole(login) || login.ledgerTold) return undefined;
  const days = knownDays(login);
  if (!days) return undefined;
  return (days.people.reduce((sum, one) => sum + one.fable, 0) / plateOf(login)) * 100;
}
export const fableSaid = () => t("Fable 上限为每周额度的一半，按账本推算。用尽后仍可使用其他型号。","Fable is limited to half the weekly allowance, estimated from usage. Other models remain available.");
/** So much of so much, in whole dollars. */
export const money = (percent: number, of: number) => `${whole((percent / 100) * of)} / ${whole(of)}`;
/** When a window starts over, as its bar says it. */
const startsOver = (reading: { resets: string; reset?: boolean }) => (reading.reset ? t("已重置","Reset") : reading.resets ? t(`${reading.resets}重置`,`Resets in ${reading.resets}`) : "");
/** When a login's week starts over, as the vendor's reading says it: its
 *  window where the reader is given the login's windows, else the end of
 *  the week its usage is reckoned by — the same reading, told to one given
 *  a share too. */
function weekStartsOver(login: Login): string {
  if (login.week) return startsOver(login.week);
  // What the login's machine told with the login, where it told it; else
  // its usage, fetched.
  const told = login.lent?.told ? login.lent : login.ledgerTold ? { ends: login.weekEnds } : null;
  const at = told ? told.ends : knownDays(login)?.resetsAt;
  if (!at) return "";
  const left = resetsSaid(at, NOW);
  return at <= NOW ? left : t(`${left}重置`,`Resets in ${left}`);
}

/** No bar represents missing data. A real zero still has a scale and a value. */
function missing(reason = "", expired = false): string {
  const text = expired ? t("已重置，待新读数", "Reset, awaiting data") : t("暂无读数", "No reading");
  return `<span class="lg-cell"${reason ? ` title="${escape(reason)}"` : ""}><span class="lg-unknown">${text}</span></span>`;
}

function reportedGauge(login: Login, name: string, reading: Login["five"], tall?: number): string {
  if (!reading) return missing(login.unread || t("最近的官方读数中没有此项", "Not included in the latest provider report"));
  if (reading.reset) return missing("", true);
  const figure = reading.used > 0 && reading.used < 1 ? "&lt;1%" : reading.used > 99 && reading.used < 100 ? "&gt;99%" : "";
  return gauge(`${login.id}-${name}-${tall ?? 0}`, Math.round(reading.used), {
    ...(tall ? { tall } : {}), idle: stepsBack(login),
    ...(figure ? { figure } : {}),
    under: startsOver(reading), said: t("官方读数","Reported by the provider"),
  });
}

export function official(login: Login, tall?: number): [string, string] {
  return [reportedGauge(login, "five", login.five, tall), reportedGauge(login, "week", login.week, tall)];
}

export function modelWindows(login: Login, tall?: number): { name: string; cell: string }[] {
  if (!login.reported?.length) return [{ name: t("模型组", "Model groups"), cell: missing(login.unread) }];
  return login.reported.map(({ label, reading }, index) => ({
    name: escape(label), cell: reportedGauge(login, `group-${index}`, reading, tall),
  }));
}

/** What the ledger comes to of a login's week, of a hundred, where its
 *  usage has been fetched. */
export function weekPart(login: Login): number | undefined {
  const days = usable(daysOf(login));
  if (!days) return login.weekEnds && login.weekEnds <= NOW ? undefined : login.weekEstimate;
  return (days.people.reduce((sum, one) => sum + one.week, 0) / plateOf(login)) * 100;
}

/** A login's week as the ledger reckons it: what was used of this week's
 *  figure, and of what Fable may use of it. */
export function reckoned(login: Login, tall?: number): [string, string] {
  const idle = !machineOf(login).online;
  const plate = plateOf(login);
  const more = tall ? { tall } : {};
  const week = tall ? weekPart(login) : login.weekEnds && login.weekEnds <= NOW ? undefined : login.weekEstimate;
  return [
    week === undefined ? missing(t("尚无本期推算", "No estimate for this period")) : gauge(`${login.id}-spent-${tall ?? 0}`, Math.round(week), { ...more, idle, under: money(week, plate), said: t("按本周用量与周额度之比推算","Estimated from this week’s spend and allowance") }),
    reckonedFable(login, tall),
  ];
}

/** Fable's gauge alone, as the ledger reckons it: nothing else of the
 *  login's usage is fetched for it. */
function reckonedFable(login: Login, tall?: number): string {
  const fable = fablePart(login);
  if (fable === undefined) return login.family === "claude" ? missing(t("尚无本期推算", "No estimate for this period")) : "";
  const plate = plateOf(login);
  const idle = stepsBack(login);
  const more = tall ? { tall } : {};
  const used = (fable / FABLE_LINE) * 100;
  return gauge(`${login.id}-fable-${tall ?? 0}`, Math.round(used), { ...more, idle, near: used >= 90, under: money(used, plate / 2), said: fableSaid() });
}

/** Whether a login's windows step back, drawn faint: its machine is away.
 *  A use paused is not drawn so (`risk-tab.ts`): faint reads as away. */
const stepsBack = (login: Login) => stale(machineOf(login), login) || !!login.pending;

/** A login's three columns on the page of limits: its two windows as the
 *  vendor reads them, then Fable as the ledger reckons it. */
export function windows(login: Login): string[] {
  const [five, week] = official(login);
  return [five, week, login.codexBudget ? reckoned(login)[0] : reckonedFable(login)];
}

/** What I used this week of a login that assists me, in quota dollars: as
 *  its machine told with the login, else as its usage tells, which names me
 *  where it tells of others too. */
export function lentSpent(login: Login): { week: number; fable: number } | null {
  const plate = plateOf(login);
  if (login.lent?.ends && login.lent.ends <= NOW) return null;
  if (login.lent?.told) return { week: (login.lent.used / 100) * plate, fable: (login.lent.fable / 100) * plate };
  const days = knownDays(login);
  if (!days) return null;
  // Named so in every report that tells of them: one that names them not
  // is one in which they used nothing.
  const mine = days.people.filter((one) => one.me);
  return { week: mine.reduce((sum, one) => sum + one.week, 0), fable: mine.reduce((sum, one) => sum + one.fable, 0) };
}

/** What one given a limit sees of a login that assists them: their own
 *  part of its week and of its Fable, and nothing of the login's own. */
export function allotted(login: Login, tall?: number): string[] {
  const lent = login.lent!;
  const allot = (plateOf(login) * (lent.limit ?? 100)) / 100;
  const amount = lentSpent(login);
  if (!amount) return [missing(), login.family === "claude" ? missing() : ""];
  const { week, fable: fableSpent } = amount;
  const used = (week / allot) * 100;
  const fable = (fableSpent / (allot / 2)) * 100;
  const more = { ...(tall ? { tall } : {}), idle: stepsBack(login) };
  const starts = weekStartsOver(login);
  return [
    gauge(`${login.id}-mine-${tall ?? 0}`, Math.round(used), { ...more, near: used >= 85, under: `${money(used, allot)}${tall && starts ? `　${starts}` : ""}` }),
    login.family === "claude" ? gauge(`${login.id}-mine-fable-${tall ?? 0}`, Math.round(fable), { ...more, near: fable >= 85, under: money(fable, allot / 2), said: t("Fable 上限为本人额度的一半","Fable is capped at half your share") }) : "",
  ];
}

const loginPlace = (login: Login) => linkOf({ kind: "login", id: login.id, tab: "usage" });

function quotaBody(): string {
  // Each window says its own name too, for a narrow screen, where the
  // group's heads give way to rows stacked under the login.
  const cell = (drawn: string, head: string) => (drawn ? drawn.replace('<span class="lg-cell"', `<span class="lg-cell" data-head="${head}"`) : "<span></span>");
  const row = (login: Login, heads: [string, string, string]) => {
    const lent = login.lent;
    const grouped = login.family === "antigravity";
    const cells = grouped ? [] : login.codexBudget && lent && !lent.manages ? ["", allotted(login)[0]!, ""] : login.family === "claude" && lent && !lent.manages ? ["", ...allotted(login)] : windows(login);
    const gauges = login.codexApi
      ? `<span class="lg-model-windows lg-api">${t("用量由服务商计量", "Usage metered by provider")}</span>`
      : grouped
      ? `<span class="lg-model-windows">${modelWindows(login).map(({ name, cell }) => `<span><small>${name}</small>${cell}</span>`).join("")}</span>`
      : cells.map((drawn, at) => cell(drawn, heads[at] ?? "")).join("");
    const device = machineOf(login);
    const info = status(device, login);
    // Each part wraps whole: a date or a machine's name does not break where
    // there is room for it on the next line.
    const parts = lent
      ? [t(`来自 ${escape(lent.by)}`,`From ${escape(lent.by)}`),lent.until ? t(`至 ${lent.until}`,`Until ${lent.until}`) : t("不限期","No expiry")]
      : [escape(login.machine), ...(login.plan ? [escape(login.plan)] : [])];
    if (info) parts.push(escape(info));
    if (grouped && login.readAt) parts.push(escape(login.readAt));
    const under = parts.join("　");
    // The reader's own use paused, the row is washed as a warning and its
    // end says so where a conversation would begin; to one who holds its
    // machine, how many uses of it stand paused.
    const paused = usePaused(login);
    const others = paused ? null : pausedCount(login);
    const end = stale(device, login) ? retry(device) : paused
      ? pausedMark(t("已暂停","Paused"), pausedSaid(paused))
      : `${others?.count ? `<span class="rk-mark rk-count${others.event ? "" : " rk-quiet"}" title="${t(`${others.count} 项使用已暂停`,`${others.count} paused`)}">${glyph("pause", 16)}<span>${others.count}</span></span>` : ""}<button type="button" class="lg-word" data-act="new-talk" data-id="${escape(login.id)}">${t("新对话","New chat")}</button>`;
    return `<div class="lg-row lg-cols${state.fresh === login.id ? " fresh" : ""}${paused ? " lg-paused" : ""}" role="link" tabindex="0" data-go="${loginPlace(login)}">
      <span class="lg-who"><b title="${escape(login.who)}">${lent ? `<span class="lg-source" role="img" aria-label="${escape(familyName(login.family))}" title="${escape(familyName(login.family))}">${agentGlyph(login.family, 17)}</span>` : ""}${escape(login.who)}</b><small title="${under}">${under}</small></span>
      ${gauges}
      <span class="lg-row-end${stale(device, login) ? " lg-retry" : paused || others?.count ? " rk-stays" : ""}">${end}</span>
    </div>`;
  };
  // Each group names its own columns on its head, right over its rows.
  const group = (name: string, mark: string, of: Login[], heads: [string, string, string], line: 1 | 2 | 3) =>
    of.length
      ? `<section class="lg-family"><div class="lg-family-head lg-cols"><h2>${mark}<span>${name}</span></h2>${heads.map((head) => `<span${head.startsWith("Fable") ? ` title="${fableSaid()}"` : ""}>${head}</span>`).join("")}<span></span></div>${rule(line)}${of.map((login) => row(login, heads)).join("")}</section>`
      : "";
  const working = logins.filter((login) => login.workbench && !login.lent);
  const lent = logins.filter((login) => login.lent);
  const five = t("5 小时","5 hours");
  const week = t("7 天","7 days");
  const limited: [string,string,string] = [five,week,t("Fable 推算","Fable estimate")];
  const pending = machines.some((device) => device.loading);
  const notices = machines.filter((device) => !device.loading && device.silent && !logins.some((one) => one.machine === device.id))
    .map((device) => `<div class="lg-reminder"><span>${escape(device.id)}　${t("暂时无法读取登录","Logins unavailable")}</span>${retry(device)}</div>`).join("");
  if (pending && !working.length && !lent.length && !notices) {
    return `<div class="lg-body lg-sheet">${waiting({ label:t("正在读取额度", "Loading limits"),shape:"rows",rows:4 })}</div>`;
  }
  return `<div class="lg-body lg-sheet"><div class="lg-quota" aria-busy="${pending}">
    ${group(familyName("claude"), agentGlyph("claude", 20), working.filter((login) => login.family === "claude"), limited, 1)}
    ${group(familyName("codex"), agentGlyph("codex", 20), working.filter((login) => login.family === "codex"), [five, week, working.some((login) => login.codexBudget) ? t("本周推算", "Week estimate") : ""], 2)}
    ${group(familyName("antigravity"), agentGlyph("antigravity", 20), working.filter((login) => login.family === "antigravity"), [t("按模型组", "By model group"), "", ""], 1)}
    ${group(t("协助我的","Shared logins"), glyph("colleague", 20), lent, limited, 3)}
    ${notices}
  </div></div>`;
}

on("new-talk", (button) => {
  const login = logins.find((one) => one.id === button.dataset.id);
  if (!login || stale(machineOf(login), login)) return;
  if (deeds) deeds.newTalk(login);
  else say(t(`用 ${login.who} 开启新对话`, `New chat with ${login.who}`));
});
