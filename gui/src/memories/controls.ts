import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Overview, Status } from "../world/memories";
import { gathered } from "./pictures";
import { effortName } from "./runner";
import { date, reason, toggle, type Words } from "./shared";

function state(view: Overview, offline: boolean, t: Words): string {
  if (!view.settings?.on) return t("已关闭", "Off");
  const run = view.status;
  if (offline) return t("等待电脑上线", "Waiting for computer");
  if (!run || run.settings !== view.version) return t("等待电脑确认", "Awaiting confirmation");
  switch (run.stage) {
    case "running": return t("正在整理", "Organizing");
    case "limited": return t("已达每日上限", "Daily limit reached");
    case "waiting": return run.problem ? t("等待登录恢复", "Waiting for login") : t("正在重新读取", "Reading again");
    case "failed": return run.retry ? t("未完成", "Incomplete") : t("等待重试", "Waiting for retry");
    case "ready": return run.pending ? t(`还剩 ${run.pending} 段`, `${run.pending} pending`) : t("已开启", "On");
  }
}

export function usage(status: Status, daily: number, t: Words): string {
  const same = new Date().toISOString().slice(0, 10) === status.day;
  const number = (value: number) => (same && value || 0).toLocaleString();
  const count = same ? status.runs : 0;
  const rows = [
    [t("已报告的请求", "Reported requests"), number(status.requests)],
    [t("输入", "Input"), number(status.input)],
    [t("其中命中缓存", "Cached input"), number(status.cached)],
    [t("输出", "Output"), number(status.output)],
    [t("轮中加入", "Joined during a turn"), number(status.joined)],
  ];
  return `<details class="mem-meter" data-keep="usage">
    <summary><span>${t("今日整理", "Turns today")}</span>
      <span class="mem-line" aria-hidden="true"><i style="width:${Math.min(100, count / daily * 100)}%"></i></span>
      <span>${count} / ${daily} ${t("轮", "")}</span>${glyph("chevron", 14)}</summary>
    <div class="mem-cost">
      ${rows.map(([label, value]) => `<span>${label}</span><span>${value}</span>`).join("")}
      <small class="mem-wide">${t("每天 00:00 UTC 重置。请求数和 token 数以 Codex 回执为准。插话中止的请求可能没有回执。", "Resets at 00:00 UTC. Counts use requests and tokens reported by Codex. An interrupted request may have no report.")}</small>
      ${same && status.unreported ? `<small class="mem-wide">${t(`${status.unreported} 轮未返回用量`, `${status.unreported} unreported turns`)}</small>` : ""}
    </div></details>`;
}

export function controls(t: Words, view: Overview | null, offline: boolean, saving: boolean): string {
  const config = view?.settings;
  const status = view?.status;
  const migrating = !!config?.import;
  const current = !!config?.on && status && status.settings === view?.version;
  const running = current && status.stage === "running";
  const model = config?.runner.model || (current && status.model) || t("自动选择 GPT", "Automatic GPT");
  const issue = current && status.problem;
  const paused = current && status.stage === "failed" && !status.retry;
  const folder = config?.runner.dir.split(/[\\/]/).filter(Boolean).at(-1);
  const action = config ? t("设置记忆智能体", "Set up the memory agent") : t("选择电脑与模型", "Choose computer and model");
  const disabled = !view || saving ? "disabled" : "";
  return `<div class="mem-organizer${running ? " mem-running" : ""}">
    <div class="mem-head"><h2>${t("记忆智能体", "Memory agent")}</h2>
      ${config && !migrating ? `<small class="mem-status" aria-live="polite">${state(view!, offline, t)}</small>${toggle("auto", t("自动记忆", "Automatic memory"), config.on, saving)}` : ""}</div>
    <button class="mem-route" type="button" data-mem="setup" aria-label="${action}" ${disabled}>
      <span class="mem-scene" aria-hidden="true">${gathered}</span>
      <span class="mem-engine">
        ${config ? `<small title="${escape(config.runner.dir)}">${escape(config.runner.machine)}${folder ? `　${escape(folder)}` : ""}</small>
          <span>${escape(model)}</span><small>${t("推理强度", "Effort")} ${escape(effortName(config.runner.effort, t))}</small>` :
          `<small>Codex</small><span>${view ? action : t("正在读取设置…", "Loading settings…")}</span>`}
      </span>
      ${glyph("chevron", 15)}
    </button>
    ${config ? `
      ${!migrating && issue ? `<p class="mem-error" role="status">${escape(reason(issue, t))}</p>` : ""}
      ${!migrating && paused ? `<p class="mem-muted">${t("连续整理失败，已停止自动重试。检查设置后可以从上次完成处继续。", "Automatic retries stopped after repeated failures. Check the settings, then retry from the last saved point.")}</p>` : ""}
      ${!migrating && current && status.retry ? `<p class="mem-muted">${t("下次尝试", "Next attempt")} ${date(status.retry, t)}</p>` : ""}
      ${migrating && config.on && status ? usage(status, config.daily, t) : ""}
      ${migrating ? "" : config.on ? `<div class="mem-last">
        <small>${status?.completed ? t("上次完成", "Last run") + " " + date(status.completed, t) : issue || running ? "" : t("等待首次整理", "Waiting for first run")}</small>
        <button type="button" data-mem="run" class="text-button" ${saving || running || (current && status.stage === "limited") ? "disabled" : ""}>${glyph("regenerate", 16)}${issue ? t("重试整理", "Retry") : t("立即整理", "Run now")}</button></div>
` :
      `<p class="mem-muted">${t("已停止整理，智能体不能再查阅。重新开启后，从新消息继续。", "Organizing and agent access are off. Resume to include new messages.")}</p>`}
    ` : `<p class="mem-muted">${t("Codex 在后台整理你的偏好和项目经验。对话里的智能体会看到主题目录，需要时可以查阅正文和出处。", "Codex organizes your preferences and project experience in the background. Your agents see a directory and can open topics and check their sources as needed.")}</p>`}
  </div>`;
}

export function legacyMemory(t: Words): string {
  return `<div class="mem-organizer"><h2>${t("自动记忆", "Automatic memory")}</h2>
    <div class="mem-scene" aria-hidden="true">${gathered}</div>
    <p>${t("更新中枢和工作台电脑后，可以用 Codex 整理记忆。现有经典笔记仍可使用。",
      "Update the hub and workbench computers to use Codex for memory. Classic notes remain available.")}</p>
    <a class="text-button" href="#/updates">${t("查看更新", "View updates")}${glyph("chevron",14)}</a></div>`;
}

export function classic(t: Words, enabled: boolean | null, busy: boolean): string {
  return `<div class="mem-head"><h2>${t("经典笔记", "Classic notes")}</h2>
    ${toggle("classic", t("经典笔记", "Classic notes"), !!enabled, enabled === null || busy)}</div>
    <p class="mem-muted">${t("你和智能体可以编辑 Markdown 原文。项目笔记按原有权限共享。", "You and your agents can edit the original Markdown. Existing permissions apply to project notes.")}</p>
    <button type="button" class="text-button" data-act="replay">${glyph("note", 16)}${t("查看用法", "How notes work")}</button>`;
}
