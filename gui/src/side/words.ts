// The words of the panel beside a conversation, the goal's bar above the
// input, and the pages the panel holds.

import { en, zh } from "../words";
import { inEditor } from "../world/editor";
import { enTeam, zhTeam, type TeamWords } from "../teams/words";
import type { GoalStatus, NodeState, PausedBy } from "./types";

export interface SideWords {
  syncFailed: string;
  retry: string;
  /** The conversation's own parts, each a word in the side's first line. */
  pages: { plan: string; goal: string; collab: string; history: string; files: string };
  /** The side's first page: the parts at a glance. */
  home: {
    name: string;
    none: string;
    /** What the menu that chooses the overview's cards is called. */
    shows: string;
    /** Said where every card was put away. */
    hidden: string;
    /** Said in a card's place while it stands in a window of its own. */
    away: string;
    layout: string;
    focus(name: string): string;
    overview: string;
    hint: string;
    sizes: Record<"auto" | "half" | "full", string>;
    height(name: string): string;
    resize(name: string): string;
    pixels: string;
    earlier(name: string): string;
    later(name: string): string;
    restore: string;
    done: string;
  };
  /** A file read in the side, on a tab of its own. */
  file: FileWords;
  /** The switch that opens the side, and the act that shuts it. */
  panel: string;
  shut: string;
  /** The line between the side and the conversation, dragged. */
  resize: string;
  close: string;
  /** A tab's conversation opened as the page's own. */
  openMain: string;
  /** Said where a conversation dragged from the list would open. */
  dropHere: string;
  /** The side's "⋯", and each place it may stand at, in it. */
  more: string;
  docks: { right: string; bottom: string; left: string };
  /** A card in a window of its own: the act that takes it out, the one
   *  that puts it back into the side, and the one that calls its window
   *  forward. */
  board: { out: string; back: string; front: string };
  /** How another conversation comes into the side, said until one has. */
  dropHint: string;
  /** How far along the plan is, on its tab. */
  planCount: (reached: number, stops: number) => string;
  /** A side conversation's name where it has none yet. */
  sideTalk: string;
  where: WhereWords;
  goal: GoalWords;
  collab: CollabWords;
}

/** Where the conversation works, in the desk's corner and pulled out. */
export interface WhereWords {
  /** Its name, said on hover and to a screen reader. */
  title: string;
  /** How many more places it works in than its line names. */
  more: (n: number) => string;
  /** A computer away now, said on hover alone: it is drawn in grey. */
  away: string;
  /** One of another account assisting the user: whose agent it is. */
  from: (who: string) => string;
  /** A folder on this computer, shown in the system's own window. */
  reveal: string;
  /** The account's MCP servers it starts with, each a switch. */
  mcp: string;
  /** Under them: when a change takes. */
  mcpNext: string;
  mcpFailed: string;
}

export interface FileWords {
  /** Opens the file with this device's program for its kind. */
  outside: string;
  reading: string;
  /** The machine has no file there. */
  missing: string;
  /** It could not be read; the original goes on hover. */
  failed: string;
  /** The way to it broke; it comes on once the way is back. */
  interrupted: string;
}

export interface GoalWords {
  /** The bar's name of a goal in each state. */
  bar: Record<GoalStatus, string>;
  /** The page's word for each state. */
  states: Record<GoalStatus, string>;
  paused: (by: PausedBy, until: string | null) => string;
  pause: string;
  resume: string;
  clear: string;
  expand: string;
  cleared: string;
  undo: string;
  /** What the user did to the goal did not go through. */
  failed: string;
  /** The goal changed elsewhere before what the user did reached it. */
  changed: string;
  discard: string;
  saving: string;
  /** The empty field's placeholder, and its act. */
  ask: string;
  start: string;
  save: string;
  /** A goal that is never done, as it is set and as it stands; the bar's
   *  name for it, and the one sentence saying what it is. */
  standing: string;
  barStanding: string;
  standingTip: string;
  /** Why a standing goal was paused: twice it stopped with nothing left to
   *  wake it. */
  unwokenWhy: string;
  /** The goals the conversation had before, how each ended, and when. */
  earlier: string;
  outcome: { done: string; dropped: string };
  span: (from: string, to: string) => string;
  separator: string;
  /** The agent's account of a goal done or blocked. */
  done: string;
  blocked: string;
  /** The goal's review, last it looked. */
  review: string;
  reviewedAt: (at: string) => string;
  looked: string;
  saw: string;
  thinks: string;
  worked: (ms: number) => string;
  /** A moment, said as a clock's time, or with its day when not today. */
  at: (ms: number, now: number) => string;
}

export interface CollabWords {
  team: TeamWords;
  empty: string;
  states: Record<NodeState, string>;
  goal: Record<GoalStatus, string>;
  /** How long one worked, to the second while it works. */
  took: (ms: number) => string;
  /** The clock's two ends: how long ago it begins, and now. */
  ago: (span: string) => string;
  now: string;
  /** What their cards are named: the colleagues it asked, the host's own
   *  agents it sent, and the conversations branched off it. */
  groups: { colleagues: string; agents: string; side: string };
  began: (at: string) => string;
  tokens: (n: number) => string;
  steps: (n: number) => string;
  /** Between the facts of one line said when pointed at. */
  separator: string;
  /** To the row of the call that sent one of the host's agents. */
  jump: string;
  /** From one of the host's agents back to who works with the conversation. */
  back: string;
  /** How many work now, said on the team's tab. */
  atWork: (n: number) => string;
}

function clock(ms: number, now: number, locale: string, today: string, tomorrow: string): string {
  const day = new Date(ms);
  const time = day.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit", hour12: false });
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  const days = Math.floor((ms - start.getTime()) / 86_400_000);
  if (days === 0) return today ? `${today} ${time}` : time;
  if (days === 1) return `${tomorrow} ${time}`;
  return `${day.toLocaleDateString(locale, { month: "short", day: "numeric" })} ${time}`;
}

export const zhSide: SideWords = {
  pages: { plan: "计划", goal: "目标", collab: "协作", history: "笔记", files: "文件" },
  syncFailed: "暂时无法同步",
  retry: "重试",
  home: {
    name: "概览", none: "这段对话还没有可显示的内容", shows: "侧栏显示的内容", hidden: "卡片已隐藏", away: inEditor() ? "在标签页中" : "在独立窗口",
    focus: (name) => `单独查看${name}`, overview: "返回概览",
    layout: "侧栏布局", hint: "拖动卡片底边调高，布局在本机共用。",
    sizes: { auto: "自动", half: "半栏", full: "整栏" },
    height: (name) => `${name}高度`, resize: (name) => `拖动调整${name}高度，双击恢复自动`,
    pixels: "自定高度（像素）", earlier: (name) => `上移${name}`, later: (name) => `下移${name}`,
    restore: "全部恢复自动高度", done: "完成",
  },
  file: { outside: "用默认程序打开", reading: "读取中…", missing: "找不到这个文件", failed: "读取失败", interrupted: "连接中断，正在重连…" },
  panel: "侧面板",
  shut: "收起侧面板",
  resize: "调整侧面板宽度",
  close: "关闭",
  openMain: "在主区打开",
  dropHere: "分屏",
  more: "更多",
  docks: { right: "停靠右侧", bottom: "停靠底部", left: "停靠左侧" },
  board: inEditor()
    ? { out: "在编辑区单独打开", back: "放回对话", front: "切到它的标签页" }
    : { out: "拉出为独立窗口", back: "放回侧栏", front: "切到它的窗口" },
  dropHint: "拖入对话以分屏查看",
  planCount: (reached, stops) => `${reached}/${stops}`,
  sideTalk: "侧边对话",
  where: {
    title: "所在的电脑与文件夹",
    more: (n) => `+${n}`,
    away: "离线",
    from: (who) => `来自 ${who}`,
    reveal: "在文件夹中显示",
    mcp: "MCP",
    mcpNext: "开关在对话下次启动时生效",
    mcpFailed: "未能更改",
  },
  goal: {
    bar: { active: "进行中的目标", paused: "已暂停", blocked: "阻碍", complete: "已完成" },
    states: { active: "进行中", paused: "已暂停", blocked: "阻碍", complete: "已完成" },
    paused: (by, until) =>
      by === "pending" ? "正在同步暂停状态" : by === "quota"
        ? until
          ? `额度用完，${until} 继续`
          : "额度用完"
        : by === "unwoken"
          ? "无唤醒条件"
          : by === "world"
            ? "已停止，待决定"
            : by === "agent"
              ? "智能体暂停"
              : "手动暂停",
    pause: "暂停",
    resume: "继续",
    clear: "清除",
    expand: "展开",
    cleared: "目标已清除",
    undo: "撤回",
    failed: "目标修改失败",
    changed: "目标已在别处修改，请确认后再改",
    discard: "取消",
    saving: "正在保存",
    ask: "描述目标",
    start: "设为目标",
    save: "保存",
    standing: "持续",
    barStanding: "持续目标",
    standingTip: "无完成条件：每次停止时留下唤醒条件，继续执行",
    unwokenWhy: "连续两次停止且未留下唤醒条件",
    earlier: "历史目标",
    outcome: { done: "已完成", dropped: "已放弃" },
    span: (from, to) => `${from} 到 ${to}`,
    separator: "，",
    done: "完成说明",
    blocked: "阻碍说明",
    review: "目标复核",
    reviewedAt: (at) => `${at} 查看`,
    looked: "查看",
    saw: "发现",
    thinks: "认为",
    worked: (ms) => {
      const minutes = Math.floor(ms / 60_000);
      if (minutes < 1) return "不到 1 分";
      if (minutes < 60) return `${minutes} 分`;
      const hours = Math.floor(minutes / 60);
      if (hours < 48) return minutes % 60 ? `${hours} 小时 ${minutes % 60} 分` : `${hours} 小时`;
      return hours % 24 ? `${Math.floor(hours / 24)} 天 ${hours % 24} 小时` : `${Math.floor(hours / 24)} 天`;
    },
    at: (ms, now) => clock(ms, now, "zh-CN", "", "明天"),
  },
  collab: {
    team: zhTeam,
    empty: "暂无派生代理或子代理",
    states: { working: "工作中", waiting: "等待回复", queued: zhTeam.states.queued, done: "本轮已结束", failed: "失败", stopped: "已停止", idle: "空闲", unknown: "状态未知" },
    goal: { active: "进行中", paused: "已暂停", blocked: "阻碍", complete: "已完成" },
    took: zh.took,
    ago: (span) => `${span}前`,
    now: "现在",
    groups: { colleagues: "派生代理", agents: "子代理", side: "侧边对话" },
    began: (at) => `${at} 开始`,
    tokens: (n) => (n >= 10_000 ? `${(n / 10_000).toFixed(1)} 万 token` : `${n} token`),
    steps: (n) => `${n} 步`,
    separator: "，",
    jump: "前往",
    back: "返回协作",
    atWork: (n) => `${n} 个工作中`,
  },
};

export const enSide: SideWords = {
  pages: { plan: "Plan", goal: "Goal", collab: "Team", history: "Notes", files: "Files" },
  syncFailed: "Sync interrupted",
  retry: "Retry",
  home: {
    name: "Overview", none: "Nothing to show in this conversation yet", shows: "What the side shows", hidden: "Cards are hidden", away: inEditor() ? "In editor tab" : "In its own window",
    focus: (name) => `Focus on ${name}`, overview: "Back to overview",
    layout: "Panel layout", hint: "Drag a card’s bottom edge to resize it. All conversations on this device share this layout.",
    sizes: { auto: "Auto", half: "Half", full: "Full" },
    height: (name) => `${name} height`, resize: (name) => `Drag to resize ${name}. Double-click to reset.`,
    pixels: "Custom height in pixels", earlier: (name) => `Move ${name} up`, later: (name) => `Move ${name} down`,
    restore: "Reset all heights", done: "Done",
  },
  file: { outside: "Open with default app", reading: "Reading…", missing: "File not found", failed: "Could not read this file", interrupted: "Disconnected, reconnecting…" },
  panel: "Side panel",
  shut: "Close the side panel",
  resize: "Resize the side panel",
  close: "Close",
  openMain: "Open as the main conversation",
  dropHere: "Split view",
  more: "More",
  docks: { right: "On the right", bottom: "At the foot", left: "On the left" },
  board: inEditor()
    ? { out: "Open in its own editor tab", back: "Return to conversation", front: "Show editor tab" }
    : { out: "Pull out into its own window", back: "Put back into the side", front: "Go to its window" },
  dropHint: "Drag a conversation here to split the view",
  planCount: (reached, stops) => `${reached}/${stops}`,
  sideTalk: "Side conversation",
  where: {
    title: "Computer and folders it works in",
    more: (n) => `+${n}`,
    away: "Offline",
    from: (who) => `From ${who}`,
    reveal: "Show in folder",
    mcp: "MCP",
    mcpNext: "Takes effect from the conversation's next start",
    mcpFailed: "Not changed",
  },
  goal: {
    bar: { active: "Goal", paused: "Paused", blocked: "Blocked", complete: "Done" },
    states: { active: "Under way", paused: "Paused", blocked: "Blocked", complete: "Done" },
    paused: (by, until) =>
      by === "pending" ? "Syncing pause" : by === "quota"
        ? until
          ? `Out of quota, goes on at ${until}`
          : "Out of quota"
        : by === "world"
          ? "Stopped; needs a decision"
          : by === "agent"
            ? "Paused by agent"
            : "Paused manually",
    pause: "Pause",
    resume: "Resume",
    clear: "Clear",
    expand: "Expand",
    cleared: "Goal cleared",
    undo: "Undo",
    failed: "Could not change the goal",
    changed: "The goal changed elsewhere. Review the latest version.",
    discard: "Cancel",
    saving: "Saving",
    ask: "Describe the goal",
    start: "Set as goal",
    save: "Save",
    standing: "Standing",
    barStanding: "Standing goal",
    standingTip: "No end condition: each stop leaves a wake-up condition and work resumes",
    unwokenWhy: "Stopped twice in a row with no wake-up condition",
    earlier: "Earlier goals",
    outcome: { done: "Done", dropped: "Put down" },
    span: (from, to) => `${from} to ${to}`,
    separator: ", ",
    done: "How it was done",
    blocked: "What blocks it",
    review: "Goal review",
    reviewedAt: (at) => `Looked at ${at}`,
    looked: "Looked at",
    saw: "Saw",
    thinks: "Thinks",
    worked: (ms) => {
      const minutes = Math.floor(ms / 60_000);
      if (minutes < 1) return "under a minute";
      if (minutes < 60) return `${minutes} min`;
      const hours = Math.floor(minutes / 60);
      if (hours < 48) return minutes % 60 ? `${hours} h ${minutes % 60} min` : `${hours} h`;
      return hours % 24 ? `${Math.floor(hours / 24)} d ${hours % 24} h` : `${Math.floor(hours / 24)} d`;
    },
    at: (ms, now) => clock(ms, now, "en-GB", "", "tomorrow"),
  },
  collab: {
    team: enTeam,
    empty: "No delegated agents or subagents yet",
    states: { working: "Working", waiting: "Waiting for you", queued: enTeam.states.queued, done: "Turn ended", failed: "Failed", stopped: "Stopped", idle: "Idle", unknown: "Status unknown" },
    goal: { active: "Under way", paused: "Paused", blocked: "Blocked", complete: "Done" },
    took: en.took,
    ago: (span) => `${span} ago`,
    now: "now",
    groups: { colleagues: "Delegated agents", agents: "Subagents", side: "Side conversations" },
    began: (at) => `Began ${at}`,
    tokens: (n) => (n >= 1000 ? `${(n / 1000).toFixed(1)}k tokens` : `${n} tokens`),
    steps: (n) => `${n} step${n === 1 ? "" : "s"}`,
    separator: ", ",
    jump: "Open",
    back: "Back to the team",
    atWork: (n) => `${n} at work`,
  },
};
