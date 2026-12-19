// Figures as a ledger writes them: short, and the same width in a column.

import { english, t } from "../labels";

export function tokens(count: number): string {
  if (count < 1000) return String(count);
  if (count < 1e6) return `${(count / 1000).toFixed(count < 1e4 ? 1 : 0)}k`;
  if (count < 1e9) return `${(count / 1e6).toFixed(count < 1e7 ? 2 : 1)}M`;
  return `${(count / 1e9).toFixed(2)}B`;
}

export function dollars(amount: number): string {
  if (amount >= 100) return `$${Math.round(amount).toLocaleString("en-US")}`;
  if (amount > 0 && amount < 0.001) return "< $0.001";
  if (amount > 0 && amount < 0.01) return `$${amount.toFixed(3)}`;
  return `$${amount.toFixed(2)}`;
}

export function seconds(amount: number): string {
  const rounded = Math.round(amount);
  if (rounded >= 60) return `${Math.floor(rounded / 60)}m ${String(rounded % 60).padStart(2, "0")}s`;
  return `${amount.toFixed(amount < 10 ? 1 : 0)}s`;
}

const two = (value: number) => String(value).padStart(2, "0");
export function day(at: Date): string {
  return `${two(at.getMonth() + 1)}-${two(at.getDate())}`;
}
export function clock(at: Date): string {
  return `${two(at.getHours())}:${two(at.getMinutes())}:${two(at.getSeconds())}`;
}

/** When a window starts over, as a row says it: in hours and minutes within
 *  a day; further off, in days and hours — how long is left, not which
 *  weekday. */
export function resetsSaid(at: Date, now: Date): string {
  const left = at.getTime() - now.getTime();
  if (left <= 0) return t("已重置","Reset");
  if (left < 86400000) {
    const minutes = Math.max(1,Math.round(left / 60000));
    const hours = Math.floor(minutes / 60);
    if (english()) return hours ? `${hours}h ${two(minutes % 60)}m` : `${minutes}m`;
    return hours ? `${hours} 小时 ${two(minutes % 60)} 分后` : `${minutes} 分后`;
  }
  const hours = Math.round(left / 3600000);
  if (english()) return hours % 24 ? `${Math.floor(hours/24)}d ${hours%24}h` : `${hours/24}d`;
  return hours % 24 ? `${Math.floor(hours / 24)} 天 ${hours % 24} 小时后` : `${hours / 24} 天后`;
}

/** How long ago a moment was, as a note says it: in minutes within the
 *  hour, in hours within the day, else in days. */
export function agoSaid(at: number, now: number): string {
  const minutes = Math.max(0, Math.round((now - at) / 60000));
  if (minutes < 1) return t("刚才","Just now");
  if (english()) return minutes < 60 ? `${minutes}m ago` : minutes < 1440 ? `${Math.round(minutes / 60)}h ago` : `${Math.round(minutes / 1440)}d ago`;
  if (minutes < 60) return `${minutes} 分钟前`;
  const hours = Math.round(minutes / 60);
  return hours < 24 ? `${hours} 小时前` : `${Math.round(hours / 24)} 天前`;
}

const weekdays = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];
/** A day as a person says it: the month, the day, the weekday. */
export function dated(at: Date, weekday = true): string {
  if (document.documentElement.lang === "en") return at.toLocaleDateString("en-US", { month: "short", day: "numeric", ...(weekday ? { weekday: "short" } : {}) });
  return `${at.getMonth() + 1} 月 ${at.getDate()} 日${weekday ? `　${weekdays[at.getDay()]}` : ""}`;
}
/** A moment as a row says it: the month, the day and the time, the year
 *  before them where it is not this one. */
export function moment(at: Date, now: Date): string {
  if (english()) return `${at.toLocaleDateString("en-US",{month:"short",day:"numeric",...(at.getFullYear()!==now.getFullYear()?{year:"numeric"}:{})})} ${two(at.getHours())}:${two(at.getMinutes())}`;
  const year = at.getFullYear() === now.getFullYear() ? "" : `${at.getFullYear()} 年 `;
  return `${year}${at.getMonth() + 1} 月 ${at.getDate()} 日 ${two(at.getHours())}:${two(at.getMinutes())}`;
}
/** Dollars to the whole dollar, as a quota bar says them. */
export function whole(amount: number): string {
  return `$${Math.round(amount).toLocaleString("en-US")}`;
}
export function count(amount: number): string {
  return Math.round(amount).toLocaleString("en-US");
}
