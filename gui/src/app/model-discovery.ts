// The node publishes structured status only. A failed retry can leave a
// complete, usable catalog from the previous successful check.
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { english, t } from "../labels";
import type { Login, ModelDiscovery } from "../world/logins";

function problem(issue: NonNullable<ModelDiscovery["issue"]>): string {
  switch (issue) {
    case "missing": return t("未找到 Claude Code", "Claude Code not found");
    case "timeout": return t("探测超时", "Discovery timed out");
    case "unsupported": return t("此版本不支持模型探测", "This version does not support discovery");
    case "invalid": return t("无法读取模型配置或清单", "Could not read settings or models");
    case "denied": return t("没有权限读取配置或启动程序", "Permission denied reading settings or starting Claude Code");
    default: return t("无法获取模型清单", "Could not retrieve models");
  }
}

export function discoveryLine(login: Login): string {
  const state = login.workbench && login.model_discovery;
  if (!state) return "";
  const version = login.launcher?.version;
  const date = state.last_success ? new Date(state.last_success) : null;
  const stamp = date && Number.isFinite(date.getTime()) ? date.toLocaleString(english() ? "en-US" : "zh-CN", {
    month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false,
  }) : null;
  const when = stamp ? t(`上次成功探测 ${stamp}`, `Last checked ${stamp}`) : t("尚无探测结果", "No results yet");
  const issue = state.issue ? problem(state.issue) + (stamp ? t("，已保留上次结果。", ". Previous results kept.") : t("，请重试。", ". Try again.")) : "";
  return `<div class="lm-discovery">
    <div class="lm-program"><strong>Claude Code${version ? " " + escape(version) : ""}</strong>
      <small>${escape(when)}</small>
    </div>
    <button type="button" class="text-button lm-refresh" data-refresh>${glyph("scan", 17)}<span>${t("重新探测", "Refresh")}</span></button>
    <p class="lm-status${issue ? " lm-warning" : ""}" role="status" aria-live="polite">${escape(issue || t("自动探测会保留手动调整。", "Auto-detection preserves your edits."))}</p>
  </div>`;
}
