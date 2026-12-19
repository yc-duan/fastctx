import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Activity, Collection, Overview } from "../world/memories";
import { date, type Words } from "./shared";
import { sourceOf } from "./migration";
import { route } from "./runner";
import { usage } from "./controls";
import { archiveDrawing } from "./illustrations";
import { dayBook, marks } from "./activity-art";
import { ActivityPages, type Day, dayName, changed } from "./activity-pages";
import "./activity.css";

export type Chapter = "archive" | "agents" | "activity" | "dream" | "config";

export function chapters(t: Words, current: Chapter): string {
  const symbols = ["journal", "agents", "steps", "clock", "tune"] as const;
  const items = [
    ["archive", t("记忆档案", "Archive")],
    ["agents", t("记忆智能体", "Agents")],
    ["activity", t("整理活动", "Activity")],
    ["dream", "Dream"],
    ["config", t("设置", "Settings")],
  ];
  return items
    .map(
      ([id, label], index) =>
        `<button type="button" id="mem-tab-${id}" data-mem="chapter" data-go="${id}" aria-label="${label}" title="${label}" role="tab" aria-controls="mem-${id}" aria-selected="${id === current}" tabindex="${id === current ? 0 : -1}" class="segment${id === current ? " chosen" : ""}"><span>${label}</span>${glyph(symbols[index], 18)}<span class="mem-short-name">${id === "archive" ? t("档案","Archive") : id === "agents" ? t("智能体","Agents") : id === "activity" ? t("活动","Activity") : label}</span></button>`,
    )
    .join("");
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
  const first = rows[0].source;
  const shared = !link && rows.length > 1 &&
    rows.every(({ source }) => source.kind === first.kind && source.project === first.project);
  const source = shared ? sourceOf(first, view, t) : "";
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    if (changed(row)) {
      const mark = row.removed ? marks.merged : row.added ? marks.added : marks.revised;
      const detail = shared ? `<span class="ma-delta">${result(row, t)}</span>` : change(row, view, book, t, link);
      html.push(`<li>${time(row, t)}${mark}${detail}</li>`);
      continue;
    }
    let end = i + 1;
    while (end < rows.length && !changed(rows[end])) end++;
    const count = end - i;
    const unchanged = count === 1
      ? `<div class="ma-quiet"><span>${t("未改动", "No changes")}</span>${shared ? "" : `<span>${sourceOf(row.source, view, t)}</span>`}</div>`
      : `<details class="ma-unchanged" data-keep="${escape(row.at)}">
          <summary>${t(`${count} 条未改动`, `${count} unchanged`)}${glyph("chevron", 14)}</summary>
          ${rows.slice(i, end).map((one) => `<div>${time(one, t)}<span>${sourceOf(one.source, view, t)}</span></div>`).join("")}
        </details>`;
    html.push(`<li class="ma-read">${time(row, t)}${marks.read}${unchanged}</li>`);
    i = end - 1;
  }
  return `<section class="ma-day" data-day="${day.key}" tabindex="-1">
      ${shared ? `<h4 class="ma-source">${source}</h4>` : ""}
      <ol${shared ? ` class="ma-shared" aria-label="${source}"` : ""}>${html.join("")}</ol></section>`;
}

function journal(days: Day[], rows: Activity[], t: Words, selected: number): string {
  const largest = Math.max(...days.map((day) => day.rows.length));
  const books = days.map((day) => {
    const count = day.rows.length;
    const writes = day.rows.filter(changed).length;
    const label = dayName(day, t) + t(`，整理 ${count} 条记录，${writes} 条有改动`, `, ${count} entries, ${writes} with changes`);
    return `<button type="button" class="ma-book" data-mem="day" data-id="${day.key}"${selected === day.key ? ' aria-current="date"' : ""} aria-label="${label}" title="${label}">
        <span>${count}</span>${dayBook(count, writes, largest)}<span>${dayName(day, t, true)}</span></button>`;
  });
  const updates = rows.filter(changed).length;
  const description = t(`${updates} 条有改动，${rows.length - updates} 条未改动`,
    `${updates} with changes, ${rows.length - updates} read only`);
  return `<div class="ma-summary">
    <h2>${t(`最近 ${rows.length} 条记录`, rows.length === 1 ? "Latest activity" : `Last ${rows.length} events`)}</h2>
    <p>${description}</p>
    <nav class="ma-days" aria-label="${t("按日期查看", "Jump to day")}">${books.join("")}</nav>
  </div>`;
}

export function activity(view: Overview, book: Collection | null, t: Words, migrating: boolean, offline: boolean, pages: ActivityPages): string {
  const status = view.status;
  const current = status?.settings === view.version && view.settings?.on && !offline;
  const visible = (id?: string | null) => !id || view.projects.some((p) => p.id === id);
  const active = current && !migrating && status?.stage === "running" && status.active && visible(status.active.project) ? status.active : null;
  const rows = (status?.recent ?? []).filter((row) => visible(row.source.project) && (!migrating || changed(row)));

  const summary = status?.import_complete && !migrating ? `<p class="mem-delivered">${glyph("check", 17)}${t("已从经典笔记迁移", "Migrated from classic notes")}</p>` : "";
  const meter = status && view.settings && !migrating ? usage(status, t) : "";
  const working = active ? `<p class="mem-working" role="status">${glyph(route(view, active.project ?? "personal")?.host ?? "codex", 21)}${t("正在整理", "Organizing")} ${sourceOf(active, view, t)}</p>` : "";
  const { header, day, days, pager } = pages.display(rows, migrating, t);
  const results = day?.rows.length ? events(day, view, book, t, !migrating)
    : `<p class="mem-muted">${!rows.length ? t("有改动后会在这里显示。", "Changes will appear here.")
      : t("这天没有符合条件的记录。", "No matching entries on this day.")}</p>`;
  const list = `<div class="ma-chronicle">
    ${header}${migrating ? "" : `<div class="ma-current">${working}</div>`}
    <div class="ma-scroll scroller" role="region" tabindex="0" aria-label="${t("整理记录", "Activity log")}" data-position="${pages.position}">${results}</div>
    ${pager}
  </div>`;
  if (migrating) return `<h2>${t("迁移记录", "Migration activity")}</h2>${list}`;
  if (!rows.length) return `<section class="ma-empty">${meter}${summary}${working}
    <div class="mem-blank">${archiveDrawing}<h3>${t("暂无整理记录", "No activity yet")}</h3>
    <p>${t("整理后会列出变动的主题。", "Changes to topics will appear here.")}</p></div></section>`;
  return `<aside class="ma-overview">${journal(days, rows, t, day!.key)}${meter}${summary}</aside>${list}`;
}
