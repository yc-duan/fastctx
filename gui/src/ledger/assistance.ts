import { glyph } from "../conversation/glyphs";
import { daysOf, deeds, grantsOf, knownDays, lines, ME, plateOf, usable, type Grant, type Login } from "./data";
import { whole } from "./format";
import { money } from "./home";
import { t as text } from "../labels";
import { rule } from "./marks";
import { pausedBeside, pausedMark, pauseOn, useLine } from "./risk-tab";
import { state } from "./state";
import { chevron, choices, escape, gauge } from "./ui";
import "./assist-controls";
import "./assistance.css";

const OWNER = "@owner";
const presets = [10, 25, 50];

type Terms = Pick<Grant, "limit" | "manages" | "direct" | "until">;
type Use = { week: number; fable: number };

function setting(label: string, control: string, note = ""): string {
  return `<div class="choice-row"><span class="choice-name">${label}</span><div>${control}${note ? `<p class="lg-edit-note">${note}</p>` : ""}</div></div>`;
}

function saving(): string {
  return `<span class="la-saving" role="status">${text("正在保存…", "Saving…")}</span>`;
}

function allocation(login: Login, key: string, limit: number | null, unlimited: boolean): string {
  const options: [string, string][] = presets.map((value) => [String(value), `${value}%`]);
  if (unlimited) options.unshift(["none", text("不限", "Unlimited")]);
  const custom = limit !== null && !presets.includes(limit) ? String(limit) : "";
  const pick = choices("grant-limit", options, custom ? "" : String(limit ?? "none"), `data-person="${key}"`);
  const field = `<label class="as-custom${custom ? " chosen" : ""}"><input type="text" inputmode="numeric" maxlength="4" placeholder="${text("自定", "Other")}" value="${custom}" data-limit-of="${key}" aria-label="${text("自定每周份额，1 到 100", "Weekly share from 1 to 100")}"><span>%</span></label>`;
  const amount = plateOf(login) * (limit ?? 100) / 100;
  const note = limit === null ? text("与号主共用周额度", "Shares the owner's weekly allowance")
    : login.codexBudget ? text(`本周可用 ${whole(amount)}`, `${whole(amount)} this week`)
    : text(`本周可用 ${whole(amount)}，其中 Fable 最多 ${whole(amount / 2)}`, `${whole(amount)} this week, including up to ${whole(amount / 2)} for Fable`);
  return setting(text("每周份额", "Share"), `<div class="as-limit">${pick}${field}</div>`, note);
}

function edit(login: Login, key: string, terms: Terms): string {
  const own = !login.lent;
  const pending = deeds?.pending?.(login);
  const draft = pending?.kind === "grant" && pending.person === key ? pending : undefined;
  const limit = draft ? draft.limit : terms.limit;
  const manages = draft?.manages ?? terms.manages ?? false;
  const direct = draft?.direct ?? terms.direct ?? true;
  const person = `data-person="${key}"`;
  const claude = login.family === "claude";
  const switching = !!draft && (draft.direct !== undefined || manages !== !!terms.manages);
  const disabled = pending ? " disabled" : "";
  const role = choices("grant-role", [["plain", text("普通", "Member")], ["manage", text("共管", "Manager")]], manages ? "manage" : "plain", person + disabled);
  const until = choices("grant-until", [["none", text("不限期", "No expiry")], ["pick", terms.until ?? text("指定日期…", "Set date…")]], terms.until ? "pick" : "none", person + disabled);
  const route = choices("grant-direct", [["on", text("允许", "Allow")], ["off", text("不允许", "Block")]], login.allowsDirect && direct ? "on" : "off", person + (!login.allowsDirect ? " disabled" : disabled));
  return `<div class="lg-edit la-options">
    ${login.holds ? useLine(login, key, text("使用", "Access")) : ""}
    ${own && (claude || login.codexBudget) ? setting(text("身份", "Role"), role, manages ? text("可查看官方额度和每人本周合计，调整已有份额", "See reported limits and weekly totals per person, and edit existing shares") : "") : ""}
    ${claude || login.codexBudget ? `<div class="la-span"${(pending && !draft) || switching ? " inert" : ""}>${allocation(login, key, limit, (manages && (own || key === ME)) || (!!login.codexBudget && own))}</div>` : ""}
    ${own ? setting(text("期限", "Expiry"), until) : ""}
    ${own && login.ownMachine ? setting(text("直连", "Direct link"), route, !login.allowsDirect ? text("该机器尚未允许直连", "Direct connections are off on this machine") : !direct ? text("只经中枢连接，不向对方提供机器地址", "Connect through the hub without sharing the machine address") : "") : ""}
    ${own ? `<div class="la-revoke"><button class="lg-word lg-danger" type="button" data-act="grant-end" ${person}${disabled}>${text("收回协助", "End assistance")}</button></div>` : ""}
  </div>`;
}

function meter(id: string, label: string, used: number | undefined, amount: number): string {
  const value = used === undefined ? null : Math.round(100 * used / amount);
  return `<div class="la-meter"><span>${label}</span>${value === null ? '<span class="lg-soft">—</span>'
    : gauge(id, value, { near: value >= 85, under: money(used! / amount * 100, amount) })}</div>`;
}

function common(login: Login): string {
  const pending = deeds?.pending?.(login);
  const draft = pending?.kind === "lines" ? pending.line : null;
  const line = draft ?? lines[login.id];
  const disabled = pending && !draft ? "disabled" : "";
  const limit = (name: string, empty: string, levels: number[], selected: number | null | undefined, unit: string) => {
    const picks: [string, string][] = levels.map((n) => [String(n), n + unit]);
    return choices(name, [["none", empty], ...picks], String(selected ?? "none"), disabled);
  };
  const five = limit("line-five", text("不限", "None"), [60, 70, 80, 90], line?.fiveStop, "%");
  const turns = limit("line-turns", text("自动", "Auto"), [1, 2, 3, 4], line?.turns, "");
  return `<section class="la-common">
    <h3>${text("通用限制", "Shared limits")} ${draft ? saving() : ""}</h3>
    ${setting(text("5 小时额度", "5-hour use"), five, text("登录用量达到该比例时，所有协助暂停至额度重置。", "Assistance pauses at this level until the window resets."))}
    ${setting(text("并发轮数", "Turns"), turns, text("同一时间运行的轮数，包含号主。", "Concurrent turns, including the owner’s."))}
    ${login.family === "claude" ? setting("Fable", text("全号合计最多使用每周额度的 50%。", "Up to 50% of the weekly allowance across this login.")) : ""}
  </section>`;
}

export function assist(current: Login, offline = false): string {
  const login = offline ? { ...current, holds: false } : current;
  const owner = !login.lent;
  const others = grantsOf(login);
  const claude = login.family === "claude";
  const plate = plateOf(login);
  const metered = claude || login.codexBudget;
  const used = !metered ? null : offline ? knownDays(login) : usable(daysOf(login));
  const charges = new Map(used?.people.map((p) => [p.me ? ME : p.name ?? OWNER, p]));
  const pending = deeds?.pending?.(login);
  const week = text("本周", "Week");
  const row = (id: string, who: string, terms: Terms | null, controls: string, cost?: Use, withdrawn = false) => {
    const key = escape(id);
    const role = !terms ? (withdrawn ? text("未协助", "Ended") : text("号主", "Owner"))
      : terms.manages ? text("共管", "Manager") : text("普通", "Member");
    const percent = terms && metered ? terms.limit === null ? text("不限", "Unlimited") : terms.limit + "%" : "";
    const amount = plate * (terms?.limit ?? 100) / 100;
    const paused = login.holds && (id === OWNER ? pauseOn(login, ME) || pauseOn(login, null) : pauseOn(login, id));
    const editing = pending?.kind === "grant" && pending.person === id;
    const open = !!controls && state.editing === id;
    const action = controls ? `role="button" aria-expanded="${open}" tabindex="0" data-act="edit-grant" data-person="${key}"` : "";
    const other = terms?.until ? `<span>${escape(terms.until)}</span>` : "";
    const latest = charges.get(id) ?? (used && !withdrawn ? { week: 0, fable: 0 } : cost);
    return `<div class="lg-item${open ? " open" : ""}${state.fresh === id ? " fresh" : ""}">
      <div class="lg-row la-row${controls ? "" : " lg-still"}" ${action}>
        <div class="la-person"><strong title="${escape(who)}">${escape(who)}</strong><span>${role}</span></div>
        <span class="la-share">${percent}</span>
        ${metered ? `<div class="la-meters">${meter(login.id + key + "week", week, latest?.week, amount)}${claude ? meter(login.id + key + "fable", "Fable", latest?.fable, amount / 2) : ""}</div>` : ""}
        <div class="la-term">${editing ? saving() : paused ? pausedMark(text("已暂停", "Paused")) : other || (terms ? text("不限期", "No expiry") : "")}</div>
        <span class="lg-mark-end">${controls ? chevron() : ""}</span>
      </div>
      ${controls ? `<div class="lg-fold"><div class="lg-fold-inner">${controls}</div></div>` : ""}
    </div>`;
  };
  const me = text("我", "Me");
  const ownControls = owner && login.holds ? `<div class="lg-edit la-options">${useLine(login, ME, text("本人账号", "My account"))}${useLine(login, null, text("本机使用", "Local use"), text("在这台机器上直接启动的会话", "Conversations started on this computer"))}</div>` : "";
  const own = row(OWNER, login.lent?.by ?? me, null, ownControls);
  const mine = login.lent ? row(ME, me, login.lent, edit(login, ME, login.lent)) : "";
  const rows = others.map((grant) => row(grant.person, grant.person, grant, edit(login, escape(grant.person), grant),
    !deeds ? { week: grant.used * plate / 100, fable: grant.fable * plate / 100 } : undefined));
  const ended = login.holds ? pausedBeside(login).map((name) => row(name, name, null, `<div class="lg-edit la-options">${useLine(login, name)}</div>`, undefined, true)) : [];
  return `<div class="lg-body lg-sheet la-sheet">
    <div class="la-title"><h2>${text("协助名单", "People")}<span>${others.length + (login.lent ? 1 : 0)}</span></h2>${owner && !offline ? `<button type="button" class="lg-word lg-accent" data-act="add-grant"${pending ? " disabled" : ""}>${glyph("plus", 16)}${text("添加协助", "Add person")}</button>` : ""}</div>
    <div class="lg-list lg-people${claude ? "" : login.codexBudget ? " la-codex" : " la-no-quota"}">
      <div class="lg-heads la-row"><span>${text("账号", "Account")}</span><span class="la-share">${metered ? text("份额", "Share") : ""}</span>
        ${metered ? `<span>${week}</span>` : ""}${claude ? "<span>Fable</span>" : ""}<span>${text("期限与状态", "Access")}</span><span></span></div>${rule(1)}
      ${own}${mine}${rows.join("")}${ended.join("")}
    </div>
    ${owner && others.length ? common(login) : ""}
  </div>`;
}
