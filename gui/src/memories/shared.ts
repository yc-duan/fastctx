import { ActsMenu } from "../app/acts-menu";
import { detailOf } from "../app/problem";
import { glyph, type GlyphName } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import type { Choice, Edit, Overview, Reader } from "../world/memories";

export type Words = (zh: string, en: string) => string;
export interface Account {
  reader: Reader;
  t: Words;
  current(): boolean;
  save(change: Edit): Promise<void>;
  logins(): Promise<Choice[]>;
  refresh(): void;
}

export const menu = new ActsMenu();

export type NamedOverview = Overview & { labels?: ReadonlyMap<string, string> };

export function nameOf(view: NamedOverview, key: string, t: Words): string {
  return key === "personal" ? t("个人记忆", "Personal") : view.labels?.get(key) ?? view.projects.find((p) => p.id === key)?.name ?? key;
}

export function date(at: string, t: Words): string {
  const when = new Date(at);
  return when.toLocaleString(t("zh-CN", "en-US"), {
    ...(when.getFullYear() === new Date().getFullYear() ? {} : { year: "numeric" }),
    day: "numeric", month: "short", hour: "2-digit", minute: "2-digit", hourCycle: "h23",
  });
}

export function icon(act: string, symbol: GlyphName, name: string, disabled = false): string {
  return `<button class="icon-button" type="button" data-mem="${act}" aria-label="${escape(name)}" title="${escape(name)}" ${disabled ? "disabled" : ""}>${glyph(symbol, 18)}</button>`;
}

export function toggle(act: string, name: string, on: boolean, busy: boolean): string {
  return `<button class="mem-toggle" role="switch" type="button" data-mem="${act}" aria-label="${escape(name)}"
    aria-checked="${on}" aria-busy="${busy}" ${busy ? "disabled" : ""}>
    <span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span>
  </button>`;
}

export function reason(error: unknown, t: Words): string {
  const msg = detailOf(error);
  if (/migrate existing classic/.test(msg)) return t("发现了经典笔记，请刷新后先迁移。", "Classic notes were found. Refresh to migrate them first.");
  if (/no classic notes remain/.test(msg)) return t("笔记存量已变化，请刷新后再试。", "The available notes changed. Refresh and try again.");
  if (/classic notes are no longer/.test(msg)) return t("此账号已转用记忆。", "This account has switched to memory.");
  if (/directory changed|Collection changed/i.test(msg)) return t("目录已变化，请刷新后重试。", "The directory changed. Refresh and try again.");
  if (/assignment changed/i.test(msg)) return t("配置已在别处更新，请重新打开后核对。", "These settings changed elsewhere. Reopen to check them.");
  if (/changed elsewhere/i.test(msg)) return t("记忆已在别处更新。请保留草稿，重新打开后核对。", "Memories changed elsewhere. Keep your draft and reopen to compare.");
  if (/no free turn slots/i.test(msg)) return t("登录正在忙，空出名额后会重试。", "This login is busy. The task will retry when a slot is free.");
  if (/selected workbench login or its permission/i.test(msg)) return t("登录或授权已变更。请重新选择。", "The login or its permission has changed. Select it again.");
  if (/private device|private computer/.test(msg)) return t("请使用登录此账号且没有整机共享的自有设备。", "Choose your own signed-in device without whole-machine sharing.");
  if (/update the hub|unknown variant|not supported/i.test(msg)) return t("请更新中枢和运行智能体的电脑。", "Update the hub and the computer running the agent.");
  if (/project is no longer|project has changed/i.test(msg)) return t("此项目已不可用。", "This project is no longer available.");
  if (/offline|not connected|disconnected|the hub closed/i.test(msg)) return t("连接中断，正在等待重连。", "Disconnected. Waiting to reconnect.");
  if (/timeline/i.test(msg)) return t("等待原对话的记录同步完成。", "Waiting for the source conversation to finish syncing.");
  if (/workbench is closed|no longer installed/i.test(msg)) return t("所选登录不可用。请检查登录、工作台和暂停状态。", "Check the selected login, workbench and pauses.");
  if (/16 unanswered/i.test(msg)) return t("尚有 16 条消息等待回复，请稍后再发。", msg);
  if (/collection is full/i.test(msg)) return t("记忆空间已满。请先导出，再移除不需要的内容。", msg);
  if (/login needs attention/i.test(msg)) return t("请检查所选账号是否仍在登录。", msg);
  if (/cannot use the selected (?:GPT )?model/i.test(msg)) return t("这个登录不支持所选型号或推理强度，请重新选择。", msg);
  if (/reported a usage limit/i.test(msg)) return t("所选登录已达用量上限。请查看额度和重置时间。", msg);
  if (/could not finish this memory update/i.test(msg)) return t("本次整理未完成，请检查登录、型号和来源电脑。", msg);
  if (/model is not available/i.test(msg)) return t("此登录已不提供所选型号，请重新选择。", "Choose another model available in this login.");
  if (/(?:Codex|Antigravity) (memory|could not|took too long|returned no|stopped)/i.test(msg)) return t("记忆智能体未完成整理，请检查登录和额度。", "The memory agent could not finish. Check the login and usage limits.");
  return msg;
}
