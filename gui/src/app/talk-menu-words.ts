// The words of a conversation's "⋯" and of what it does (`world-gui.md`,
// 界面的结构): short, as on any product's menu; what an act means is said
// on the card that asks before it, and why one was not done in a line that
// says so once.

import { enProblems, failure, zhProblems } from "./problem";

export interface TalkMenuWords {
  more: string;
  /** Opens it side by side with those shown. */
  beside: string;
  pin: string;
  unpin: string;
  pinned: string;
  didPin: string;
  didUnpin: string;
  morePins: string;
  earlierPins: string;
  move: string;
  rename: string;
  /** Finding in the conversation, from its head's "⋯" on a phone. */
  find: string;
  /** Showing every step of its work, or only what was said, from the same
   *  "⋯" on a phone. */
  viewSteps: string;
  viewSaid: string;
  /** The panel beside it, from the same "⋯" on a phone. */
  panel: string;
  /** The whole conversation saved as Markdown where the user picks: while
   *  it is put together, and once saved. */
  exportMarkdown: string;
  exporting: string;
  exported: string;
  /** Opening it in its agent's own program on this computer, and that it
   *  opened. */
  openOwn(agent: string): string;
  openedOwn: string;
  archive: string;
  restore: string;
  delete: string;
  noProject: string;
  /** No project spans its machine. */
  noProjects: string;
  /** Its machine is away: only deleting goes ahead now. */
  offline(machine: string): string;
  /** Its machine is out of reach for good: only this device's copy is
   *  left to delete. */
  departed: string;
  archived: string;
  /** The sidebar's group of archived conversations. */
  archivedGroup: string;
  deleting: string;
  undo: string;
  /** Said once it is archived, with a way back for a moment. */
  archivedSaid(name: string): string;
  restoredSaid(name: string): string;
  movedSaid(name: string, project: string | null): string;
  /** An act refused or failed, what the World said kept for hovering. */
  notArchived: string;
  notRestored: string;
  notMoved: string;
  /** Whether it is compacted once idle a while: as its login's setting
   *  says, or on or off for it alone. */
  idle: string;
  idleFollow: string;
  idleFollowShort: string;
  idleOn: string;
  idleOff: string;
  idleCustom: string;
  /** How long it has been idle, beside its idle compaction: since its last
   *  words, turn or command. */
  idleFor(how: string): string;
  minutes(n: number): string;
  hours(n: number): string;
  days(n: number): string;
  idleWhat: string;
  idleAfter: string;
  idleMin: string;
  idleMinutes: string;
  /** The unit context is written in, and how many tokens it is. */
  idleTokens: string;
  idleTokensEach: number;
  /** What its agent's setting holds, beside a part that follows it. */
  idleFollows(value: string): string;
  idleFollowUnknown: string;
  idleReset: string;
  idleDone: string;
  idleClose: string;
  idleRange(least: number, most: number): string;
  notIdle: string;
  notRenamed: string;
  notDeleted: string;
  /** The card asking before deleting. */
  deleteTitle(name: string): string;
  deleteWhat: string;
  /** What deleting takes away, one tag each; `host` is what its agent's
   *  own program keeps. */
  deleteParts(host: string): string[];
  /** The colleagues it asked, which go with it: one tag more. */
  deleteColleagues(count: number): string;
  /** What its agent's own program keeps of it. */
  hostRecord(agent: "codex" | "claude" | string): string;
  deleteWorking: string;
  deleteAway(machine: string): string;
  /** Its machine is out of reach for good: what deleting it does. */
  deleteHere: string;
  deleteGo: string;
  cancel: string;
  working: string;
  failed(why: string): string;
  /** The line in place of the composer. */
  archivedNote: string;
  deletedNote: string;
}

export const zhTalkMenu: TalkMenuWords = {
  more: "更多",
  beside: "分屏打开",
  pin: "置顶",
  unpin: "取消置顶",
  pinned: "置顶",
  didPin: "已置顶到侧栏",
  didUnpin: "已取消置顶",
  morePins: "下一页置顶会话",
  earlierPins: "上一页置顶会话",
  move: "移入项目",
  rename: "重命名",
  find: "查找",
  viewSteps: "显示每一步",
  viewSaid: "只看对话",
  panel: "概览",
  exportMarkdown: "导出为 Markdown",
  exporting: "正在导出…",
  exported: "已导出",
  openOwn: (agent) => `在 ${agent} 中打开`,
  openedOwn: "已在新终端窗口中打开",
  archive: "归档",
  restore: "恢复",
  delete: "删除",
  noProject: "不属于项目",
  noProjects: "暂无项目",
  offline: (machine) => `${machine} 离线`,
  departed: "已无法访问，仅可删除本设备上的副本",
  archived: "已归档",
  archivedGroup: "已归档",
  deleting: "正在删除",
  undo: "撤销",
  archivedSaid: (name) => `已归档「${name}」`,
  restoredSaid: (name) => `已恢复「${name}」`,
  movedSaid: (name, project) => (project ? `「${name}」已移入 ${project}` : `「${name}」已移出项目`),
  notArchived: "归档失败",
  notRestored: "恢复失败",
  notMoved: "移动失败",
  idle: "闲置自动压缩",
  idleFollow: "跟随智能体设置",
  idleFollowShort: "跟随",
  idleOn: "开",
  idleOff: "关",
  idleCustom: "自定义",
  idleFor: (how) => `已闲置 ${how}`,
  minutes: (n) => `${n} 分钟`,
  hours: (n) => `${n} 小时`,
  days: (n) => `${n} 天`,
  idleWhat: "只对这段对话生效；没单独设的项跟随智能体设置。",
  idleAfter: "闲置多久后",
  idleMin: "上下文至少",
  idleMinutes: "分钟",
  idleTokens: "万 token",
  idleTokensEach: 10_000,
  idleFollows: (value) => `智能体设置：${value}`,
  idleFollowUnknown: "智能体设置未读到",
  idleReset: "全部恢复跟随",
  idleDone: "完成",
  idleClose: "关闭",
  idleRange: (least, most) => `填 ${least} 到 ${most} 之间的数，留空则跟随`,
  notIdle: "设置失败",
  notRenamed: "改名失败",
  notDeleted: "删除失败",
  deleteTitle: (name) => `删除「${name}」？`,
  deleteWhat: "将从所有机器与设备中删除，无法恢复。",
  deleteParts: (host) => ["对话与附件", "各台机器上的命令与输出", host, "各设备上的副本"],
  deleteColleagues: (count) => `${count} 段派生代理会话`,
  hostRecord: (agent) => (agent === "codex" ? "Codex 的线程记录" : agent === "claude" ? "Claude Code 的会话记录" : "智能体自己的记录"),
  deleteWorking: "对话正在运行，将先停止。",
  deleteAway: (machine) => `${machine} 离线，恢复连接后删除。`,
  deleteHere: "所在机器已无法访问，仅删除本设备上的副本。",
  deleteGo: "删除",
  cancel: "取消",
  working: "正在删除…",
  failed: failure(zhProblems, "删除失败"),
  archivedNote: "已归档",
  deletedNote: "对话已删除",
};

export const enTalkMenu: TalkMenuWords = {
  more: "More",
  beside: "Open side by side",
  pin: "Pin to sidebar",
  unpin: "Unpin",
  pinned: "Pinned",
  didPin: "Pinned to sidebar",
  didUnpin: "Unpinned",
  morePins: "Next pinned conversations",
  earlierPins: "Previous pinned conversations",
  move: "Move to project",
  rename: "Rename",
  find: "Find",
  viewSteps: "Show every step",
  viewSaid: "Show only what was said",
  panel: "Overview",
  exportMarkdown: "Export as Markdown",
  exporting: "Exporting…",
  exported: "Exported",
  openOwn: (agent) => `Open in ${agent}`,
  openedOwn: "Opened in a new terminal window",
  archive: "Archive",
  restore: "Restore",
  delete: "Delete",
  noProject: "No project",
  noProjects: "No projects yet",
  offline: (machine) => `${machine} is offline`,
  departed: "No longer reachable; only this device's copy can be deleted",
  archived: "Archived",
  archivedGroup: "Archived",
  deleting: "Deleting",
  undo: "Undo",
  archivedSaid: (name) => `Archived “${name}”`,
  restoredSaid: (name) => `Restored “${name}”`,
  movedSaid: (name, project) => (project ? `Moved “${name}” to ${project}` : `Took “${name}” out of its project`),
  notArchived: "Could not archive",
  notRestored: "Could not restore",
  notMoved: "Could not move",
  idle: "Compact when idle",
  idleFollow: "As the agent's setting",
  idleFollowShort: "Follow",
  idleOn: "On",
  idleOff: "Off",
  idleCustom: "Custom",
  idleFor: (how) => `idle ${how}`,
  minutes: (n) => `${n} min`,
  hours: (n) => `${n} h`,
  days: (n) => `${n} d`,
  idleWhat: "For this conversation alone; what is not set here follows the agent's setting.",
  idleAfter: "Idle for",
  idleMin: "At least",
  idleMinutes: "minutes",
  idleTokens: "K tokens",
  idleTokensEach: 1_000,
  idleFollows: (value) => `Agent's setting: ${value}`,
  idleFollowUnknown: "The agent's setting could not be read",
  idleReset: "Follow the agent in all",
  idleDone: "Done",
  idleClose: "Close",
  idleRange: (least, most) => `A number from ${least} to ${most}, or empty to follow`,
  notIdle: "Could not set it",
  notRenamed: "Could not rename",
  notDeleted: "Could not delete",
  deleteTitle: (name) => `Delete “${name}”?`,
  deleteWhat: "It goes from every machine and device, for good.",
  deleteParts: (host) => ["Messages and attachments", "Commands and output on every machine", host, "Copies on devices"],
  deleteColleagues: (count) => (count === 1 ? "The delegated agent’s conversation" : `${count} delegated agent conversations`),
  hostRecord: (agent) => (agent === "codex" ? "Codex's thread" : agent === "claude" ? "Claude Code's session" : "The agent's own record"),
  deleteWorking: "It's working; it will be stopped first.",
  deleteAway: (machine) => `${machine} is offline; it's deleted there when it's back.`,
  deleteHere: "Its machine is no longer reachable; only this device's copy is deleted.",
  deleteGo: "Delete",
  cancel: "Cancel",
  working: "Deleting…",
  failed: failure(enProblems, "Not deleted"),
  archivedNote: "Archived",
  deletedNote: "This conversation was deleted",
};
