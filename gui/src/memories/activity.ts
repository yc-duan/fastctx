import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Activity, Collection, Overview } from "../world/memories";
import { date, type Words } from "./shared";
import { sourceOf } from "./migration";
import { usage } from "./controls";
import { archiveDrawing } from "./illustrations";
import { dayBook, marks } from "./activity-art";
import "./activity.css";

export type Chapter = "archive" | "activity" | "config";

export function chapters(t: Words, current: Chapter): string {
  const items = [
    ["archive", t("记忆档案", "Archive")],
    ["activity", t("整理活动", "Activity")],
    ["config", t("设置", "Settings")],
  ];
  return items
    .map(
      ([id, label]) =>
        `<button type="button" id="mem-tab-${id}" data-mem="chapter" data-go="${id}" role="tab" aria-controls="mem-${id}" aria-selected="${id === current}" tabindex="${id === current ? 0 : -1}" class="segment${id === current ? " chosen" : ""}">${label}</button>`,
    )
    .join("");
}

type Day = { key: number; date: Date; rows: Activity[] };

const changed = (row: Activity) => !!(row.added || row.updated || row.removed);

function daysOf(rows: Activity[]): Day[] {
  const grouped = new Map<number, Day>();
  for (const row of rows) {
    const date = new Date(row.at);
    const key = date.setHours(0, 0, 0, 0);
    const day = grouped.get(key) ?? { key, date, rows: [] as Activity[] };
    day.rows.push(row);
    grouped.set(key, day);
  }
  return [...grouped.values()];
}

function dayName(day: Day, t: Words, short = false): string {
  const today = new Date();
  if (day.key === today.setHours(0, 0, 0, 0)) return t("今天", "Today");
  if (!short && day.key === today.setDate(today.getDate() - 1)) return t("昨天", "Yesterday");
  const d = day.date;
  if (short) return `${d.getMonth() + 1}/${d.getDate()}`;
  return d.toLocaleDateString(t("zh-CN", "en-US"), {
    ...(new Date().getFullYear() === d.getFullYear() ? {} : { year: "numeric" }),
    month: "long", day: "numeric",
  });
}

function time(row: Activity, t: Words): string {
  const when = new Date(row.at).toLocaleTimeString(t("zh-CN", "en-US"), { hourCycle: "h23", hour: "2-digit", minute: "2-digit" });
  return `<time datetime="${escape(row.at)}" title="${date(row.at, t)}">${when}</time>`;
}

function result(row: Activity, t: Words): string {
  const facts = [];
  if (row.added) facts.push(t(`新建 ${row.added} 篇`, `${row.added} added`));
  if (row.updated) facts.push(t(`修订 ${row.updated} 篇`, `${row.updated} revised`));
  if (row.removed) facts.push(t(`归并或移除 ${row.removed} 篇`, `${row.removed} merged or removed`));
  return facts.join(t("，", ", "));
}

function change(row: Activity, view: Overview, book: Collection | null, t: Words, link: boolean): string {
  const key = row.source.project ?? "personal";
  const source = sourceOf(row.source, view, t);
  const current = book?.key === key;
  const entries = current && link ? row.topics
    .map((id) => book.entries.find((entry) => entry.id === id))
    .filter((entry) => !!entry) : [];
  const topic = (id: number, label: string) =>
    `<button class="ma-topic" type="button" data-mem="related" data-go="${escape(key)}" data-id="${id}">
        <span>${label}</span>${glyph("launch", 14)}
      </button>`;
  // Do not fetch entire project directories for a list of recent changes.
  // An archive may also have moved on since its activity was reported.
  const title = entries.length ? entries.map((entry) => topic(entry.id, escape(entry.title))).join("")
    : !current && link && row.topics.length ? topic(row.topics[0], source)
    : `<span class="ma-source">${source}</span>`;
  const context = entries.length ? `<span>${source}</span>` : "";
  return `<div class="ma-result">${title}
    <div class="ma-from"><span>${result(row, t)}</span>${context}</div>
  </div>`;
}

function events(day: Day, view: Overview, book: Collection | null, t: Words, link: boolean): string {
  const rows = day.rows;
  const html: string[] = [];
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    if (changed(row)) {
      const mark = row.removed ? marks.merged : row.added ? marks.added : marks.revised;
      html.push(`<li>${time(row, t)}${mark}${change(row, view, book, t, link)}</li>`);
      continue;
    }
    let end = i + 1;
    while (end < rows.length && !changed(rows[end])) end++;
    const count = end - i;
    const unchanged = count === 1
      ? `<div class="ma-quiet"><span>${t("已读，未改动", "Read without changes")}</span><span>${sourceOf(row.source, view, t)}</span></div>`
      : `<details class="ma-unchanged" data-keep="${escape(row.at)}">
          <summary>${t(`${count} 轮阅读，档案未变`, `${count} reads without changes`)}${glyph("chevron", 14)}</summary>
          ${rows.slice(i, end).map((one) => `<div>${time(one, t)}<span>${sourceOf(one.source, view, t)}</span></div>`).join("")}
        </details>`;
    html.push(`<li class="ma-read">${time(row, t)}${marks.read}${unchanged}</li>`);
    i = end - 1;
  }
  return `<section class="ma-day" data-day="${day.key}" tabindex="-1">
      <h3>${dayName(day, t)}<span>${t(`${rows.length} 轮`, `${rows.length} ${rows.length === 1 ? "run" : "runs"}`)}</span></h3>
      <ol>${html.join("")}</ol></section>`;
}

function journal(days: Day[], rows: Activity[], t: Words): string {
  const largest = Math.max(...days.map((day) => day.rows.length));
  const books = days.map((day) => {
    const count = day.rows.length;
    const writes = day.rows.filter(changed).length;
    const label = dayName(day, t) + t(`，整理 ${count} 轮，${writes} 轮有改动`, `, ${count} runs, ${writes} with changes`);
    return `<button type="button" class="ma-book" data-mem="day" data-id="${day.key}" aria-label="${label}" title="${label}">
        <span>${count}</span>${dayBook(count, writes, largest)}<span>${dayName(day, t, true)}</span></button>`;
  });
  const updates = rows.filter(changed).length;
  const description = t(`${updates} 轮有改动，${rows.length - updates} 轮仅阅读`,
    `${updates} with changes, ${rows.length - updates} read only`);
  return `<div class="ma-summary">
    <h2>${t(`最近 ${rows.length} 轮`, rows.length === 1 ? "Latest run" : `Last ${rows.length} runs`)}</h2>
    <p>${description}</p>
    <nav class="ma-days" aria-label="${t("按日期查看", "Jump to day")}">${books.join("")}</nav>
  </div>`;
}

export function activity(view: Overview, book: Collection | null, t: Words, migrating: boolean, offline: boolean): string {
  const status = view.status;
  const current = status?.settings === view.version && view.settings?.on && !offline;
  const visible = (id?: string | null) => !id || view.projects.some((p) => p.id === id);
  const active = current && !migrating && status?.stage === "running" && status.active && visible(status.active.project) ? status.active : null;
  const rows = (status?.recent ?? []).filter((row) => visible(row.source.project));
  const days = daysOf(rows);
  const summary = status?.import_complete && !migrating ? `<p class="mem-delivered">${glyph("check", 17)}${t(
    `迁移完成，已整理 ${status.imported} 份原件，跳过 ${status.skipped} 份。`,
    `Migration complete. ${status.imported} processed, ${status.skipped} skipped.`)}</p>` : "";
  const meter = status && view.settings && !migrating ? usage(status, view.settings.daily, t) : "";
  const working = active ? `<p class="mem-working" role="status">${glyph("codex", 21)}${t("正在整理", "Organizing")} ${sourceOf(active, view, t)}</p>` : "";
  const record = days.map((day) => events(day, view, book, t, !migrating)).join("");
  if (migrating) return `<h2>${t("迁移记录", "Migration activity")}</h2>${record ||
      `<p class="mem-muted">${t("每轮完成后，在这里显示结果。", "Results appear after each turn.")}</p>`}`;
  if (!rows.length) return `<section class="ma-empty">${meter}${summary}${working}
    <div class="mem-blank">${archiveDrawing}<h3>${t("暂无整理记录", "No activity yet")}</h3>
    <p>${t("完成整理后，可以查看哪些主题有变化。", "Changes to topics will appear here.")}</p></div></section>`;
  return `<aside class="ma-overview">${journal(days, rows, t)}${meter}${summary}</aside>
    <div class="ma-chronicle">${working}${record}</div>`;
}
