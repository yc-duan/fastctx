// What the settings say about taking fastctx off this computer
// (`world-gui.md`, 设置): the two ways, what each takes away and leaves, and
// how it went. Short; the longer sense of each way is a hover away.

import { enProblems, failure, zhProblems } from "./problem";

export interface RemovalWords {
  title: string;
  /** The three steps: choosing a way, seeing what it does, doing it. */
  stages: [string, string, string];
  back: string;
  /** How many of the steps are done, of all. */
  count(done: number, all: number): string;
  /** The settings' row that opens the uninstall dialog. */
  open: string;
  keep: string;
  keepWhat: string;
  keepMore: string;
  erase: string;
  eraseWhat: string;
  eraseMore: string;
  goes: string;
  stays: string;
  /** A group of things on this computer, by what they are. */
  groups: Record<RemovalGroup, string>;
  /** Taking one item away, in a few words, by its kind. */
  kinds: Record<string, string>;
  /** Why an item of a kind was left on purpose; the kernel's reason is the
   *  hover. */
  leftWhy: Record<string, string>;
  unfinished: string;
  failedRun(why: string): string;
  hubWarn(world: string): string;
  typeName(world: string): string;
  other(path: string, version: string | null): string;
  list: string;
  hideList: string;
  admin: string;
  go: string;
  goErase: string;
  again: string;
  cancel: string;
  planning: string;
  running: string;
  failed(why: string): string;
  left: string;
  allDone: string;
  finish: string;
  finishWhat: string;
  finishFailed: string;
  finishing: string;
  retry: string;
  recheck: string;
  reviewChanged: string;
  retained: string;
}

export type RemovalGroup = "start" | "hub" | "agents" | "program" | "data" | "hubs";

/** Which group each kind of item belongs to; an unknown kind goes with the
 *  program. */
export function groupOf(kind: string): RemovalGroup {
  switch (kind) {
    case "service":
    case "task":
      return "start";
    case "hub-service":
    case "firewall":
    case "hub-data":
      return "hub";
    case "agent":
    case "codex":
    case "claude":
    case "claude-cache":
    case "claude-work-cache":
    case "claude-shared-cache":
    case "claude-trust":
      return "agents";
    case "data":
    case "risk-archive":
    case "legacy":
    case "user-files":
    case "unrecognized":
    case "unremoved":
    case "removal-records":
    case "settings-backup":
    case "settings-copies":
      return "data";
    case "logout":
      return "hubs";
    default:
      return "program";
  }
}

export const zhRemoval: RemovalWords = {
  title: "卸载",
  stages: ["选择", "确认", "移除"],
  back: "返回",
  count: (done, all) => `${done} / ${all}`,
  open: "卸载 Fastctx",
  keep: "保留数据",
  keepWhat: "重新安装后继续使用",
  keepMore: "移除程序、开机服务和智能体接入。保留记录、登录和机器身份。",
  erase: "彻底移除",
  eraseWhat: "移除程序、登录和本机数据",
  eraseMore: "移除前会尝试退出已登录的网络。你改过的文件和保留的设置备份会留下。",
  goes: "移除",
  stays: "保留",
  groups: {
    start: "开机自启",
    hub: "中枢服务器",
    agents: "智能体接入",
    program: "程序",
    data: "数据",
    hubs: "中枢服务器上的本机",
  },
  kinds: {
    service: "开机服务",
    task: "计划任务",
    "hub-service": "中枢服务器的系统服务",
    firewall: "防火墙规则",
    "hub-data": "中枢服务器数据",
    agent: "智能体接入",
    codex: "Codex 接入",
    claude: "Claude Code 接入",
    "claude-cache": "Claude Code 插件缓存",
    "claude-work-cache": "Claude Code 缓存、日志与临时文件",
    "claude-shared-cache": "归属不明的 Claude Code 缓存",
    "claude-trust": "Claude Code 目录信任",
    program: "fastctx 程序",
    path: "PATH 条目",
    app: "Fastctx 应用",
    data: "记录与登录",
    "risk-archive": "风控留档",
    legacy: "旧版归档",
    logout: "退出中枢服务器",
    runtime: "运行中的进程",
    "other-program": "其他 fastctx",
    "user-files": "文件的原始版本",
    unrecognized: "不是 Fastctx 的文件",
    unremoved: "没删掉的文件",
    "removal-records": "卸载自己的记录",
    "settings-copies": "宿主设置的副本",
    "settings-backup": "个人设置备份",
    "claude-permission": "Claude 自动运行授权",
    "account-right": "「作为批处理作业登录」权限",
    linger: "systemd linger",
  },
  leftWhy: {
    data: "按你的选择保留",
    "claude-work-cache": "按你的选择保留",
    "claude-shared-cache": "归属不能确定，原样保留",
    legacy: "按你的选择保留",
    "other-program": "不归 Fastctx 管理，保持不变",
    "user-files": "保留你文件的原始版本，避免丢失之后的写入",
    unrecognized: "不是 Fastctx 写的，原样留着",
    "removal-records": "Fastctx 退出后随安装包删除",
    "settings-backup": "保留你修改过的设置备份，可能含私人信息，请自行核对",
    "settings-copies": "删除失败，其中可能含登录令牌，请手动删除",
    "claude-permission": "手动授予的权限，原值未记录，保持不变",
    "account-right": "安装前的状态未记录，保持不变",
    linger: "安装前的状态未记录，保持不变",
    program: "由 npm 或其他安装方式管理",
    app: "Fastctx 退出后由安装包移除",
  },
  unfinished: "未完成",
  failedRun: failure(zhProblems, "卸载未完成"),
  hubWarn: (world) => `本机是「${world}」的中枢服务器。彻底移除将删除该网络的所有账号、机器与项目，其他电脑将无法再连接。`,
  typeName: (world) => `输入「${world}」以确认`,
  other: (path, version) => `PATH 中另有 fastctx${version ? ` ${version}` : ""}，不会被移除：${path}`,
  list: "查看清单",
  hideList: "收起清单",
  admin: "需要管理员权限",
  go: "卸载",
  goErase: "彻底移除",
  again: "再次点击确认",
  cancel: "取消",
  planning: "正在检查…",
  running: "正在移除…",
  failed: failure(zhProblems, "无法获取移除清单"),
  left: "未能移除",
  allDone: "本机清理完成",
  retained: "已保留",
  retry: "重试",
  recheck: "重新检查",
  reviewChanged: "卸载清单有变化，请重新检查后确认。",
  finish: "关闭并卸载 Fastctx",
  finishWhat: "Fastctx 将关闭并从本机卸载",
  finishFailed: "未能启动系统卸载程序。重试只会重新启动它。",
  finishing: "正在关闭…",
};

export const enRemoval: RemovalWords = {
  title: "Uninstall",
  stages: ["Choose", "Check", "Remove"],
  back: "Back",
  count: (done, all) => `${done} / ${all}`,
  open: "Uninstall Fastctx",
  keep: "Keep data",
  keepWhat: "Pick up where you left off after reinstalling",
  keepMore: "Removes the program, startup service and agent integrations. Keeps records, logins and this machine's identity.",
  erase: "Remove everything",
  eraseWhat: "Remove the program, logins and local data",
  eraseMore: "Tries to sign out of each network first. Your edited files and saved settings backups stay on this computer.",
  goes: "Removed",
  stays: "Kept",
  groups: {
    start: "Startup",
    hub: "Hub",
    agents: "Agent integrations",
    program: "Program",
    data: "Data",
    hubs: "This computer on hubs",
  },
  kinds: {
    service: "Startup service",
    task: "Scheduled task",
    "hub-service": "Hub service",
    firewall: "Firewall rule",
    "hub-data": "Hub data",
    agent: "Agent integration",
    codex: "Codex integration",
    claude: "Claude Code integration",
    "claude-cache": "Claude Code plugin cache",
    "claude-work-cache": "Claude Code cache, logs and temporary files",
    "claude-shared-cache": "Claude Code cache with unproven ownership",
    "claude-trust": "Claude Code folder trust",
    program: "fastctx program",
    path: "PATH entry",
    app: "Fastctx app",
    data: "Records and logins",
    "risk-archive": "Risk archives",
    legacy: "Old version archives",
    logout: "Sign out of hub",
    runtime: "Running processes",
    "other-program": "Other fastctx",
    "user-files": "Original file versions",
    unrecognized: "Files that are not Fastctx's",
    unremoved: "Files not removed",
    "removal-records": "The removal's own records",
    "settings-copies": "Copies of host settings",
    "settings-backup": "Saved settings",
    "claude-permission": "Claude unattended permission",
    "account-right": "“Log on as a batch job” right",
    linger: "systemd linger",
  },
  leftWhy: {
    data: "Kept as you chose",
    "claude-work-cache": "Kept as you chose",
    "claude-shared-cache": "Ownership is unproven; kept unchanged",
    legacy: "Kept as you chose",
    "other-program": "Not managed by Fastctx, so it stays",
    "user-files": "Kept so later writes to your files are not lost",
    unrecognized: "Not written by Fastctx, so it stays",
    "removal-records": "Removed with the package once Fastctx exits",
    "settings-backup": "Backups of your settings may contain private information. Review them separately.",
    "settings-copies": "Could not be removed and may hold a login token; delete it by hand",
    "claude-permission": "Your own permission; its earlier value was not recorded, so it stays",
    "account-right": "Its state before installation was not recorded, so it stays",
    linger: "Its state before installation was not recorded, so it stays",
    program: "Managed by npm or another installer",
    app: "Removed by the package after Fastctx exits",
  },
  unfinished: "Not finished",
  failedRun: failure(enProblems, "Uninstall did not finish"),
  hubWarn: (world) => `This computer is the hub for ${world}. Removing everything deletes all its accounts, machines and projects, and no other computer will be able to connect.`,
  typeName: (world) => `Type ${world} to confirm`,
  other: (path, version) => `Another fastctx${version ? ` ${version}` : ""} on PATH will stay: ${path}`,
  list: "Show list",
  hideList: "Hide list",
  admin: "Needs administrator rights",
  go: "Uninstall",
  goErase: "Remove everything",
  again: "Click again to confirm",
  cancel: "Cancel",
  planning: "Checking…",
  running: "Removing…",
  failed: failure(enProblems, "Could not list what to remove"),
  left: "Could not remove",
  allDone: "Local cleanup complete",
  retained: "Kept",
  retry: "Try again",
  recheck: "Check again",
  reviewChanged: "The removal list changed. Review the new list to continue.",
  finish: "Close and uninstall Fastctx",
  finishWhat: "Fastctx will close and uninstall itself",
  finishFailed: "The package uninstaller did not start. Retry will only start that last step.",
  finishing: "Closing…",
};

export function forEditor(english: boolean): RemovalWords {
  const base = english ? enRemoval : zhRemoval;
  return {
    ...base,
    open: english ? "Uninstall local Fastctx" : "卸载本机 Fastctx",
    title: english ? "Uninstall local Fastctx" : "卸载本机 Fastctx",
    keepWhat: english ? "Keep data for later use" : "保留登录、记录和机器身份",
    keepMore: english ? "Stop the shared node, remove services and disconnect local agents. VS Code and the extension stay installed." :
      "停止本机共用的节点，移除服务和智能体接入。保留 VS Code 和扩展。",
    finish: english ? "Manage extension" : "管理扩展",
    finishWhat: english ? "Fastctx is paused. Use VS Code to remove the extension or reconnect to restore it." :
      "Fastctx 已暂停。可在 VS Code 中移除扩展，也可通过重新连接恢复使用。",
    finishing: english ? "Opening extensions…" : "正在打开扩展页…",
    finishFailed: english ? "Open Extensions and search for Fastctx." : "请在 VS Code 扩展页搜索 Fastctx。",
  };
}
