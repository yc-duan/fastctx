import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Overview, WorkSource } from "../world/memories";
import { archiveDrawing, transfer } from "./illustrations";
import { date, nameOf, reason, type Words } from "./shared";

export type Phase = "loading" | "start" | "migrate" | "working" | "library" | "old";

export function phase(view: Overview | null): Phase {
  if (!view) return "loading";
  if (view.settings?.import) return "working";
  if (view.settings) return "library";
  if (view.intake?.notes) return "migrate";
  return view.collections.length ? "library" : "start";
}

export function firstUse(view: Overview | null, t: Words, saving: boolean): string {
  if (!view) return `<p class="mem-muted" role="status">${t("正在核对账号资料…", "Checking account…")}</p>`;
  const old = view.intake;
  const migrate = !!old?.notes;
  const title = migrate ? t("从笔记到记忆", "From notes to memory") : t("让对话接续下去", "Pick up where you left off");
  const detail = migrate
    ? t(
        `此账号有 ${old.notes} 篇笔记。启用记忆前，先由 Codex 把笔记和已有计划整理成可查阅的主题。`,
        `This account has ${old.notes} notes. Before enabling memory, use Codex to organize your notes and existing plans by topic.`,
      )
    : t(
        "由你指定的 Codex 整理偏好、决定和项目经验。新对话可以按主题查阅，找到当时的原话。",
        "Choose a Codex login to organize preferences, decisions and project experience. In a new conversation, your agents can look up a topic and check the original words.",
      );
  const counts = migrate
    ? `<dl class="mem-tally">
    <div><dt>${t("笔记", "Notes")}</dt><dd>${old.notes.toLocaleString()}</dd></div>
    <div><dt>${t("有笔记的项目", "Projects with notes")}</dt><dd>${old.projects.toLocaleString()}</dd></div>
    <div><dt>${t("已有计划", "Plans")}</dt><dd>${old.plans.toLocaleString()}</dd></div></dl>`
    : "";
  return `<div class="mem-start-art" aria-hidden="true">${migrate ? transfer : archiveDrawing}${counts}</div>
    <section class="mem-welcome">
      <h2>${title}</h2><p>${detail}</p>
      <p class="mem-muted">${
        migrate
          ? t(
              "你可以继续用经典笔记。开始迁移后无法切回，原件保留，可随时导出。",
              "You can keep using classic notes. Once migration starts you cannot switch back. You can still export the originals.",
            )
          : t("默认关闭。你可以随时查看、修订和删除记忆。", "Off by default. You can review, correct or forget a memory at any time.")
      }</p>
      <button class="sheet-go mem-begin" type="button" data-mem="setup" ${saving ? "disabled" : ""}>
        ${migrate ? t("迁移到记忆", "Migrate to memory") : t("设置记忆智能体", "Set up memory")}</button>
    </section>`;
}

export function sourceOf(source: WorkSource, view: Overview, t: Words): string {
  const kind = source.kind === "plan" ? t("计划", "Plan") : source.kind === "note" ? t("笔记", "Note") : t("对话", "Chat");
  if (!source.project) return t(`个人${kind}`, `Personal ${kind.toLowerCase()}`);
  const scope = escape(nameOf(view, source.project, t));
  return t(`${scope} 的${kind}`, `${kind} in ${scope}`);
}

export function migration(view: Overview, t: Words, offline: boolean, saving: boolean): string {
  const settings = view.settings!;
  const acknowledged = view.status?.settings === view.version;
  const status = view.status?.import === settings.import ? view.status : null;
  const current = status && acknowledged ? status : null;
  const done = (status?.imported ?? 0) + (status?.skipped ?? 0);
  const total = done + (status?.remaining ?? 0);
  const limited = current?.stage === "limited";
  const running = current?.stage === "running";
  const waiting = current?.waiting_source;
  const failed = current?.stage === "failed" || (current?.stage === "waiting" && current.problem);
  const paused = !settings.on;
  const state = paused
    ? t("迁移已暂停", "Migration paused")
    : offline
      ? t("等待执行电脑上线", "Waiting for computer")
      : !current
        ? t("正在核对资料", "Checking sources")
        : waiting
          ? t("等待来源电脑上线", "Waiting for a source")
          : failed
            ? t("迁移未完成", "Migration interrupted")
            : limited
              ? t("今日已达上限", "Daily limit reached")
              : current.import_complete
                ? t("正在切换到记忆", "Activating memory")
                : t("正在迁移", "Migrating to memory");
  const error = current?.problem && !paused && !offline;
  const active = running && current.active && !paused && !offline;
  const label = t("已检查原件", "Originals checked");
  const message = offline
    ? t("执行电脑上线后会自动继续。", "Migration resumes when your computer reconnects.")
    : paused
      ? t(
          "已保留进度。两种功能都已暂停，继续后会跳过已整理的原件。",
          "Progress saved. Both features are paused. Resuming skips originals already processed.",
        )
      : waiting
        ? t(
            "还有对话的归属未确认。相关电脑上线后自动继续。",
            "Some conversations need an ownership check. Migration resumes when their computers reconnect.",
          )
        : current?.import_complete
          ? t("正在确认迁移结果。", "Confirming the migration.")
          : t(
              "可以离开此页。迁移结束后才会整理新对话，期间可以照常交谈。",
              "You can leave this page and keep chatting. New conversations are processed once migration finishes.",
            );
  return `<section class="mem-stage${active ? " is-progressing" : ""}">
    <div class="mem-start-art" aria-hidden="true">${transfer}</div>
    <h2 role="status">${state}</h2>
    <div class="mem-tracking">
      <div class="mem-head"><span>${label}</span><span>${status ? `${done.toLocaleString()} / ${total.toLocaleString()}` : "—"}</span></div>
      <progress aria-label="${label}" ${status ? `value="${done}" max="${Math.max(1, total)}"` : ""}></progress>
      ${active ? `<p>${sourceOf(current.active!, view, t)}</p>` : ""}
      ${status ? `<small>${t(`已整理 ${status.imported} 份　跳过 ${status.skipped} 份`, `${status.imported} processed, ${status.skipped} skipped`)}</small>` : ""}
    </div>
    <p class="mem-muted">${message}</p>
    ${status?.skipped ? `<p class="mem-muted">${t("已撤下、无权读取或明确不记的资料会跳过。原文保留。", "Withdrawn, inaccessible or excluded sources are skipped. Originals are kept.")}</p>` : ""}
    ${error ? `<p role="alert" class="mem-error">${escape(reason(current.problem!, t))}</p>` : ""}
    ${current?.retry && !paused && !offline ? `<p>${t("下次尝试", "Next attempt")} ${date(current.retry, t)}</p>` : ""}
    <div class="mem-resume">
      ${!offline && failed && !paused ? `<button class="text-button" data-mem="run" type="button" ${saving ? "disabled" : ""}>${glyph("regenerate", 16)}${t("重试", "Retry")}</button>` : ""}
      <button class="${paused ? "sheet-go" : "text-button"}" type="button" data-mem="continue" ${saving ? "disabled" : ""}>
        ${paused ? t("继续迁移", "Resume migration") : t("暂停迁移", "Pause migration")}</button>
    </div>
  </section>`;
}
