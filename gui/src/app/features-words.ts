// What the features pages say (`world-gui.md`, 功能): a name and one line
// per feature, what is said under its film, the settings' labels.

import type { GlyphName } from "../conversation/glyphs";
import type { CollaborationWords } from "../film/collaboration";
import type { HistoryFilmWords } from "../film/history";
import type { WorkbenchWords } from "../film/workbench";
import type { PresetKind } from "../world/collab";

export interface FeaturesWords {
  title: string;
  on: string;
  off: string;
  coming: string;
  turnOn: string;
  turnOff: string;
  /** The light way off at the foot of a feature's page: "关闭工作台". */
  turnOffNamed(name: string): string;
  /** The question asked before it is. */
  offTitle(name: string): string;
  /** The page shown once a feature is turned on. */
  enabled(name: string): string;
  back: string;
  replay: string;
  /** Closes the film watched over the page. */
  closeFilm: string;
  /** The workbench: talking with the agents in the interface. */
  /** `after` is what the interface gained with it; `offWhat`, what folds
   *  away and what carries on once it is off. */
  conversations: { name: string; line: string; film: WorkbenchWords; after: string; offWhat: string };
  collaboration: { name: string; line: string; film: CollaborationWords; gives: [GlyphName, string][]; after: string; offWhat: string };
  /** History (`world-history.md`): a switch, and no settings. `unread`
   *  when the switch cannot be read; `hubOld` where the hub cannot keep it. */
  history: { name: string; line: string; film: HistoryFilmWords; gives: [GlyphName, string][]; after: string; offWhat: string; unread: string; hubOld: string };
  /** While the settings are being read. */
  reading: string;
  retry: string;
  callers: string;
  callersSaid: string;
  /** The presets of model collaboration (`collab-feature.ts`). */
  presets: PresetWords;
  /** The sheet the callers are chosen on (`callers-sheet.ts`). */
  callersSheet: { close: string; seek: string; all: string; none: string; noMatch: string; away: string; count(chosen: number): string };
  name: string;
  namePattern: string;
  useWhen: string;
  login: string;
  model: string;
  modelDefault: string;
  effort: string;
  screen: string;
  screenSaid: string;
  atOnce: string;
  /** Under the pointer on the limit's name. */
  atOnceSaid: string;
  noLimit: string;
  removeCallee: string;
  promptReset: string;
  rulesHint: string;
  now: string;
  nobodyNow: string;
  /** "for Claude desktop". */
  workingFor(asker: string): string;
  save: string;
  saved: string;
  openCodex: string;
  noAccount: string;
  /** On a computer in no network, where the switch would be: it asks
   *  colleagues only in one (`world-colleagues.md`). */
  alone: string;
  newNetwork: string;
  joinNetwork: string;
  unavailable: string;
  failed(why: string): string;
  noLogins: string;
}

/** The presets: their list, and the sheet one is written on
 *  (`preset-sheet.ts`). */
export interface PresetWords {
  title: string;
  add: string;
  /** Opens the sheet the callers are chosen on. */
  choose: string;
  kinds: Record<PresetKind, string>;
  /** What each of the World's presets does, where its account wrote no
   *  line of its own. */
  lines: Record<PresetKind, string>;
  none: string;
  /** Where the callers would be, while none is chosen. */
  nobody: string;
  /** Where the hub keeps no presets yet. */
  hubOld: string;
  /** The rules every preset is given. */
  rulesAll: string;
  /** How many of every preset's colleagues together one conversation has
   *  at work at once; `inAllSaid` under the pointer. */
  inAll: string;
  inAllSaid: string;
  newTitle: string;
  /** "研究与审查预设". */
  editTitle(kind: string): string;
  /** Which preset a new one starts from. */
  startFrom: string;
  taken: string;
  useHint: string;
  useNeeded: string;
  loginNeeded: string;
  /** The text a preset's callers are given: `promptSaid` under the
   *  pointer, `promptHint` while it is empty. */
  prompt: string;
  promptSaid: string;
  promptHint: string;
  /** What the account adds to the rules of one of the World's presets. */
  addedRules: string;
  addedRulesHint: string;
  /** The rules of one of the account's own. */
  ownRules: string;
  ownRulesHint: string;
  more: string;
  allowed: string;
  refused: string;
  close: string;
  removeTitle(name: string): string;
  removeWhat: string;
}

export const zhFeatures: FeaturesWords = {
  title: "功能",
  on: "已开启",
  off: "未开启",
  coming: "开发中",
  turnOn: "开启",
  turnOff: "关闭",
  turnOffNamed: (name) => `关闭${name}`,
  offTitle: (name) => `关闭${name}？`,
  enabled: (name) => `${name}已开启`,
  back: "返回",
  replay: "重播",
  closeFilm: "关闭",
  conversations: {
    name: "工作台",
    line: "Codex、Claude Code 的图形界面，支持其他电脑与手机",
    film: {
      captions: [
        "在其他界面中，智能体经 run 完成的工作只是一段文字",
        "工作台清楚呈现每一步：运行了什么、修改了哪些行、在哪台机器",
        "其他电脑上的智能体，在此打开，如同在本机",
        "离开电脑时，可在手机上继续查看与回复",
      ],
      thought: "Thought for 4s",
      ran: "运行",
      edited: "修改",
      approve: "待批准",
    },
    after: "首页、新对话、项目与对话已在侧栏",
    offWhat: "侧栏中的首页、新对话、项目与对话将收起。已有对话及其任务照常运行，可在「存储与同步」中管理数据。",
  },
  collaboration: {
    name: "模型协作",
    line: "智能体将需求交给 GPT 完成",
    film: { captions: ["与智能体共同完成一件作品", "其中所需的一部分，交给 GPT", "GPT 在自己的机器上完成", "交回后并入整体"] },
    gives: [
      ["page", "附带现成的协作说明，指导智能体如何向\u00a0GPT\u00a0提出需求，可编辑"],
      ["colleague", "委派、过程中的消息与结果都在对话中，无需手动操作"],
    ],
    after: "所选调用方的对话中已加入请 GPT 的工具",
    offWhat: "智能体的对话中不再提供请 GPT 的工具；此处设置保留，重新开启后恢复。",
  },
  history: {
    name: "笔记",
    line: "项目与对话留给后来者的记录",
    film: { captions: ["对话将经过、决定与否决的事项记入笔记", "次日接手的模型，无论来自哪一家", "检索即可找到那一行，继续推进", "每台电脑上各有一份纯文本"] },
    gives: [
      ["journal", "每个项目一本，每段不属于项目的对话一本；由模型撰写，也可手动编辑"],
      ["search", "纯文本存于每台电脑，任何厂商的模型均可用\u00a0rg\u00a0读取"],
    ],
    after: "对话角落与项目页中已显示笔记；模型自下一轮起获取笔记列表",
    offWhat: "对话中的模型不再读取笔记，界面入口收起；已写的笔记全部保留，重新开启后恢复。",
    unread: "无法读取笔记开关",
    hubOld: "本网络的中枢暂不支持此开关，更新中枢后可用",
  },
  reading: "正在读取设置",
  retry: "重试",
  callers: "调用方",
  callersSaid: "这些智能体的对话中将提供请同事的工具",
  presets: {
    title: "预设",
    add: "添加",
    choose: "选择",
    kinds: { review: "研究与审查", scout: "探子", own: "自定义" },
    lines: {
      review: "审代码与设计、查事实、试做法、写报告；独立完成，交回事实",
      scout: "快而广的只读探查、定位与检索；交回带出处的结论",
      own: "",
    },
    none: "暂无预设",
    nobody: "尚未选择",
    hubOld: "中枢更新后，方可开关预设、使用探子与自定义预设",
    rulesAll: "给所有预设的规则",
    inAll: "每个会话合计同时最多",
    inAllSaid: "同一会话请来的所有预设合计；超过此数时，新的请求等待其中一项完成后开始",
    newTitle: "新预设",
    editTitle: (kind) => `${kind}预设`,
    startFrom: "起步于",
    taken: "该名称已被使用",
    useHint: "一句话，供调用它的模型选择",
    useNeeded: "请填写使用时机",
    loginNeeded: "请选择登录",
    prompt: "给调用方的说明",
    promptSaid: "随请 GPT 的工具交给调用它的模型：何时用、怎样用",
    promptHint: "何时请它、怎样交代、交回的内容如何使用",
    addedRules: "附加规则",
    addedRulesHint: "附在此预设自带的规则之后",
    ownRules: "给它的规则",
    ownRulesHint: "它做什么、怎样做、交回什么",
    more: "更多",
    allowed: "允许",
    refused: "不允许",
    close: "关闭",
    removeTitle: (name) => `移除预设 ${name}？`,
    removeWhat: "其设置与文字一并删除；进行中的协作不受影响。",
  },
  callersSheet: { close: "关闭", seek: "搜索机器或账号", all: "全选", none: "全不选", noMatch: "无匹配项", away: "未连接", count: (chosen) => `已选 ${chosen}` },
  name: "名称",
  namePattern: "小写字母、数字或连字符",
  useWhen: "使用时机",
  login: "登录",
  model: "模型",
  modelDefault: "默认",
  effort: "推理强度",
  screen: "操作屏幕",
  screenSaid: "可操作该电脑的屏幕与浏览器",
  atOnce: "同时最多",
  atOnceSaid: "同一会话超过此数时，新的请求等待其中一项完成后开始",
  noLimit: "不限",
  removeCallee: "移除",
  promptReset: "恢复默认",
  rulesHint: "每次请求时附带，例如禁止事项、服务器的承载上限",
  now: "此刻",
  nobodyNow: "暂无进行中的协作",
  workingFor: (asker) => `为 ${asker} 工作`,
  save: "保存",
  saved: "已保存",
  openCodex: "已打开的 Codex 对话需重新连接后生效",
  noAccount: "登录账号后可用",
  alone: "加入网络后可用",
  newNetwork: "新建网络",
  joinNetwork: "加入网络",
  unavailable: "无法读取模型协作设置",
  failed: () => "保存失败",
  noLogins: "暂无可用的智能体",
};

export const enFeatures: FeaturesWords = {
  title: "Features",
  on: "On",
  off: "Off",
  coming: "In development",
  turnOn: "Turn on",
  turnOff: "Turn off",
  turnOffNamed: (name) => `Turn off ${name}`,
  offTitle: (name) => `Turn off ${name}?`,
  enabled: (name) => `${name} is on`,
  back: "Back",
  replay: "Watch again",
  closeFilm: "Close",
  conversations: {
    name: "Workbench",
    line: "A clear interface for Codex and Claude Code, from any computer or your phone",
    film: {
      captions: [
        "Elsewhere, an agent's work through run is a wall of text",
        "The workbench draws each step: what ran, which lines changed, on which machine",
        "An agent on another computer opens here, as if on this one",
        "Step away, and keep watching and answering it on your phone",
      ],
      thought: "Thought for 4s",
      ran: "Ran",
      edited: "Edited",
      approve: "Needs your OK",
    },
    after: "Home, new conversations, projects and conversations are in the sidebar",
    offWhat: "Hides Home, new conversations, projects and conversations from the sidebar. Existing conversations and tasks continue. Manage their data in Storage & sync.",
  },
  collaboration: {
    name: "Model collaboration",
    line: "An agent asks a GPT for what it wants, and the GPT makes it",
    film: { captions: ["You and an agent build something together", "What it wants, it asks a GPT for", "The GPT makes it on its own machine", "It comes back and joins the whole"] },
    gives: [
      ["page", "A ready collaboration text teaches the agent how to wish for what it wants; you can edit it"],
      ["colleague", "Asking, what it says on the way and what comes back all happen in the conversation, with no steps for you"],
    ],
    after: "The callers you choose get the tools to ask a GPT in their conversations",
    offWhat: "Conversations no longer get the tools to ask a GPT; these settings stay for when you turn it on again.",
  },
  history: {
    name: "Notes",
    line: "What projects and conversations leave for whoever comes next",
    film: {
      captions: [
        "A conversation writes down what happened, what was decided and what was let go",
        "The next day a model wakes to the same work, from whichever vendor",
        "One search finds the line, and it carries on",
        "On every computer, a plain text file",
      ],
    },
    gives: [
      ["journal", "One for each project and one for each conversation outside a project; models write them, and so can you"],
      ["search", "Plain text on each of your computers, read with rg by any vendor's model"],
    ],
    after: "Conversations and projects show their notes; models get their list from their next turn",
    offWhat: "Models in conversations no longer get the notes, and their ways in fold away; every note written stays, as it is, for when you turn them on again.",
    unread: "Could not read the notes switch",
    hubOld: "This network's hub cannot keep this switch yet; update the hub to use it",
  },
  reading: "Reading the settings",
  retry: "Retry",
  callers: "Callers",
  callersSaid: "Conversations with these agents get the tools to ask a colleague",
  presets: {
    title: "Presets",
    add: "Add",
    choose: "Choose",
    kinds: { review: "Research & review", scout: "Scout", own: "Custom" },
    lines: {
      review: "Reviews code and designs, checks facts, tries approaches, writes reports; works apart and hands back facts",
      scout: "Quick, wide, read-only finding and searching; hands back findings with their sources",
      own: "",
    },
    none: "No presets",
    nobody: "None chosen",
    hubOld: "Update the hub to switch presets, and to use the scout and presets of your own",
    rulesAll: "Rules for every preset",
    inAll: "At once per conversation, in all",
    inAllSaid: "Every preset one conversation asks, together; past this, a new colleague waits until one at work is done",
    newTitle: "New preset",
    editTitle: (kind) => `${kind} preset`,
    startFrom: "Start from",
    taken: "This name is in use",
    useHint: "One line the calling model chooses it by",
    useNeeded: "Say when to use it",
    loginNeeded: "Choose a login",
    prompt: "Text for callers",
    promptSaid: "Given to the calling model with the tools to ask a GPT: when to use it and how",
    promptHint: "When to ask it, what to tell it, how to use what comes back",
    addedRules: "Added rules",
    addedRulesHint: "Follow the rules this preset comes with",
    ownRules: "Its rules",
    ownRulesHint: "What it does, how it works, what it hands back",
    more: "More",
    allowed: "Allowed",
    refused: "Not allowed",
    close: "Close",
    removeTitle: (name) => `Remove the preset ${name}?`,
    removeWhat: "Its settings and texts are deleted; colleagues at work carry on.",
  },
  callersSheet: { close: "Close", seek: "Search machines or accounts", all: "All", none: "None", noMatch: "No matches", away: "Not connected", count: (chosen) => `${chosen} chosen` },
  name: "Name",
  namePattern: "Lowercase letters, digits or hyphens",
  useWhen: "When to use it",
  login: "Login",
  model: "Model",
  modelDefault: "Default",
  effort: "Reasoning",
  screen: "Use the screen",
  screenSaid: "May operate that computer's screen and browser",
  atOnce: "At once",
  atOnceSaid: "Past this in one conversation, a new colleague waits until one at work is done",
  noLimit: "No limit",
  removeCallee: "Remove",
  promptReset: "Restore default",
  rulesHint: "Given every time one is asked in: red lines, what a server can take",
  now: "Now",
  nobodyNow: "Nobody at work",
  workingFor: (asker) => `for ${asker}`,
  save: "Save",
  saved: "Saved",
  openCodex: "Codex conversations already open see changes once reconnected",
  noAccount: "Log in to an account to use it",
  alone: "Join a network to use it",
  newNetwork: "New network",
  joinNetwork: "Join a network",
  unavailable: "Could not read the collaboration settings",
  failed: () => "Could not save",
  noLogins: "No agents available",
};
