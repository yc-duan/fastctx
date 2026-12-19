import { ActsMenu, type MenuEntry } from "../app/acts-menu";
import { escape } from "../conversation/prose";
import { glyph, type GlyphName } from "../conversation/glyphs";
import { detailOf, enProblems, failure, zhProblems } from "../app/problem";
import type { Machine } from "../film/picture";
import type { Device, History, StoragePolicy, StorageView } from "../world/storage";

/** The account's switch is one-way. Classic notes and the new private
 * archive are never advertised as two simultaneously synced libraries. */
export function usesMemories(hub: import("../world/accounts").HubAccounts | undefined, account: string): boolean {
  return !!hub?.automatic_memory && !hub.history?.includes(account);
}

export type Section = "overview" | "files" | "history" | "device";
export const sections: Section[] = ["overview", "files", "history", "device"];
export type Words = (zh: string, en: string) => string;
export const language = (english: boolean): Words => (english ? (_, en) => en : (zh) => zh);

export function label(tab: Section, t: Words): string {
  switch (tab) {
    case "overview":
      return t("概览", "Overview");
    case "files":
      return t("文件", "Files");
    case "history":
      return t("对话历史", "History");
    case "device":
      return t("本机空间", "Space");
  }
}

export function shortHistory(choice: History, t: Words): string {
  switch (choice.mode) {
    case "on_demand":
      return t("按需读取", "On demand");
    case "recent":
      return t(`最近 ${choice.days} 天`, `Last ${choice.days} days`);
    case "all":
      return t("全部历史", "All history");
  }
}

export function historyFor(policy: StoragePolicy, id: string): History {
  return id === policy.archive ? { mode: "all" } : (policy.devices[id] ?? policy.history);
}

export function chosenComputer(view: StorageView): Device | undefined {
  return view.devices.find((d) => d.id === (view.policy.computer ?? view.default_computer));
}

export function deviceIcon(device: Device): Machine {
  if (!device.computer) return "phone";
  if (/server|linux|云|服务器|vps/i.test(device.name)) return "server";
  if (/笔记本|book|laptop/i.test(device.name)) return "laptop";
  return "desktop";
}

export function when(time: number, t: Words): string {
  const date = new Date(time);
  if (!Number.isFinite(date.getTime())) return "–";
  const now = new Date();
  if (now.toDateString() === date.toDateString()) return date.toTimeString().slice(0, 5);
  if (date.getFullYear() !== now.getFullYear())
    return date.toLocaleDateString(t("zh-CN", "en-US"), { year: "numeric", month: "short", day: "numeric" });
  return date.toLocaleDateString(t("zh-CN", "en-US"), { month: "short", day: "numeric" });
}

export function sayError(why: unknown, t: Words): string {
  const text = detailOf(why);
  if (/changed elsewhere|changed since|review them|changed during|refresh and try/i.test(text))
    return t("内容已在别处更改，请刷新后重试", "Changed elsewhere. Refresh before trying again.");
  if (/original.*gone|original.*deleted|no longer exists/i.test(text)) return t("原件已删除", "The original has been deleted.");
  if (/hub.*(offline|unreachable|not online|not connected)|not connected to (the |its )?hub/i.test(text))
    return t("暂时连不上中枢服务器", "The hub is unavailable.");
  if (/offline|unreachable|not online|not available now/i.test(text))
    return t("需要的电脑离线了，重新连接后再试", "The computer is offline. Try again when it reconnects.");
  if (/update the hub|older|unsupported|unknown variant|newer version|update .* to manage/i.test(text))
    return t("需要更新相关设备才能使用这项功能", "Update the relevant devices to use this feature.");
  if (/no longer belongs|choose a computer|choose one of this account|storage computer.*available|sign in on a computer/i.test(text))
    return t("存储电脑已不可用，请重新选择", "Choose an available storage computer.");
  if (/working directory|command is running|a job is using/i.test(text))
    return t("临时文件仍在使用中，请稍后再试", "These working files are in use. Try again later.");
  if (/cache limit/.test(text)) return t("请输入有效的缓存上限", "Choose a positive cache limit.");
  return failure(t("zh", "en") === "zh" ? zhProblems : enProblems, t("未能完成操作", "Could not complete this action."))(text);
}

export function button(action: string, text: string, icon?: GlyphName, tone = "", disabled = false): string {
  return `<button class="text-button stg-act ${tone}" type="button" data-stg="${escape(action)}" aria-label="${escape(text)}" title="${escape(text)}" ${disabled ? "disabled" : ""}>${icon ? glyph(icon, 16) : ""}<span>${escape(text)}</span></button>`;
}

export function iconButton(action: string, text: string, icon: GlyphName, on = false): string {
  return `<button class="icon-button stg-icon${on ? " stg-on" : ""}" type="button" data-stg="${escape(action)}" title="${escape(text)}" aria-label="${escape(text)}">${glyph(icon, 18)}</button>`;
}

export function searchBox(hint: string, query: string, label = hint): string {
  return `<label class="stg-find">${glyph("search", 16)}<input type="search" data-find autocomplete="off" aria-label="${escape(label)}" placeholder="${escape(hint)}" value="${escape(query)}"></label>`;
}

export function mark(selected: boolean): string {
  return `<span class="stg-box${selected ? " stg-marked" : ""}" aria-hidden="true">${selected ? glyph("check", 14) : ""}</span>`;
}

export function problem(error: unknown, t: Words): string {
  const detail = detailOf(error);
  return `<section class="stg-empty" role="alert">${glyph("warning", 24)}<h3>${escape(sayError(error, t))}</h3><details><summary>${t("详情", "Details")}</summary><p>${escape(detail)}</p></details>${button("retry", t("重试", "Try again"), "reread")}</section>`;
}

export function busy(t: Words): string {
  return `<div class="stg-wait" role="status"><span></span>${t("正在读取…", "Loading…")}</div>`;
}

let menu: ActsMenu | undefined;
export function choose(anchor: HTMLElement, title: string, items: MenuEntry[], run: (key: string) => void): void {
  (menu ??= new ActsMenu()).open(anchor, title, items, run);
}

export function dismiss(): void {
  menu?.close();
}

/** Redraw a changing list without resetting the reader's position. */
export function render(root: HTMLElement, html: string): void {
  const scroll = root.querySelector<HTMLElement>("[data-scroll]")?.scrollTop ?? 0;
  const focused = document.activeElement;
  const field = focused instanceof HTMLInputElement && focused.matches("[data-find]") && root.contains(focused) ? focused : null;
  const key = focused instanceof HTMLElement && root.contains(focused) ? focused.dataset.stg : null;
  root.innerHTML = html;
  if (scroll) {
    const list = root.querySelector<HTMLElement>("[data-scroll]");
    if (list) list.scrollTop = scroll;
  }
  if (field) {
    const input = root.querySelector<HTMLInputElement>("[data-find]");
    input?.focus({ preventScroll: true });
    input?.setSelectionRange(field.selectionStart, field.selectionEnd);
  } else if (key) root.querySelector<HTMLElement>(`[data-stg="${CSS.escape(key)}"]`)?.focus({ preventScroll: true });
}
