import { glyph } from "../conversation/glyphs";
import type { Activity } from "../world/memories";
import type { Words } from "./shared";
import "./activity-pages.css";

export interface Day { key: number; date: Date; rows: Activity[] }

export const changed = (row: Activity) => !!(row.added || row.updated || row.removed);

export function dayName(day: Day, t: Words, short = false): string {
  const today = new Date();
  if (day.key === today.setHours(0, 0, 0, 0)) return t("今天", "Today");
  if (!short && day.key === today.setDate(today.getDate() - 1)) return t("昨天", "Yesterday");
  if (short) return `${day.date.getMonth() + 1}/${day.date.getDate()}`;
  return dateLabel(day, t);
}

function dateLabel(day: Day, t: Words): string {
  return day.date.toLocaleDateString(t("zh-CN", "en-US"), {
    ...(new Date().getFullYear() === day.date.getFullYear() ? {} : { year: "numeric" }),
    month: "short", day: "numeric",
  });
}

function group(rows: Activity[]): Day[] {
  const days = new Map<number, Day>();
  for (const row of rows) {
    const date = new Date(row.at);
    const key = date.setHours(0, 0, 0, 0);
    const day = days.get(key) ?? { key, date, rows: [] };
    day.rows.push(row);
    days.set(key, day);
  }
  return [...days.values()].sort((a, b) => b.key - a.key);
}

function kinds(t: Words, migrating: boolean) {
  return [
    { act: "all", label: t("全部", "All"), matches: () => true },
    ...migrating ? [] : [{ act: "changed", label: t("有改动", "Changes"), matches: changed }],
    { act: "added", label: t("新建", "Added"), matches: (r: Activity) => !!r.added },
    { act: "updated", label: t("修订", "Revised"), matches: (r: Activity) => !!r.updated },
    { act: "removed", label: t("归并或移除", "Merged or removed"), matches: (r: Activity) => !!r.removed },
    ...migrating ? [] : [{ act: "read", label: t("仅阅读", "Read only"), matches: (r: Activity) => !changed(r) }],
  ];
}

/** Keep the selected local day and page independent of the live intake. */
export class ActivityPages {
  private days: Day[] = [];
  private date?: number;
  private selection = "all";
  private anchor: string | undefined;
  private start = 0;
  private size = 5;
  private migrating = false;
  private matches: Activity[] = [];

  get position(): string { return `${this.date}-${this.selection}-${this.anchor ?? "first"}`; }

  reset(): void {
    this.days = [];
    delete this.date;
    this.matches = [];
    this.filter("all");
  }

  dates(t: Words) {
    return this.days.map(day => ({
      act: String(day.key), label: `${dateLabel(day, t)}　${day.rows.length}`, checked: day.key === this.date,
    }));
  }

  filters(t: Words) {
    const rows = this.days.find(day => day.key === this.date)?.rows ?? [];
    return kinds(t, this.migrating).map(({ act, label, matches }) => ({
      act, label: `${label}　${rows.filter(matches).length}`, checked: this.selection === act,
    }));
  }

  filter(selection: string): void {
    this.selection = selection;
    this.anchor = undefined;
    this.start = 0;
  }

  move(action: "older" | "newer" | "day", day: number): void {
    if (action === "day") {
      if (!this.days.some(d => d.key === day)) return;
      this.date = day;
      this.filter(this.selection);
      return;
    }
    const start = this.start + (action === "older" ? this.size : -this.size);
    this.anchor = start > 0 ? this.matches[start]?.at : undefined;
  }

  display(rows: Activity[], migrating: boolean, t: Words) {
    if (migrating !== this.migrating) this.reset();
    this.migrating = migrating;
    this.days = group(rows);
    const selected = this.days.find(day => day.key === this.date) ?? this.days[0];
    if (!selected) return { header: "", pager: "", day: null, days: [] };
    this.date = selected.key;
    const choices = kinds(t, migrating);
    const kind = choices.find(item => item.act === this.selection) ?? choices[0]!;
    const all = this.matches = selected.rows.filter(kind.matches);
    this.size = migrating ? 5 : 6;
    const index = this.anchor ? all.findIndex(row => row.at === this.anchor) : 0;
    this.start = index < 0 ? Math.max(0, all.length - this.size) : index;
    this.anchor = this.start ? all[this.start]?.at : undefined;
    const page = all.slice(this.start, this.start + this.size);
    const end = this.start + page.length;
    const header = `<header class="ma-nav">
      <button type="button" data-mem="choose-day" aria-haspopup="menu" aria-label="${t("选择日期", "Choose date")} ${dateLabel(selected,t)}">
        ${glyph("history", 17)}<span>${dateLabel(selected,t)}</span>${glyph("chevron",13)}</button>
      <button type="button" data-mem="pick-change" aria-haspopup="menu" aria-label="${t("筛选记录", "Filter activity")} ${kind.label}">
        ${glyph("tune",16)}<span>${kind.label}</span>${glyph("chevron",13)}</button>
    </header>`;
    const button = (act: string, label: string, disabled: boolean) =>
      `<button type="button" class="icon-button" data-mem="${act}" title="${label}" aria-label="${label}" ${disabled ? "disabled" : ""}>${glyph("chevron", 18)}</button>`;
    const pager = all.length ? `<nav class="ma-pager" aria-label="${t("整理记录翻页", "Browse activity")}">
      <span aria-live="polite">${all.length <= this.size ? t(`${all.length} 条`, `${all.length} ${all.length === 1 ? "entry" : "entries"}`)
        : `${this.start + 1}–${end} / ${all.length}`}</span>
      ${all.length > this.size ? button("newer", t("较新的记录", "Newer entries"), this.start === 0)
        + button("older", t("更早的记录", "Older entries"), end === all.length) : ""}
    </nav>` : "";
    return { header, day: { ...selected, rows: page }, pager, days: this.days };
  }
}
