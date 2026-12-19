import MarkdownIt from "markdown-it";
import type { Articles } from "./articles";
import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import type { Entry } from "../world/memories";
import { empty } from "./pictures";
import { date, icon, type Words } from "./shared";

export const types = {
  preference: ["偏好", "Preference"],
  decision: ["决定", "Decision"],
  lesson: ["经验", "Lesson"],
  handoff: ["临时交接", "Handoff"],
} as const;

// Display article markup without fetching external resources.
const prose = new MarkdownIt({ html: false, breaks: true }).disable(["link", "image", "autolink", "reference"]);

function body(entry: Entry): string {
  // Very long documents are kept as selectable source to avoid tying up
  // the WebView parsing hundreds of thousands of characters at once.
  if (entry.text.length > 64000) return `<p class="mem-entry-text">${escape(entry.text)}</p>`;
  const text = entry.text.trimStart().replace(/^# ([^\n]+)\n/, (all, title: string) =>
    title.trim() === entry.title.trim() ? "" : all);
  return `<div class="mem-article">${prose.render(text || entry.text)}</div>`;
}

function category(head: Entry, t: Words): string {
  const kind = types[head.category];
  if (head.section === "fastctx:owner-introduction") return t("关于我", "About Me");
  return head.pinned ? t("手动编辑", "Edited by you") : t(kind[0], kind[1]);
}

export function topic(head: Entry, selected: boolean, t: Words): string {
  const summary = head.description || (!head.reference && head.text !== head.title ? head.text : "");
  const changed = new Date(head.changed);
  const when = changed.toLocaleDateString(t("zh-CN", "en-US"), {
    month: "short", day: "numeric", ...(changed.getFullYear() !== new Date().getFullYear() ? { year: "numeric" } : {}),
  });
  const tag = category(head, t);
  return `<button type="button" class="mem-topic" data-mem="read" data-entry="${head.id}" aria-current="${selected}">
    <span class="mem-topic-title" dir="auto" title="${escape(head.title)}">${escape(head.title)}</span>
    <time datetime="${escape(head.changed)}">${when}</time>
    <span class="mem-description"><span>${tag}</span>${summary && summary !== head.title ? `<span dir="auto">${escape(summary.slice(0, 240))}</span>` : ""}</span>
  </button>`;
}

export function article(shelf: Articles, head: Entry, t: Words): string {
  const entry = shelf.article;
  const content = entry ? body(entry) : shelf.error ? `<p role="alert" class="mem-error">${escape(shelf.error)}
    <button type="button" class="text-button" data-mem="read">${t("重试", "Retry")}</button></p>`
    : `<p class="mem-muted" role="status">${t("正在读取…", "Loading…")}</p>`;
  return `<article class="mem-entry" data-entry="${head.id}">
    <header><h2 dir="auto">${escape(head.title)}</h2>${icon("entry-menu", "more", t("修订或删除", "Edit or delete"))}</header>
    <div class="mem-meta"><span>${category(entry ?? head, t)}</span>
      <time datetime="${escape(head.changed)}">${date(head.changed, t)}</time></div>
    ${content}
  </article>`;
}

export function progress(shelf: Articles, t: Words): string {
  const search = shelf.search;
  if (!search || search.stage === "done") return "";
  const mib = (search.bytes / (1024 * 1024)).toFixed(1);
  if (search.stage === "scanning") return `<p class="mem-muted" role="status">
    ${t("正在搜索正文", "Searching articles")}　${search.checked} / ${search.remaining.length}</p>`;
  const failed = search.stage === "error";
  return `<div class="mem-continue">
    <p class="${failed ? "mem-error" : "mem-muted"}">${failed ? escape(search.message)
      : t("已查主题和简介", "Searched topics and descriptions")}</p>
    <button class="text-button" type="button" data-mem="scan">${failed ? t("继续搜索", "Resume search") :
      t(`查正文（${mib} MiB）`, `Search articles (${mib} MiB)`)}</button></div>`;
}

export type Filter = Entry["category"] | "all" | "pinned";

export function filterName(filter: Filter, t: Words): string {
  if (filter === "all") return t("全部分类", "All categories");
  if (filter === "pinned") return t("手动编辑", "Edited by you");
  return t(types[filter][0], types[filter][1]);
}

export function matches(shelf: Articles, filter: Filter): Entry[] {
  const { book, search } = shelf;
  return book.entries.filter((e) => (!search || search.matches.has(e.id))
    && (filter === "all" || (filter === "pinned" ? e.pinned : !e.pinned && e.category === filter)));
}

export function blank(shelf: Articles, filter: Filter, t: Words): string {
  const { book, search } = shelf;
  const filtered = !!search || filter !== "all";
  if (search && search.stage !== "done") return "";
  return `<div class="mem-blank">
    ${filtered ? glyph("search", 24) : empty}
    <h3>${filtered ? t("没有匹配的记忆", "No matching memories") : t("还没有记忆", "No memories yet")}</h3>
    ${filtered ? `<button class="text-button" type="button" data-mem="reset">${t("清除筛选", "Clear filters")}</button>` :
      `<p>${book.project ? t("这里只记录你在这个项目里的工作。", "Only your work in this project appears here.") :
        t("可以先写下希望各个智能体记住的偏好。", "Add a preference for your agents to remember.")}</p>
      <button class="mem-action" data-mem="add" type="button">${glyph("plus", 16)}${t("添加记忆", "Add a memory")}</button>`}
  </div>`;
}
