// What the agents' sections and the account's own pages say
// (`world-user-config.md`; `world-gui.md`, 智能体页): the sections under
// 「智能体」 in the sidebar, the tabs of an agent's page, the prompt, the
// MCP servers and an agent's preferences, and the servers' switches in a
// conversation's 「机器与文件夹」.

import type { SkillsFilmWords } from "../film/skills";

export type AgentSection = "claude" | "codex" | "prompt" | "skills" | "mcp";

/** What an agent's page shows: its logins, or the account's preferences
 *  for it. */
export type AgentTab = "logins" | "prefs";

export interface ProfileWords {
  sections: Record<AgentSection, string>;
  tabs: Record<AgentTab, string>;
  /** The account a page is of, where the device is logged in to more than
   *  one. */
  account: string;
  /** The hub keeps no profiles: it runs an older Fastctx. */
  olderHub: string;
  reading: string;
  readFailed: string;
  saving: string;
  saved: string;
  saveFailed: string;
  /** Another device wrote it since it was read here. */
  changedElsewhere: string;
  /** When what is saved reaches the sessions, said on hover. */
  takesEffect: string;
  prompt: {
    /** What the prompt is to a family: the file it stands for. */
    named: Record<"claude" | "codex", string>;
    /** The page of one family's prompt. */
    title(agent: string, family: "claude" | "codex"): string;
    /** Before its name, where its way back names no family. */
    placeholder(agent: string): string;
    save: string;
    /** Said on hover over saving it; `family` is the agent the prompt is
     *  of, and Codex's is Antigravity's too. */
    reaches(agent: string, family: string): string;
    /** On the family's row of its card where none is written. */
    none: string;
    /** The hub writes each family's own prompt away: it runs an earlier
     *  Fastctx. */
    olderHub: string;
    /** How much of the most it holds, near the end. */
    size(used: string, most: string): string;
    tooLong: string;
  };
  mcp: {
    add: string;
    /** Adding one on a machine, from its group. */
    addOn(machine: string): string;
    import: string;
    /** The group of servers by address. */
    remote: string;
    here: string;
    direct: string;
    online: string;
    offline: string;
    unknown: string;
    retry: string;
    less: string;
    showAll(count: number): string;
    command: string;
    missing: string;
    older: string;
    failed: string;
    /** Said on hover over a command server on a Windows machine. */
    sessionZero: string;
    /** Said on hover over a server by address, and where one is added. */
    remoteReaches: string;
    test: string;
    edit: string;
    /** Editing a server a command starts: filled in anew, as its machine
     *  keeps the command to itself. */
    refill: string;
    remove: string;
    more: string;
    testing: string;
    tools(count: number): string;
    noTools: string;
    didNotStart: string;
    log: string;
    removeTitle(name: string): string;
    removeCommand(machine: string): string;
    removeRemote: string;
    removeGo: string;
    removing: string;
    removeFailed: string;
    /** Said on hover over a server a machine reaches for the sessions. */
    bridged: string;
    authorize: string;
    reauthorize: string;
    needsAuth: string;
    authorizing: string;
    authorized: string;
  };
  /** Authorizing a bridged server with OAuth (`mcp-auth-sheet.ts`). */
  auth: {
    title(name: string): string;
    opening: string;
    said(machine: string): string;
    open: string;
    copy: string;
    copied: string;
    elsewhere: string;
    pastedPlaceholder: string;
    finish: string;
    waiting: string;
    done: string;
    failed: string;
    again: string;
  };
  add: {
    title: string;
    editTitle(name: string): string;
    paste: string;
    form: string;
    pastePlaceholder: string;
    notJson: string;
    noServers: string;
    shape: string;
    name: string;
    nameRule: string;
    reserved: string;
    taken: string;
    kind: string;
    kindCommand: string;
    kindRemote: string;
    command: string;
    args: string;
    env: string;
    envPlaceholder: string;
    cwd: string;
    url: string;
    urlRule: string;
    headers: string;
    headersPlaceholder: string;
    sse: string;
    /** Reaching a server by address through one of the user's machines. */
    bridge: string;
    bridgeTip: string;
    helper: string;
    helperPlaceholder: string;
    clientId: string;
    clientSecret: string;
    scope: string;
    callbackPort: string;
    /** In a field of a secret kept on the machine, editing: left empty, it
     *  stays. */
    kept: string;
    /** Under the headers of a server a machine reaches, editing. */
    headersKept: string;
    /** Where a server a machine reaches can be kept on none of the user's
     *  own computers online. */
    noOwnMachine: string;
    urlRuleBridge: string;
    on: string;
    /** Said on hover beside where a server a command starts runs. */
    onTip: string;
    noMachine: string;
    go(count: number): string;
    save: string;
    adding: string;
    failed: string;
  };
  import: {
    title: string;
    from: string;
    reading: string;
    none: string;
    had: string;
    claudeDesktop: string;
    claudeCode: string;
    cursor: string;
    codex: string;
    claudePlugin(plugin: string): string;
    go(count: number): string;
    importing: string;
    failed: string;
  };
  prefs: {
    standard: string;
    /** Said on hover over 「默认」: what is taken when nothing is set. */
    standardTip: string;
    on: string;
    off: string;
    modelSection: string;
    contextSection: string;
    otherSection: string;
    model: string;
    noModels: string;
    effort: string;
    window: string;
    windowTip(size: string): string;
    compact: string;
    compactTip(size: string): string;
    /** The step past the last share: no compacting by itself. */
    never: string;
    neverTip: string;
    language: string;
    languagePlaceholder: string;
    outputStyle: string;
    styles: { explanatory: string; learning: string };
    summaries: string;
    git: string;
    attribution: string;
    unsigned: string;
    reasoningSummary: string;
    summaryKinds: { auto: string; concise: string; detailed: string; none: string };
    verbosity: string;
    verbosityKinds: { low: string; medium: string; high: string };
    hideReasoning: string;
    rawReasoning: string;
  };
  subagents: {
    /** The page and its row among Claude Code's preferences, the list,
     *  and the tag beside it while it is the defaults. */
    agents: string;
    /** The subagents named on that row. */
    names(names: string[]): string;
    defaults: string;
    /** Said on hover over that tag. */
    defaultsTip: string;
    add: string;
    /** The account took every one of them out. */
    none: string;
    /** A model left to the conversation's. */
    inherit: string;
    /** How the main agent should use them, and its paper's words. */
    instructions: string;
    instructionsPlaceholder: string;
    save: string;
    reset: string;
    resetTitle: string;
    resetWhat: string;
    /** The hub keeps no subagents: it runs an earlier Fastctx. */
    olderHub: string;
    /** When a change reaches the conversations, said on hover. */
    takesEffect: string;
    newTitle: string;
    editTitle(name: string): string;
    name: string;
    nameRule: string;
    taken: string;
    description: string;
    descriptionNeeded: string;
    prompt: string;
    model: string;
    effort: string;
    more: string;
    tools: string;
    disallowed: string;
    toolsPlaceholder: string;
    maxTurns: string;
    maxTurnsRule: string;
    background: string;
    claudeMd: string;
    remove: string;
    removeTitle(name: string): string;
    removeWhat: string;
  };
  focus: {
    /** The group of the account's servers in 「机器与文件夹」. */
    title: string;
    /** Said on hover over it. */
    when: string;
  };
  /** The account's skills (`world-user-config.md`, 技能). */
  skills: {
    /** The box that finds skills by their names and when they apply, and
     *  what stands where it finds none. */
    search: string;
    searchNone: string;
    /** The account's own, kept alike on each of its computers; and that it
     *  keeps none yet. */
    own: string;
    ownNone: string;
    /** Those of them taken down, and how many. */
    gone(count: number): string;
    /** On the sheet of one taken down. */
    goneSaid: string;
    /** Brings one taken down back, or deletes it for good. */
    revive: string;
    forget: string;
    forgetTitle(name: string): string;
    forgetWhat: string;
    /** It was brought back or made anew meanwhile, and is left. */
    forgetLeft: string;
    add: string;
    /** Takes in a folder from this device as a new skill. */
    import: string;
    importUnread: string;
    /** A folder picked that holds several skills: asked before they are
     *  taken in; those left out, by their folders; none of them new; those
     *  that were not written; and what stands between the names listed. */
    importSeveral(count: number): string;
    /** While they are written: how many are, of how many. */
    importing(done: number, all: number): string;
    importLeft(names: string): string;
    importNone: string;
    importFailed: string;
    listed: string;
    /** After the name of the computer the page is on, and of one offline. */
    here: string;
    /** This computer holds no skill of a host's. */
    hereNone: string;
    offline: string;
    /** A plugin's skills, by its name. */
    plugin(name: string): string;
    /** How many of a place's skills are on, of how many. */
    count(on: number, all: number): string;
    /** A switch as a screen reader says it: every skill of a place, one
     *  skill; what a switch does, said where the pointer rests on one; and
     *  beside the switch on a found skill's sheet. */
    useAll(place: string): string;
    use(name: string): string;
    useSaid: string;
    /** On a switch that only shows: the computer asked picks no skill
     *  alone yet. */
    switchLocked: string;
    given: string;
    /** Names a folder of this computer as a place skills are found in, and
     *  names one so no longer. */
    addFolder: string;
    addFolderSaid: string;
    dropFolder: string;
    dropFolderTitle: string;
    /** Back to the shelf from a skill, where the sheet stands alone. */
    back: string;
    edit: string;
    cancel: string;
    /** Looks at a found skill's folder among its computer's files. */
    browse: string;
    /** A found skill called by its name alone, and what that means. */
    byName: string;
    byNameSaid(name: string): string;
    /** A found skill's computer is offline: its file is not read. */
    away(machine: string): string;
    /** A skill's files, as their line and its menu are named; all of them,
     *  on the way to the menu. */
    files: string;
    allFiles(count: number): string;
    /** Adds a file to the folder. */
    addFile: string;
    /** The field a new file's path is typed in, as a screen reader says it. */
    path: string;
    pathRule: string;
    pathTaken: string;
    removeFile: string;
    /** A file whose bytes are not text, and how large it is. */
    binary(size: string): string;
    discardTitle: string;
    discard: string;
    name: string;
    nameRule: string;
    taken: string;
    /** When it applies, in a sentence. */
    when: string;
    whenNeeded: string;
    instructions: string;
    instructionsNeeded: string;
    save: string;
    remove: string;
    removeTitle(name: string): string;
    removeWhat: string;
    /** A skill's versions, as their menu and its button are named. */
    versions: string;
    /** One version in that menu: its number, when and where it was
     *  written. */
    versionLine(version: number, at: Date, by: string | null): string;
    versionsUnread: string;
    restore: string;
    restoreTitle(version: number): string;
    restoreWhat: string;
    /** Opens the skills' folder on this computer, or one skill's; on the
     *  folder's mark, with where the folder is. */
    openFolder: string;
    openFolderAt(path: string): string;
    openFailed: string;
    /** The question mark beside it, and the film it shows. */
    help: string;
    film: SkillsFilmWords;
    /** When a change reaches the conversations, said on hover. */
    takesEffect: string;
  };
}

const two = (value: number) => String(value).padStart(2, "0");

/** The file a family's prompt stands for, in the words of each language. */
const zhPromptNamed = { claude: "全局 CLAUDE.md", codex: "全局 AGENTS.md" };
const enPromptNamed = { claude: "Global CLAUDE.md", codex: "Global AGENTS.md" };

export const zhProfile: ProfileWords = {
  sections: { claude: "Claude Code", codex: "Codex", prompt: "全局 CLAUDE.md / AGENTS.md", skills: "技能", mcp: "MCP" },
  tabs: { logins: "登录", prefs: "偏好" },
  account: "账号",
  olderHub: "本网络的中枢服务器需先升级",
  reading: "正在读取",
  readFailed: "读取失败",
  saving: "正在保存",
  saved: "已保存",
  saveFailed: "保存失败",
  changedElsewhere: "已在别处修改",
  takesEffect: "新对话立即生效；已打开的对话在下次唤醒时生效",
  prompt: {
    named: zhPromptNamed,
    title: (agent, family) => `${agent} 的${zhPromptNamed[family]}`,
    placeholder: (agent) => `写给为你工作的 ${agent}`,
    save: "保存",
    reaches: (agent, family) => `为你工作的 ${family === "codex" ? `${agent} 与 Antigravity` : agent} 均会读取；运行中的对话在下次调用 Fastctx 工具时生效`,
    none: "无",
    olderHub: "本网络的中枢服务器需先升级，才能分别设置 CLAUDE.md 与 AGENTS.md",
    size: (used, most) => `${used} / ${most}`,
    tooLong: "太长了",
  },
  mcp: {
    add: "添加",
    addOn: (machine) => `在 ${machine} 上添加`,
    import: "导入",
    remote: "网址",
    here: "本机",
    direct: "由会话直接连接",
    online: "在线",
    offline: "离线",
    unknown: "状态未知",
    retry: "重新读取",
    less: "收起",
    showAll: (count) => `查看全部 ${count} 个工具`,
    command: "命令",
    missing: "该机器上没有",
    older: "该机器需先升级",
    failed: "查询失败",
    sessionZero: "在此 Windows 上运行于系统会话 0：可连接本机端口，无法操作桌面窗口",
    remoteReaches: "地址与请求头将发送给为你工作的机器",
    test: "测试",
    edit: "编辑",
    refill: "重新填写",
    remove: "移除",
    more: "更多",
    testing: "测试中",
    tools: (count) => `${count} 个工具`,
    noTools: "无工具",
    didNotStart: "未能启动",
    log: "日志",
    removeTitle: (name) => `移除 ${name}？`,
    removeCommand: (machine) => `将从 ${machine} 删除其命令与环境变量；对话在下次唤醒时不再加载。`,
    removeRemote: "对话在下次唤醒时不再加载。",
    removeGo: "移除",
    removing: "正在移除",
    removeFailed: "移除失败",
    bridged: "由这台机器连接该服务；请求头与凭据只存在这台机器上",
    authorize: "授权",
    reauthorize: "重新授权",
    needsAuth: "待授权",
    authorizing: "授权中",
    authorized: "已授权",
  },
  auth: {
    title: (name) => `授权 ${name}`,
    opening: "正在准备授权地址",
    said: (machine) => `在浏览器中完成授权后，浏览器会回到 ${machine}，授权随即完成。`,
    open: "在浏览器中打开",
    copy: "复制地址",
    copied: "已复制",
    elsewhere: "浏览器不在该机器上时，授权后的页面无法打开：请将浏览器地址栏中的完整地址粘贴到这里。",
    pastedPlaceholder: "http://127.0.0.1:…/callback?code=…",
    finish: "完成授权",
    waiting: "等待浏览器返回",
    done: "已授权",
    failed: "授权未完成",
    again: "重新开始",
  },
  add: {
    title: "添加 MCP",
    editTitle: (name) => `编辑 ${name}`,
    paste: "粘贴",
    form: "填写",
    pastePlaceholder: '{ "mcpServers": { … } }',
    notJson: "不是 JSON",
    noServers: "未包含 MCP 服务器",
    shape: "无法识别此 JSON",
    name: "名称",
    nameRule: "只用英文字母、数字、_ 和 -，至多 32 个",
    reserved: "fastctx 为 Fastctx 自身工具保留",
    taken: "名称已存在",
    kind: "类型",
    kindCommand: "命令",
    kindRemote: "网址",
    command: "命令",
    args: "参数（可选）",
    env: "环境变量（可选）",
    envPlaceholder: "KEY=value，一行一个",
    cwd: "工作目录（可选）",
    url: "地址",
    urlRule: "以 https:// 或 http:// 开头",
    headers: "请求头（可选）",
    headersPlaceholder: "Name: value，一行一个",
    sse: "旧式 SSE",
    bridge: "经我的机器连接",
    bridgeTip: "由所选机器连接该服务，支持 OAuth 授权、请求头助手、${环境变量}、WebSocket 与旧式 SSE；请求头与凭据只存在那台机器上。",
    helper: "请求头助手（可选）",
    helperPlaceholder: "输出请求头 JSON 的命令",
    clientId: "OAuth 客户端 ID（可选）",
    clientSecret: "客户端密钥（可选）",
    scope: "权限范围（可选）",
    callbackPort: "回调端口（可选）",
    kept: "已设置；地址不变时留空即保持不变",
    headersKept: "地址不变时，值留空的请求头保持原值。",
    noOwnMachine: "无在线的本人电脑；经机器连接的服务只保存在本人的电脑上",
    urlRuleBridge: "以 https://、http://、wss:// 或 ws:// 开头",
    on: "运行在",
    onTip: "命令在所选电脑上启动。连接本机软件（如 Unity、Blender）的，请选择运行该软件的电脑；其他机器上的对话经 Fastctx 调用。",
    noMachine: "无可运行命令的在线机器",
    go: (count) => (count > 1 ? `添加 ${count} 个` : "添加"),
    save: "保存",
    adding: "正在添加",
    failed: "添加失败",
  },
  import: {
    title: "导入",
    from: "从哪台导入",
    reading: "正在读",
    none: "本机未找到",
    had: "已有",
    claudeDesktop: "Claude Desktop",
    claudeCode: "Claude Code",
    cursor: "Cursor",
    codex: "Codex",
    claudePlugin: (plugin) => `Claude Code 插件 ${plugin}`,
    go: (count) => (count ? `导入 ${count} 个` : "导入"),
    importing: "正在导入",
    failed: "导入失败",
  },
  prefs: {
    standard: "默认",
    standardTip: "使用此登录自身的设置",
    on: "开",
    off: "关",
    modelSection: "模型",
    contextSection: "上下文",
    otherSection: "其他",
    model: "默认模型",
    noModels: "尚无电脑报告可用模型",
    effort: "推理强度",
    window: "上下文长度",
    windowTip: (size) => `对话上限 ${size} token`,
    compact: "压缩点",
    compactTip: (size) => `达到 ${size} token 时压缩`,
    never: "不压缩",
    neverTip: "不自动压缩",
    language: "回答的语言",
    languagePlaceholder: "默认",
    outputStyle: "输出风格",
    styles: { explanatory: "解释型", learning: "学习型" },
    summaries: "思考摘要",
    git: "Git 内置指引",
    attribution: "提交与 PR 署名",
    unsigned: "不署名",
    reasoningSummary: "推理摘要",
    summaryKinds: { auto: "自动", concise: "简短", detailed: "详细", none: "不要" },
    verbosity: "回答详略",
    verbosityKinds: { low: "简", medium: "中", high: "详" },
    hideReasoning: "隐藏推理过程",
    rawReasoning: "原始推理内容",
  },
  subagents: {
    agents: "子代理",
    names: (names) => names.join("、"),
    defaults: "默认",
    defaultsTip: "Fastctx 内置的一套，随版本更新；任一处修改后即成为自定义设置",
    add: "添加",
    none: "暂无子代理",
    inherit: "跟随对话",
    instructions: "须知",
    instructionsPlaceholder: "写给主代理：何时派发子代理、如何分工",
    save: "保存",
    reset: "恢复默认",
    resetTitle: "恢复默认？",
    resetWhat: "子代理与须知将恢复为 Fastctx 内置版本，已有修改不再保留。",
    olderHub: "本网络的中枢服务器需先升级，才能设置子代理",
    takesEffect: "自下一轮起生效；运行中的子代理不受影响",
    newTitle: "新的子代理",
    editTitle: (name) => `编辑 ${name}`,
    name: "名字",
    nameRule: "只用英文字母、数字、下划线和连字符，最多 64 个，不以连字符开头",
    taken: "名称已存在",
    description: "用途",
    descriptionNeeded: "请说明派发时机",
    prompt: "提示词",
    model: "模型",
    effort: "强度",
    more: "更多",
    tools: "仅用这些工具（可选）",
    disallowed: "不用这些工具（可选）",
    toolsPlaceholder: "Read, Grep, Bash",
    maxTurns: "最多轮数（可选）",
    maxTurnsRule: "填一个正整数",
    background: "在后台跑",
    claudeMd: "读 CLAUDE.md",
    remove: "删除",
    removeTitle: (name) => `删除 ${name}？`,
    removeWhat: "此后的对话不再派发；运行中的将继续完成。",
  },
  focus: { title: "MCP", when: "开关在此对话下次唤醒时生效" },
  skills: {
    search: "搜索技能",
    searchNone: "无匹配的技能",
    own: "我的技能",
    ownNone: "暂无技能",
    gone: (count) => `已删除 ${count}`,
    goneSaid: "已删除",
    revive: "恢复",
    forget: "彻底删除",
    forgetTitle: (name) => `彻底删除「${name}」？`,
    forgetWhat: "其全部版本将一并删除，无法恢复。",
    forgetLeft: "该技能已在别处恢复或重新建立，未删除",
    add: "新建",
    import: "导入",
    importUnread: "无法读取此文件夹",
    importSeveral: (count) => `导入 ${count} 个技能？`,
    importing: (done, all) => `正在导入 ${done} / ${all}`,
    importLeft: (names) => `已有同名技能或名称不可用，不导入：${names}`,
    importNone: "此文件夹中的技能均已存在",
    importFailed: "以下技能未能导入",
    listed: "、",
    here: "本机",
    hereNone: "未在此电脑上发现技能",
    offline: "离线",
    plugin: (name) => `插件 ${name}`,
    count: (on, all) => `${on} / ${all}`,
    useAll: (place) => `使用 ${place} 的全部技能`,
    use: (name) => `使用 ${name}`,
    useSaid: "开启后，此账号的对话可使用该技能；技能留在其所在的电脑上，该电脑离线时无法读取",
    switchLocked: "此电脑上的 Fastctx 更新后，可在此逐个开启或关闭技能",
    given: "给对话使用",
    addFolder: "添加文件夹",
    addFolderSaid: "将这台电脑上的一个文件夹作为技能来源，留在原处使用",
    dropFolder: "移除此文件夹",
    dropFolderTitle: "不再从此文件夹读取技能？",
    back: "全部技能",
    edit: "编辑",
    cancel: "取消",
    browse: "在文件页查看",
    byName: "仅点名使用",
    byNameSaid: (name) => `模型不会自行选用；在输入框以 $${name} 点名`,
    away: (machine) => `${machine} 离线，暂时无法读取内容`,
    files: "文件",
    allFiles: (count) => `全部 ${count} 个`,
    addFile: "添加文件",
    path: "文件路径",
    pathRule: "文件夹里的相对路径，用 / 分开",
    pathTaken: "该文件已存在",
    removeFile: "移除此文件",
    binary: (size) => `二进制文件，${size}`,
    discardTitle: "放弃未保存的修改？",
    discard: "放弃",
    name: "名称",
    nameRule: "可用各种文字的字母与数字，以及 - _ .；不以 . 开头或结尾，至多 128 个字符",
    taken: "已有同名的技能",
    when: "什么时候用",
    whenNeeded: "请说明适用时机",
    instructions: "内容",
    instructionsNeeded: "请填写内容",
    save: "保存",
    remove: "删除",
    removeTitle: (name) => `删除「${name}」？`,
    removeWhat: "此账号的对话将不再看到该技能；之后可在「已删除」中恢复。",
    versions: "版本",
    versionLine: (version, at, by) => `第 ${version} 版　${at.getMonth() + 1} 月 ${at.getDate()} 日 ${two(at.getHours())}:${two(at.getMinutes())}${by ? `　${by}` : ""}`,
    versionsUnread: "未能读取版本记录",
    restore: "恢复",
    restoreTitle: (version) => `恢复到第 ${version} 版？`,
    restoreWhat: "该版本将成为最新的一版，其后各版仍予保留。",
    openFolder: "打开文件夹",
    openFolderAt: (path) => `打开技能文件夹：${path}`,
    openFailed: "未能打开文件夹",
    help: "技能如何在电脑之间同步",
    film: {
      captions: ["每个技能是 .fastctx/skills 中的一个文件夹", "在任一台电脑上新建、修改或删除", "数秒内同步到此账号的其他电脑", "离线的电脑上线后自动补齐"],
      hub: "中枢",
      machines: ["这台电脑", "笔记本", "服务器"],
    },
    takesEffect: "此账号的对话立即生效",
  },
};

export const enProfile: ProfileWords = {
  sections: { claude: "Claude Code", codex: "Codex", prompt: "Global CLAUDE.md / AGENTS.md", skills: "Skills", mcp: "MCP" },
  tabs: { logins: "Logins", prefs: "Preferences" },
  account: "Account",
  olderHub: "This network's server needs updating first",
  reading: "Reading",
  readFailed: "Could not read",
  saving: "Saving",
  saved: "Saved",
  saveFailed: "Could not save",
  changedElsewhere: "Changed elsewhere",
  takesEffect: "New conversations take it at once; open ones at their next wake",
  prompt: {
    named: enPromptNamed,
    title: (agent, family) => `${agent} ${enPromptNamed[family]}`,
    placeholder: (agent) => `To ${agent} working for you`,
    save: "Save",
    reaches: (agent, family) => `${family === "codex" ? `${agent} and Antigravity read` : `${agent} reads`} it wherever they work for you; one at work takes it at its next call to the World's tools`,
    none: "None",
    olderHub: "This network's hub server needs an update before CLAUDE.md and AGENTS.md can be set apart",
    size: (used, most) => `${used} / ${most}`,
    tooLong: "Too long",
  },
  mcp: {
    add: "Add",
    addOn: (machine) => `Add on ${machine}`,
    import: "Import",
    remote: "By address",
    here: "This computer",
    direct: "Connected by each session",
    online: "Online",
    offline: "Offline",
    unknown: "Status unknown",
    retry: "Try again",
    less: "Show less",
    showAll: (count) => `Show all ${count} tools`,
    command: "Command",
    missing: "Not on that machine",
    older: "That machine needs updating",
    failed: "No answer",
    sessionZero: "On this Windows machine it starts in the system's session 0: servers that reach a local port work, those that drive desktop windows do not",
    remoteReaches: "The address and headers go to the machines that work for you",
    test: "Try it",
    edit: "Edit",
    refill: "Re-enter",
    remove: "Remove",
    more: "More",
    testing: "Trying",
    tools: (count) => (count === 1 ? "1 tool" : `${count} tools`),
    noTools: "No tools",
    didNotStart: "Did not start",
    log: "Log",
    removeTitle: (name) => `Remove ${name}?`,
    removeCommand: (machine) => `Its command and environment are deleted from ${machine}; conversations go without it from their next wake.`,
    removeRemote: "Conversations go without it from their next wake.",
    removeGo: "Remove",
    removing: "Removing",
    removeFailed: "Could not remove",
    bridged: "This machine reaches the server; its headers and credentials stay on it",
    authorize: "Authorize",
    reauthorize: "Authorize again",
    needsAuth: "To authorize",
    authorizing: "Authorizing",
    authorized: "Authorized",
  },
  auth: {
    title: (name) => `Authorize ${name}`,
    opening: "Preparing the address",
    said: (machine) => `Once you authorize in the browser, it comes back to ${machine}, and the authorization is done.`,
    open: "Open in the browser",
    copy: "Copy the address",
    copied: "Copied",
    elsewhere: "Where the browser is not on that machine, the page it ends on does not open: paste its whole address here.",
    pastedPlaceholder: "http://127.0.0.1:…/callback?code=…",
    finish: "Finish",
    waiting: "Waiting for the browser",
    done: "Authorized",
    failed: "Not authorized",
    again: "Begin again",
  },
  add: {
    title: "Add an MCP server",
    editTitle: (name) => `Edit ${name}`,
    paste: "Paste",
    form: "Fill in",
    pastePlaceholder: '{ "mcpServers": { … } }',
    notJson: "Not JSON",
    noServers: "No servers in it",
    shape: "Not an mcpServers object",
    name: "Name",
    nameRule: "Letters, digits, _ and -, at most 32",
    reserved: "fastctx is the World's own tools",
    taken: "That name is taken",
    kind: "Kind",
    kindCommand: "Command",
    kindRemote: "Address",
    command: "Command",
    args: "Arguments (optional)",
    env: "Environment (optional)",
    envPlaceholder: "KEY=value, one per line",
    cwd: "Working folder (optional)",
    url: "Address",
    urlRule: "Starts with https:// or http://",
    headers: "Headers (optional)",
    headersPlaceholder: "Name: value, one per line",
    sse: "Older SSE",
    bridge: "Through one of my machines",
    bridgeTip: "The machine chosen reaches the server: OAuth, a headers helper, ${environment variables}, WebSocket and the older SSE work so; its headers and credentials stay on that machine.",
    helper: "Headers helper (optional)",
    helperPlaceholder: "A command printing a JSON object of headers",
    clientId: "OAuth client ID (optional)",
    clientSecret: "Client secret (optional)",
    scope: "Scopes (optional)",
    callbackPort: "Callback port (optional)",
    kept: "Set; left empty at the same address, it stays",
    headersKept: "At the same address, a header left without a value keeps the one stored.",
    noOwnMachine: "None of your own computers is online; a server reached through a machine is kept only on your own",
    urlRuleBridge: "Starts with https://, http://, wss:// or ws://",
    on: "Runs on",
    onTip: "The computer this command starts on. One that drives local software, such as Unity or Blender, runs where that software is open; conversations on other machines reach it through the World.",
    noMachine: "No machine to run it on is online",
    go: (count) => (count > 1 ? `Add ${count}` : "Add"),
    save: "Save",
    adding: "Adding",
    failed: "Could not add",
  },
  import: {
    title: "Import",
    from: "Import from",
    reading: "Reading",
    none: "None found here",
    had: "Added",
    claudeDesktop: "Claude Desktop",
    claudeCode: "Claude Code",
    cursor: "Cursor",
    codex: "Codex",
    claudePlugin: (plugin) => `Claude Code plugin ${plugin}`,
    go: (count) => (count ? `Import ${count}` : "Import"),
    importing: "Importing",
    failed: "Could not import",
  },
  prefs: {
    standard: "Default",
    standardTip: "Use this login's own setting",
    on: "On",
    off: "Off",
    modelSection: "Model",
    contextSection: "Context",
    otherSection: "Other",
    model: "Default model",
    noModels: "No computer has listed its models yet",
    effort: "Reasoning effort",
    window: "Context length",
    windowTip: (size) => `A conversation grows to ${size} tokens`,
    compact: "Compaction point",
    compactTip: (size) => `Compacts at ${size} tokens`,
    never: "Never",
    neverTip: "Does not compact by itself",
    language: "Language",
    languagePlaceholder: "Default",
    outputStyle: "Output style",
    styles: { explanatory: "Explanatory", learning: "Learning" },
    summaries: "Thinking summaries",
    git: "Git instructions",
    attribution: "Attribution",
    unsigned: "None",
    reasoningSummary: "Reasoning summary",
    summaryKinds: { auto: "Auto", concise: "Concise", detailed: "Detailed", none: "None" },
    verbosity: "Verbosity",
    verbosityKinds: { low: "Low", medium: "Medium", high: "High" },
    hideReasoning: "Hide reasoning",
    rawReasoning: "Raw reasoning",
  },
  subagents: {
    agents: "Subagents",
    names: (names) => names.join(", "),
    defaults: "Default",
    defaultsTip: "The set Fastctx comes with, updated with it; change any of it and it becomes your own",
    add: "Add",
    none: "No subagents yet",
    inherit: "As the conversation",
    instructions: "Instructions",
    instructionsPlaceholder: "For the main agent: when to hand work to subagents, and how to split it",
    save: "Save",
    reset: "Restore defaults",
    resetTitle: "Restore the defaults?",
    resetWhat: "Your subagents and instructions are replaced by the set Fastctx comes with.",
    olderHub: "This network's hub server needs an update before subagents can be set",
    takesEffect: "Takes effect from the next turn; subagents already running carry on",
    newTitle: "New subagent",
    editTitle: (name) => `Edit ${name}`,
    name: "Name",
    nameRule: "Letters, digits, underscores and hyphens, up to 64, not starting with a hyphen",
    taken: "There's already one by that name",
    description: "Use",
    descriptionNeeded: "Say when to hand it work",
    prompt: "Prompt",
    model: "Model",
    effort: "Effort",
    more: "More",
    tools: "Only these tools (optional)",
    disallowed: "Not these tools (optional)",
    toolsPlaceholder: "Read, Grep, Bash",
    maxTurns: "Most turns (optional)",
    maxTurnsRule: "A whole number above zero",
    background: "Runs in the background",
    claudeMd: "Reads CLAUDE.md",
    remove: "Delete",
    removeTitle: (name) => `Delete ${name}?`,
    removeWhat: "Conversations stop handing it work; one already running finishes.",
  },
  focus: { title: "MCP", when: "Switches take effect at this conversation's next wake" },
  skills: {
    search: "Search skills",
    searchNone: "No skill matches",
    own: "My skills",
    ownNone: "No skills yet",
    gone: (count) => `Deleted ${count}`,
    goneSaid: "Deleted",
    revive: "Restore",
    forget: "Delete for good",
    forgetTitle: (name) => `Delete “${name}” for good?`,
    forgetWhat: "Every version of it is deleted too. This can't be undone.",
    forgetLeft: "It was brought back or made anew elsewhere, and was not deleted",
    add: "New",
    import: "Import",
    importUnread: "Could not read this folder",
    importSeveral: (count) => `Import ${count} skills?`,
    importing: (done, all) => `Importing ${done} / ${all}`,
    importLeft: (names) => `Left out, as a skill has the name already or it can't name one: ${names}`,
    importNone: "Every skill in this folder is here already",
    importFailed: "These skills could not be imported",
    listed: ", ",
    here: "This computer",
    hereNone: "No skills found on this computer",
    offline: "Offline",
    plugin: (name) => `${name} plugin`,
    count: (on, all) => `${on} / ${all}`,
    useAll: (place) => `Use every skill of ${place}`,
    use: (name) => `Use ${name}`,
    useSaid: "On, the conversations working for this account can use the skill. It stays on its computer and can't be read while that computer is offline",
    switchLocked: "Skills can be turned on or off one by one here once Fastctx on this computer is updated",
    given: "Give to conversations",
    addFolder: "Add a folder",
    addFolderSaid: "Use the skills in a folder of this computer, left where they are",
    dropFolder: "Remove this folder",
    dropFolderTitle: "Stop reading skills from this folder?",
    back: "All skills",
    edit: "Edit",
    cancel: "Cancel",
    browse: "View in Files",
    byName: "By name only",
    byNameSaid: (name) => `A model never picks it by itself; call it with $${name} in the input`,
    away: (machine) => `${machine} is offline, so this can't be read for now`,
    files: "Files",
    allFiles: (count) => `All ${count}`,
    addFile: "Add a file",
    path: "File path",
    pathRule: "A path inside the folder, its parts separated by /",
    pathTaken: "There's a file at this path already",
    removeFile: "Remove this file",
    binary: (size) => `Binary file, ${size}`,
    discardTitle: "Discard unsaved changes?",
    discard: "Discard",
    name: "Name",
    nameRule: "Letters and digits of any script, and - _ . — not starting or ending with a dot, at most 128 characters",
    taken: "There's a skill with this name already",
    when: "When to use",
    whenNeeded: "Say when to use it",
    instructions: "Instructions",
    instructionsNeeded: "Write its instructions",
    save: "Save",
    remove: "Delete",
    removeTitle: (name) => `Delete “${name}”?`,
    removeWhat: "Conversations working for this account no longer see it. It can be restored from Deleted.",
    versions: "Versions",
    versionLine: (version, at, by) => `Version ${version}\u2003${at.toLocaleDateString("en-US", { month: "short", day: "numeric" })}, ${two(at.getHours())}:${two(at.getMinutes())}${by ? `\u2003${by}` : ""}`,
    versionsUnread: "Couldn't read its versions",
    restore: "Restore",
    restoreTitle: (version) => `Restore version ${version}?`,
    restoreWhat: "It becomes the newest version; the later ones are kept.",
    openFolder: "Open folder",
    openFolderAt: (path) => `Open the skills folder: ${path}`,
    openFailed: "The folder could not be opened",
    help: "How skills are kept alike across computers",
    film: {
      captions: ["Each skill is a folder in .fastctx/skills", "Add, change or delete one on any computer", "Within seconds it reaches the account's other computers", "A computer offline catches up once it is back"],
      hub: "hub",
      machines: ["this computer", "laptop", "server"],
    },
    takesEffect: "Conversations working for this account see the change at once",
  },
};
