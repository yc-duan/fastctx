import type { LongTextWords } from "../conversation/long-text";
import type { OutputLimit } from "../world/logins";
import { enResult, zhResult } from "./change-result";
import { enDisclose, zhDisclose, type DiscloseWords } from "./disclose-words";
import { enProblems, known, zhProblems } from "./problem";

export interface AgentChangeWords {
  applyTitle(who: string, machine: string): string;
  removeTitle(who: string, machine: string): string;
  putIn: string;
  putInWhat: string;
  putInTags: string[];
  turnOff: string;
  turnOffWhat(agent: string): string;
  turnOffTags(agent: string): string[];
  leave: string;
  leaveWhat: string;
  leaveTags: string[];
  restore: string;
  restoreWhat: string;
  kept: string;
  keepsWhat: string;
  openSessions(agent: string, name: string, into: boolean): string;
  permission: string;
  programs: string;
  programsWhat: string;
  details: string;
  hideDetails: string;
  reading: string;
  created: string;
  changed: string;
  removed: string;
  withheld: string;
  raise(limit: OutputLimit): string;
  /** Said when what the user changed of the World's lines goes back. */
  takeBack: string;
  /** A change's lines, as a conversation says them. */
  lines: LongTextWords & { unchanged(n: number): string };
  steps: { program: string; command(command: string): string; files: string; check(scope: string): string };
  cancel: string;
  apply: string;
  remove: string;
  close: string;
  done: string;
  removedDone: string;
  /** A change that did not happen, in the interface's words; the
   *  kernel's own reason goes in the hover. */
  failed(reason: string): string;
  previewFailed: string;
  result: typeof zhResult;
  elsewhere(machine: string): string;
  /** The window told as cards, from a node that works the change out so. */
  disclose: DiscloseWords;
}

export const zhAgentChange: AgentChangeWords = {
  applyTitle: (who, machine) => `接入 ${machine} 上的 ${who}`,
  removeTitle: (who, machine) => `移除 ${machine} 上的 ${who}`,
  putIn: "启用",
  putInWhat: "Fastctx 的 run：执行命令、查看文件与图片、修改文件、访问其他机器",
  putInTags: ["run"],
  turnOff: "停用",
  turnOffWhat: (agent) => (agent === "claude" ? "它自带的 Bash（Windows 上连同 PowerShell）" : "它自带的 shell"),
  turnOffTags: (agent) => (agent === "claude" ? ["Bash", "PowerShell"] : ["shell"]),
  leave: "不变",
  leaveWhat: "其余一切：读写文件、查看图片、待办、子代理、插件、联网搜索",
  leaveTags: ["写文件", "待办", "子代理", "联网搜索"],
  restore: "还原",
  restoreWhat: "按记录还原接入时的改动",
  kept: "保留",
  keepsWhat: "此后的手动改动",
  openSessions: (agent, name, into) =>
    into
      ? agent === "claude"
        ? "已开启的 Claude Code 会话即刻停用自带的 Bash，重新打开后方可使用 run"
        : `已开启的 ${name} 会话需重新打开，方可使用 run`
      : "已开启的会话需重新打开，方可恢复自带的工具",
  permission: "Fastctx 发起的 Claude 对话此后不再逐项请求批准命令与文件改动；你自行开启的会话仍逐项请求",
  programs: "程序",
  programsWhat: "使用此登录的程序一并获得 run",
  details: "详情",
  hideDetails: "收起详情",
  reading: "正在计算改动",
  created: "新建",
  changed: "修改",
  removed: "删除",
  withheld: "可能含个人设置，不予显示",
  lines: { more: (n) => `+ ${n.toLocaleString("zh-CN")} 行`, less: "− 收起", full: "整屏查看", english: false, unchanged: (n) => `${n} 行未改动` },
  raise: (limit) => `将输出上限从 ${limit.current.toLocaleString("zh-CN")} 调至 ${limit.requested.toLocaleString("zh-CN")}（${limit.location}，所有工具共用）`,
  takeBack: "改动过的 Fastctx 配置恢复为当前版本的写法，文件其余部分不变",
  steps: { program: "安置程序", command: (command) => `运行 ${command}`, files: "修改配置与说明", check: (scope) => `核对 ${scope}` },
  cancel: "取消",
  apply: "接入",
  remove: "移除",
  close: "关闭",
  done: "已接入",
  removedDone: "已移除",
  failed: (reason) => known(reason, zhProblems) ?? "未能完成",
  previewFailed: "无法计算改动",
  elsewhere: (machine) => `由 ${machine} 自行修改`,
  result: zhResult,
  disclose: zhDisclose,
};

export const enAgentChange: AgentChangeWords = {
  applyTitle: (who, machine) => `Connect ${who} on ${machine}`,
  removeTitle: (who, machine) => `Remove ${who} on ${machine}`,
  putIn: "Puts in",
  putInWhat: "Fastctx's run: commands, files and images, edits, other machines",
  putInTags: ["run"],
  turnOff: "Turns off",
  turnOffWhat: (agent) => (agent === "claude" ? "Its own Bash (and PowerShell on Windows)" : "Its own shell"),
  turnOffTags: (agent) => (agent === "claude" ? ["Bash", "PowerShell"] : ["shell"]),
  leave: "Leaves",
  leaveWhat: "Everything else: reading and writing files, images, to-dos, subagents, plugins, web search",
  leaveTags: ["Write tools", "To-dos", "Subagents", "Web search"],
  restore: "Puts back",
  restoreWhat: "What connecting changed, from its record",
  kept: "Keeps",
  keepsWhat: "What you changed since",
  openSessions: (agent, name, into) =>
    into
      ? agent === "claude"
        ? "Claude Code sessions already open lose their own Bash at once and get run once reopened"
        : `${name} sessions already open get run once reopened`
      : "Sessions already open get their own tools back once reopened",
  permission: "Claude conversations Fastctx opens stop asking you to approve each command and edit; sessions you open ask as before",
  programs: "Programs",
  programsWhat: "Programs using this login get run too",
  details: "Details",
  hideDetails: "Hide details",
  reading: "Computing the changes",
  created: "New",
  changed: "Changed",
  removed: "Removed",
  withheld: "May be your own value; not shown",
  lines: { more: (n) => `+ ${n.toLocaleString("en")} lines`, less: "− show less", full: "Full screen", english: true, unchanged: (n) => (n === 1 ? "1 unchanged line" : `${n} unchanged lines`) },
  raise: (limit) => `Raise the output limit from ${limit.current.toLocaleString("en")} to ${limit.requested.toLocaleString("en")} (${limit.location}, shared by every tool)`,
  takeBack: "What you changed of Fastctx's lines goes back to how this version writes them; the rest of each file stays",
  steps: { program: "Put the program in place", command: (command) => `Run ${command}`, files: "Change settings and guidance", check: (scope) => `Check ${scope}` },
  cancel: "Cancel",
  apply: "Connect",
  remove: "Remove",
  close: "Close",
  done: "Connected",
  removedDone: "Removed",
  failed: (reason) => known(reason, enProblems) ?? "Failed",
  previewFailed: "Could not compute the changes",
  elsewhere: (machine) => `${machine} makes the change itself`,
  result: enResult,
  disclose: enDisclose,
};
