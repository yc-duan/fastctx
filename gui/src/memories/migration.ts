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
        "Codex 会先把已有笔记整理成主题，供新对话查阅。",
        "Codex first organizes your classic notes into topics for future chats.",
      )
    : t(
        "Codex 会整理你的偏好、决定和项目经验，新对话可按主题查阅原话。",
        "Codex organizes your preferences, decisions and project experience so new chats can look up the original words by topic.",
      );
  const counts = migrate
    ? `<dl class="mem-tally">
    <div><dt>${t("笔记", "Notes")}</dt><dd>${old.notes.toLocaleString()}</dd></div>
    <div><dt>${t("有笔记的项目", "Projects with notes")}</dt><dd>${old.projects.toLocaleString()}</dd></div></dl>`
    : "";
  return `<div class="mem-start-art" aria-hidden="true">${migrate ? transfer : archiveDrawing}${counts}</div>
    <section class="mem-welcome">
      <h2>${title}</h2><p>${detail}</p>
      <p class="mem-muted">${
        migrate
          ? t(
              "可继续使用经典笔记。开始迁移后无法切回，原件仍可导出。",
              "You can keep using classic notes. Starting migration is permanent. You can still export the originals.",
            )
          : t("记忆默认关闭，开启后可随时修改或删除。", "Off by default. You can review, correct or forget a memory at any time.")
      }</p>
      <button class="sheet-go mem-begin" type="button" data-mem="setup" ${saving ? "disabled" : ""}>
        ${migrate ? t("迁移到记忆", "Migrate to memory") : t("设置记忆智能体", "Set up memory")}</button>
    </section>`;
}

export function sourceOf(source: WorkSource, view: Overview, t: Words): string {
  if (source.direct) return t("给整理智能体的消息", "Message to the organizer");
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
  const running = current?.stage === "running";
  const waiting = current?.awaiting_completion && current.stage === "ready";
  const failed = current?.stage === "failed" || (current?.stage === "waiting" && !!current.problem);
  const paused = !settings.on;
  const state = paused
    ? t("迁移已暂停", "Migration paused")
    : offline
      ? t("等待执行电脑上线", "Waiting for computer")
      : !current
        ? t("正在核对资料", "Checking sources")
        : waiting
          ? t("迁移尚未结束", "Migration still open")
          : failed
            ? t("迁移未完成", "Migration interrupted")
            : current.import_complete
                ? t("正在切换到记忆", "Activating memory")
                : t("正在迁移", "Migrating");
  const error = current?.problem && !paused && !offline;
  const active = running && !paused && !offline ? current.active : null;
  const last = status?.recent?.[0]?.at;
  const scope = active?.project ? sourceOf(active, view, t) : t("经典笔记", "Classic notes");
  const action = paused ? t("继续迁移", "Resume migration") : t("暂停迁移", "Pause migration");
  const attempt = paused || offline ? null : current?.retry;
  const message = paused
    ? t("已保存的记忆会保留，继续迁移后可接着整理。", "Saved memories are kept. Resume to continue organizing.")
    : offline ? t("执行电脑上线后会自动继续。", "Migration resumes when the computer reconnects.")
    : waiting ? t("整理智能体还没有宣布完成。可以发消息或让它继续。", "The organizer has not declared completion. Send a message or resume.")
    : "";
  const retry = !paused && !offline && (failed || waiting);
  return `<section class="mem-stage${active ? " is-progressing" : ""}">
    <div class="mem-start-art" aria-hidden="true">${transfer}</div>
    <header class="mem-progress-head">
      <h2 role="status">${state}</h2>
      <button class="${paused ? "sheet-go" : "text-button"}" type="button" data-mem="continue" aria-label="${action}" ${saving ? "disabled" : ""}>
        ${paused ? t("继续迁移", "Resume") : glyph("pause", 17) + t("暂停迁移", "Pause")}</button>
    </header>
    ${active ? `<p class="mem-present">${escape(t("正在整理", "Organizing"))} ${scope}</p>` : ""}
    <details class="mem-explain" data-keep="migration">
      <summary>${last ? `<span>${t("上次改动", "Last change")} ${date(last,t)}</span>` : ""}<span>${t("迁移说明", "About migration")}${glyph("chevron", 16)}</span></summary>
      <p>${t("整理智能体自行选择资料并保存改动。它确认完成后，就能在对话里使用记忆。原始笔记仍可导出。", "The organizer chooses what to read and saves changes as it works. Memories become available when it confirms completion. Original notes remain exportable.")}</p>
    </details>
    ${message ? `<p class="mem-muted">${message}</p>` : ""}
    ${error ? `<p role="alert" class="mem-error">${escape(reason(current.problem!, t))}</p>` : ""}
    ${retry || attempt ? `<div class="mem-resume">
      ${attempt ? `<span>${t("下次尝试", "Next attempt")} ${date(attempt, t)}</span>` : ""}
      ${retry ? `<button class="text-button" data-mem="run" type="button" ${saving ? "disabled" : ""}>${glyph("regenerate", 16)}${waiting ? t("继续整理", "Continue") : t("重试", "Retry")}</button>` : ""}
    </div>` : ""}
  </section>`;
}
