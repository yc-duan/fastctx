// Only the policy is known on a remote device. Never turn an opt-in into
// a claim that the device has finished downloading a particular conversation.
import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import { thread } from "../film/picture";
import type { Conversation, Device, History, StorageView } from "../world/storage";
import { deviceMark, deviceStatus, historyMark } from "./diagram";
import { historyFor, shortHistory, type Words } from "./shared";

export function included(choice: History, row: Conversation, now: number): boolean {
  return choice.mode === "all" || (choice.mode === "recent" && now - row.active_ms < choice.days * 86400000);
}

export interface Coverage {
  rows: Conversation[];
  pinned: Set<string>;
  source: string;
}

/** Count other machines' records, never claiming originals as extra copies. */
export function summary(choice: History, coverage: Coverage, t: Words): string {
  const now = Date.now();
  let count = 0;
  let extra = 0;
  for (const row of coverage.rows) {
    if (row.machine === coverage.source) continue;
    if (included(choice, row, now)) count++;
    else if (coverage.pinned.has(row.key)) extra++;
  }
  return t(
    `自动保存 ${count} 段来自其他电脑的对话${extra ? `，另有 ${extra} 段单独保留` : ""}。`,
    `Save ${count} conversations from other computers${extra ? ` plus ${extra} pinned separately` : ""}.`
  );
}

export function historyControls(view: StorageView, d: Device, t: Words): string {
  const range = historyFor(view.policy, d.id);
  const host = view.devices.find((device) => device.id === view.policy.archive);
  const state = host?.name ?? (view.policy.archive ? t("重新选择", "Reassign") : t("未指定", "Not set"));
  const stateName = d.id === view.policy.archive ? t("长期保存", "Keep all") : shortHistory(range, t);
  const option = (action: string, art: string, label: string, text: string) =>
    `<button type="button" data-stg="${action}" class="stg-history-node" title="${escape(label)}\n${escape(text)}">
       ${art}<span><small>${escape(label)}</small><span dir="auto">${escape(text)}</span></span>${glyph("chevron", 13)}
     </button>`;
  return `<div class="stg-history-head">
    <div class="stg-history-route">
      ${option("choose", deviceMark(d), d.here ? t("当前设备", "This device") : deviceStatus(d, t), d.name)}
      ${thread}
      ${option("range", historyMark(range), t("保存范围", "Save range"), stateName)}
    </div>
    ${option("archive", host ? deviceMark(host) : "", t("长期保存电脑", "History computer"), state)}
  </div>`;
}
