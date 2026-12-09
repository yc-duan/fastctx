import type { HealthKind, WokeWhy } from "./world/events";
import { dollars, underCent } from "./world/money";
import { enProblems, known, zhProblems, type Reached } from "./app/problem";
import type { FileLinkWords } from "./conversation/file-links";
import type { GoalFact } from "./conversation/told";
import type { PictureWords } from "./conversation/pictures";
import type { QueueWords } from "./conversation/queue";
// Every word the interface says on its own account, in the user's words
// (`world-gui.md`, 用词): plain, without role-play; what agents and tools
// produce is never translated.

import type { FindWords } from "./conversation/find";
import type { OutputWords } from "./conversation/run-output";
import type { DeedWords } from "./conversation/deeds/types";

export type Tense = "running" | "done" | "failed";

/** What a tool did, before it is put into words. */
export type Act =
  | "read"
  | "edit"
  | "create"
  | "delete"
  | "move"
  | "write"
  | "command"
  | "copy"
  | "search"
  | "image"
  | "ask"
  | "message"
  | "fetch"
  | "websearch"
  | "tasks"
  /** The host's own agents: starting one, waiting for some, stopping one,
   *  bringing one back, listing them. */
  | "delegate"
  | "wait"
  | "stop"
  | "resume"
  | "list"
  /** A watcher sets a reflex to wake it. */
  | "reflex";

/** One kind of thing a stretch did, said: "修改 5 个文件". The files it
 *  changed carry the lines added and removed after them; a failure is
 *  coloured as one. */
export interface TallyPart {
  said: string;
  kind: "edited" | "done" | "failed";
}

export interface Tally {
  read: number;
  edited: number;
  ran: number;
  /** Files copied between machines. */
  copied: number;
  searched: number;
  asked: number;
  /** The host's own agents it started. */
  delegated: number;
  /** What it said to its agents, waited on them for, stopped or resumed. */
  coordinated: number;
  other: number;
  failed: number;
  thinking: number;
}

/** The host's own agents, as a conversation shows them (`agents.ts`). */
export interface AgentWords {
  /** How one stands where its row does not say it by its mark. */
  failed: string;
  stopped: string;
  waiting: string;
  /** What it was asked, at the head of what it did, opened in full. */
  more: string;
  less: string;
  /** Its own record, read from its conversation's machine. */
  reading: string;
  unreadable: string;
  /** It has done nothing yet. */
  nothing: string;
  /** Its end, as the conversation was told of it. */
  done(task: string | null): string;
  failedTold(task: string | null): string;
  stoppedTold(task: string | null): string;
  /** What it used, at the foot of what it did. */
  tools(n: number): string;
  /** A call that names agents the conversation does not hold. */
  unknownAgents(n: number): string;
}

export interface Words {
  english: boolean;
  queue: QueueWords;
  /** A card of questions asked without waiting. */
  act(act: Act, tense: Tense): string;
  failedTool(name: string): string;
  /** What a finished stretch did, by kind: its heading's parts in the order
   *  read, set apart by `tallyGap`. */
  /** What a stretch did, kind by kind, the weightiest first: files changed,
   *  commands run, agents and models called, searches, reads; then how
   *  many failed. */
  tally(tally: Tally): TallyPart[];
  tallyGap: string;
  /** Thinking under way, as both hosts say it, in every language. */
  thinking: string;
  /** Thinking under way, on the section its words are now under. */
  thinkingAbout(title: string): string;
  /** Thinking that is over, its length not told. */
  thought: string;
  /** Thinking that is over: "Thought for 4s". */
  thoughtFor(ms: number): string;
  /** The tokens a run of thinking took: "1.2k tokens". */
  thinkingTokens(n: number): string;
  plan: string;
  copyMessage: string;
  /** A long message of the user's, its first lines shown: the rest, and
   *  back. */
  bubbleMore: string;
  /** The moment above a chat bubble said a while after the one before it:
   *  the time today, yesterday's and the week's by their day, older ones by
   *  their date. */
  chatMoment(at: Date, now: Date): string;
  /** The whole moment, on a pointer's rest over it. */
  chatMomentFull(at: Date): string;
  bubbleLess: string;
  copyCode: string;
  rewind: string;
  fork: string;
  /** Said with the source already escaped as a link. */
  /** What pointing at the card of where a fork came from says. */
  backTo(name: string): string;
  find: FindWords;
  you(machine: string): string;
  world: string;
  /** An open page, as the speaker of what it said. */
  aPage(name: string): string;
  compacted: string;
  /** Several compactions with nothing shown between them. */
  compactedTimes(count: number): string;
  compactionFailed: string;
  /** A command the user gave the conversation: while it runs; one that
   *  did not go through, its words in the hover; one whose host did not say
   *  what came of it; one that ran with nothing else to show; a rewind,
   *  and whether the files came back with it; a fork that left some of it
   *  behind. */
  commandRunning(name: string): string;
  commandFailed(name: string): string;
  commandUnsure(name: string): string;
  commandRan(name: string): string;
  /** A goal the user set, said once where it was set. */
  goalSet: string;
  /** How a goal stands, as its engine told the session; the category an
   *  error stopped the turn with, where it did. */
  goalTold(fact: GoalFact, category: string): string;
  /** What more the engine told, folded under its line. */
  goalMore: string;
  rewound(files: boolean): string;
  forkPartial: string;
  /** Turns not held, before everything held and between two parts. */
  turnsEarlier(turns: number): string;
  /** Said beside words the agent marked urgent for the user (`world-voice.md`). */
  sayUrgent: string;
  /** The two views of a conversation: only what was said, or every step. */
  viewSaid: string;
  viewSteps: string;
  turnsBetween(turns: number): string;
  /** Back to the newest, from far up a conversation. */
  toLatest: string;
  /** A long stretch's earlier rows, not shown yet. */
  stepsEarlier(steps: number): string;
  turn(how: string, reason: string | null): string | null;
  wentOnAs(job: string): string;
  /** On a tool's row: it failed, where nothing else says so. */
  rowFailed: string;
  exited(code: number): string;
  cut: string;
  unknown: string;
  declined: string;
  /** The way to read whole something shown cut short, with how large it is;
   *  the same after a reading that did not bring it; and what stands for it
   *  where the whole is too large to be read here. */
  showWhole: (size: string) => string;
  showWholeAgain: (size: string) => string;
  wholeTooLarge: (size: string) => string;
  showLess: string;
  copy: string;
  copied: string;
  /** A change's card: its whole as a unified diff. */
  copyDiff: string;
  sendPlaceholder(agent: string): string;
  send: string;
  stop: string;
  /** The stop button for a turn whose host has not ended it in time. */
  stopAgain: string;
  /** How a conversation stands while a turn asked to stop has not ended in
   *  time: until then it shows ended. */
  notStoppedYet: string;
  /** A stop that could not be asked for. */
  turnNotStopped(why: string): string;
  uncertain(why: string): string;
  sending: string;
  context(percent: number): string;
  working: string;
  /** The turn's line while a conversation's first words are on their way
   *  and nothing has come back yet. */
  starting: string;
  /** Under the first words, when the conversation could not begin; the
   *  reason follows where the interface knows it, and rests under the
   *  pointer as it was given. */
  startFailed: string;
  startWhy(why: string): string | null;
  idle: string;
  /** The user archived it: kept to read, not to speak to. */
  removed: string;
  removedNote: string;
  /** The current directory explicitly grants no access; retained content can still be read. */
  assistEnded: string;
  assistEndedNote: string;
  departed: string;
  departedNote: string;
  /** Claude's safety classifier stopped it: sealed for good, archived for
   *  the agent's owner to read (`agent-pause-risk-control`). */
  sealed: string;
  sealedNote: string;
  /** The conversation it worked for was sealed: its work stopped for good. */
  stoppedForGood: string;
  stoppedForGoodNote: string;
  /** What is said to it waits: a subject it works for is paused on its login. */
  pausedNote: string;
  /** A holder of its machine reads the archive of a sealed conversation. */
  readArchive: string;
  notConnected: string;
  waitingForYou: string;
  on(machine: string): string;
  /** Under the title of a conversation with an agent assisting the user. */
  assistFrom(owner: string): string;
  /** Between the names in a short list. */
  listSeparator: string;
  /** Between figures said side by side: a step count and a time. */
  figureGap: string;
  /** The button under the first lines of something long: "+ 28 行". */
  moreLines(n: number): string;
  unchangedLines(n: number): string;
  /** Long text opened whole, in a popup. */
  fullScreen: string;
  /** What a run did, drawn (`conversation/deeds`). */
  deeds: DeedWords;
  /** What a command printed and what a write changed, opened under their
   *  rows: what was left out of what the model got, the whole output on
   *  its machine beside it, and what is said when either is gone. */
  output: OutputWords & {
    /** What a call was given, and what it gave back, as their boxes are named. */
    input: string;
    printed: string;
    /** A copy of what a command printed, as its button says. */
    copyOutput: string;
    /** The script a run was given, as the reader names it. */
    script: string;
    /** A command that printed nothing, opened. */
    nothing: string;
    modelCopy: string;
    whole: string;
    wholeGone: string;
    diffGone: string;
    reading: string;
    readFailed: string;
    /** A file read from its machine that is not there. */
    fileMissing: string;
  };
  /** How long something took: "1 分 12 秒". */
  took(ms: number): string;
  /** What a turn took, under its info mark: the model and effort the host
   *  reported, how long, the tokens, what it cost by the host's own ledger,
   *  and the login's windows as the turn left them. */
  turnInfo: {
    model: string;
    effort: string;
    requested(effort: string): string;
    took: string;
    tokens: string;
    spent(input: number, cached: number, output: number, reasoning: number): string;
    cost: string;
    costOf(usd: number): string;
    limits: string;
    window(name: string, minutes: number | null): string;
    /** The turn's requests one by one, on its login's usage page. */
    requests: string;
  };
  /** How many steps a stretch of work has taken. */
  steps(n: number): string;
  /** Under a turn's last message: copy all it said, ask the same again. */
  copyAnswer: string;
  regenerate: string;
  /** A colleague handed back its answer: "GPT 交回　14 分钟". */
  answered(label: string, took: string | null): string;
  answerFailed(label: string): string;
  /** A colleague asked the conversation that asked it something. */
  colleagueAsks(question: string): string;
  /** A colleague asked, in a shape older nodes do not tell. */
  colleagueAsked: string;
  /** Who of the colleagues said what follows, while it worked. */
  colleagueSaid(label: string): string;
  /** A colleague's goal settled: done after how long, blocked, or paused. */
  goalReported(label: string, status: "active" | "complete" | "blocked" | "paused", took: string): string;
  /** The watch on the session ended: the node ended it, or the connection
   *  to it broke. */
  watchEnded(why: string | null): string;
  /** Its machine refused this account the conversation. */
  watchRefused: string;
  /** The live stream broke and is waiting to be read again. */
  watchInterrupted(why: string | null): string;
  /** On hover over that: for how long, and why. */
  brokenFor(took: string, why: string | null): string;
  /** Words that could not be sent. */
  notSent(why: string): string;
  /** Something asked of waiting words that was not done. */
  notDone(why: string): string;
  /** Words with no answer yet, said again until one comes. */
  waitingToSend: string;
  /** Words with no answer in two minutes: they may or may not have gone. */
  notConfirmed: string;
  /** Sends words that did not go, or are not known to have, again. */
  sendAgain: string;
  /** Takes such words away. */
  takeAway: string;
  /** What the session's host said of its own health, in a plain line; the
   *  host's words go on hover. */
  health: Record<HealthKind, string>;
  /** An assistance's allowance reached, and until when: a turn stopped
   *  for it says so. */
  allowanceUsed(reached: Reached): string;
  /** Claude Code unloaded the World's plugin from the session, which the
   *  World starts again with it (`claude::plugin_gone`). */
  pluginUnloaded: string;
  /** Links an agent writes to files. */
  files: FileLinkWords;
  /** The conversation's pictures, small and over the whole window. */
  pictures: PictureWords;
  /** The way into a colleague's own conversation. */
  openColleague: string;
  /** The host's own agents. */
  agents: AgentWords;
  /** What it started that still runs. */
  stillRunning: string;
  /** Before a job is stopped by the user, and when it could not be. */
  stopJobAsk: string;
  /** A sentinel the conversation left: withdrawing it, and how it stands. */
  withdrawSentinel: string;
  withdrawSentinelAsk: string;
  sentinelPhase(phase: "starting" | "watching" | "satisfied" | "unable" | "withdrawn" | "unavailable"): string;
  /** Why a watcher woke, the first line of one of its turns. */
  woke(why: WokeWhy): string;
  /** When a sentinel next wakes its conversation, and every time it will. */
  sentinelWakeAt(at: number, now: number): string;
  sentinelWakes(times: string[]): string;
  notStopped: string;
  cancel: string;
  /** A job's output opened under its row. */
  jobOutput(command: string): string;
  jobOutputLoading: string;
  jobOutputFailed(why: string): string;
  jobOver: string;
  /** A job running on a machine for so long. */
  jobRunning(job: string, machine: string, lasted: string): string;
  minutes(n: number): string;
  hours(hours: number, minutes: number): string;
  /** Words in the World but in no turn yet: waiting for the session's next
   *  call of a World tool, gone as a letter, or handed over without knowing
   *  whether they went in. */
  landed(how: string, machine: string, why: string | null): string;
  /** Words on their way whose agent has not started for a minute and is
   *  being started again; the agent by the name it goes by. */
  hostRetrying(agent: string | undefined): string;
  /** The turn's line while the agent's host is being started again after
   *  `failures` starts failed. */
  startRetrying(failures: number): string;
  /** Why it did not start, for the pointer to rest on: in plain words where
   *  the interface knows them, else as its machine said it. */
  hostRetryWhy(reason: string): string;
  /** Words waiting for room in their agent login, which runs as many turns
   *  at once as it may: how many turns go before theirs. */
  queuedTurn(ahead: number): string;
  /** Why they wait, for the pointer to rest on. */
  queuedTurnWhy: string;
  /** Why a colleague's words wait in its callee's line. */
  queuedCalleeWhy: string;
  /** Words waiting for room in their machine's memory, `ahead` turns before
   *  them; and why, for the pointer. */
  queuedMemory(ahead: number): string;
  queuedMemoryWhy: string;
  /** A job the resident started has ended, on that machine. */
  jobEnded(job: string, machine: string): string;
  /** The user moved it to another project through the World. */
  movedTo(town: string): string;
  movedOut: string;
  /** The machines and folders a conversation is pointed at, changed. */
  focusChanged(items: string): string;
  focusCleared: string;
  /** The project's brief it was handed with the move, folded. */
  briefHanded: string;
  deskFree(who: string): string;
  deskTaken(who: string): string;
  deskOutside: string;
  /** A background command whose end can no longer reach the conversation. */
  endUndelivered(machine: string): string;
  /** A stop that could not reach the machine of what it was to stop. */
  stopUndelivered(machine: string): string;
  /** Something the World gave up delivering, told in words not known. */
  undelivered: string;
  /** Why it could not be delivered: the machine left the account's network. */
  goneFromNetwork(machine: string): string;
  /** Why it could not be delivered: every network it belongs to was left. */
  networksLeft: string;
  /** How a job or a colleague's turn ended, from the World's own wording
   *  (`exited 0`, `turn completed, 14m`); a wording not known is kept. */
  ended(how: string): string;
}

const zhActs: Record<Act, [string, string, string]> = {
  read: ["读取", "读取中", "读取失败"],
  edit: ["修改", "修改中", "修改失败"],
  create: ["新建", "新建中", "新建失败"],
  delete: ["删除", "删除中", "删除失败"],
  move: ["移动", "移动中", "移动失败"],
  write: ["写入", "写入中", "写入失败"],
  command: ["运行", "运行中", "命令失败"],
  copy: ["复制", "复制中", "复制失败"],
  search: ["搜索", "搜索中", "搜索失败"],
  image: ["看图", "查看中", "查看失败"],
  ask: ["调用", "调用中", "调用失败"],
  message: ["发送", "发送中", "发送失败"],
  fetch: ["获取", "获取中", "获取失败"],
  websearch: ["网页搜索", "搜索中", "搜索失败"],
  tasks: ["待办", "更新中", "更新失败"],
  delegate: ["委派", "委派中", "委派失败"],
  wait: ["等待", "等待中", "等待失败"],
  stop: ["停止", "停止中", "停止失败"],
  resume: ["唤回", "唤回中", "唤回失败"],
  list: ["查看", "查看中", "查看失败"],
  reflex: ["设定巡检", "正在设定巡检", "巡检设定失败"],
};

const enActs: Record<Act, [string, string, string]> = {
  read: ["Read", "Reading", "Read Failed"],
  edit: ["Edited", "Editing", "Edit Failed"],
  create: ["Created", "Creating", "Create Failed"],
  delete: ["Deleted", "Deleting", "Delete Failed"],
  move: ["Moved", "Moving", "Move Failed"],
  write: ["Wrote", "Writing", "Write Failed"],
  command: ["Ran", "Running command", "Command Failed"],
  copy: ["Copied", "Copying", "Copy Failed"],
  search: ["Searched", "Searching", "Search Failed"],
  image: ["Viewed", "Viewing image", "Image Failed"],
  ask: ["Called", "Calling a model", "Call Failed"],
  message: ["Sent", "Writing to a model", "Message Failed"],
  fetch: ["Fetched", "Fetching", "Fetch Failed"],
  websearch: ["Searched the web", "Searching the web", "Web search Failed"],
  tasks: ["Tasks", "Updating tasks", "Tasks Failed"],
  delegate: ["Delegated", "Delegating", "Delegation Failed"],
  wait: ["Waited", "Waiting", "Wait Failed"],
  stop: ["Stopped", "Stopping", "Stop Failed"],
  resume: ["Resumed", "Resuming", "Resume Failed"],
  list: ["Listed", "Listing", "List Failed"],
  reflex: ["Set a check", "Setting a check", "Check Failed"],
};

const index = (tense: Tense) => (tense === "done" ? 0 : tense === "running" ? 1 : 2);

const hhmm = (at: Date) => `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
/** Whole days from `at`'s day to `now`'s. */
const daysBefore = (at: Date, now: Date) =>
  Math.round((Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) - Date.UTC(at.getFullYear(), at.getMonth(), at.getDate())) / 86_400_000);
/** A moment as its day and its time of day, in `locale`. */
const moment = (at: string, locale: string) =>
  new Date(at).toLocaleString(locale, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const zhWeekdays = ["日", "一", "二", "三", "四", "五", "六"];

export const zh: Words = {
  english: false,
  queue: {
    waiting: (count) => `排队 ${count} 条`,
    held: "已暂停，本轮停止",
    notTaken: "已暂停，上一条未发送",
    unsure: "送达状态未知",
    sendNow: "引导",
    sendNowTitle: "立即发送，不等本轮结束",
    edit: "编辑",
    save: "保存",
    cancel: "取消",
    remove: "移除",
    reorder: "拖动调整顺序（或 Alt+↑↓）",
    files: (count) => `${count} 个文件`,
    empty: "队列为空",
    queue: "加入队列",
    paused: "已暂停",
    done: "完成",
    sending: "发送中",
    editingElsewhere: "别处正在改",
  },
  act: (act, tense) => zhActs[act][index(tense)],
  failedTool: (name) => `${name} 失败`,
  tally: (t) => {
    const parts: TallyPart[] = [];
    if (t.edited) parts.push({ said: `修改 ${t.edited} 个文件`, kind: "edited" });
    if (t.ran) parts.push({ said: `运行 ${t.ran} 条命令`, kind: "done" });
    if (t.copied) parts.push({ said: `复制 ${t.copied} 个文件`, kind: "done" });
    if (t.delegated) parts.push({ said: `委派 ${t.delegated} 个子代理`, kind: "done" });
    if (t.asked) parts.push({ said: `调用模型 ${t.asked} 次`, kind: "done" });
    if (t.searched) parts.push({ said: `搜索 ${t.searched} 次`, kind: "done" });
    if (t.read) parts.push({ said: `读取 ${t.read} 个文件`, kind: "done" });
    if (t.coordinated) parts.push({ said: `调度子代理 ${t.coordinated} 次`, kind: "done" });
    if (t.other) parts.push({ said: `调用 ${t.other} 个工具`, kind: "done" });
    if (!parts.length) parts.push({ said: t.thinking ? "Thought" : "活动", kind: "done" });
    if (t.failed) parts.push({ said: `${t.failed} 个失败`, kind: "failed" });
    return parts;
  },
  tallyGap: "　",
  thinking: "Thinking…",
  thinkingAbout: (title) => `Thinking… ${title}`,
  thought: "Thought",
  thoughtFor: (ms) => `Thought for ${clock(ms)}`,
  thinkingTokens: (n) => tokensSaid(n),
  plan: "计划",
  copyMessage: "复制",
  bubbleMore: "展开全文",
  chatMoment: (at, now) => {
    const days = daysBefore(at, now);
    if (days <= 0) return hhmm(at);
    if (days === 1) return `昨天 ${hhmm(at)}`;
    if (days < 7) return `星期${zhWeekdays[at.getDay()]} ${hhmm(at)}`;
    const date = `${at.getMonth() + 1}月${at.getDate()}日 ${hhmm(at)}`;
    return at.getFullYear() === now.getFullYear() ? date : `${at.getFullYear()}年${date}`;
  },
  chatMomentFull: (at) => `${at.getFullYear()}年${at.getMonth() + 1}月${at.getDate()}日 星期${zhWeekdays[at.getDay()]} ${hhmm(at)}:${String(at.getSeconds()).padStart(2, "0")}`,
  bubbleLess: "收起",
  copyCode: "复制代码",
  rewind: "编辑并重发",
  fork: "从这里分叉",
  backTo: (name) => `回到「${name}」`,
  find: {
    find: "查找",
    placeholder: "在对话中查找…",
    count: (current, total) => `${current} / ${total}`,
    none: "无结果",
    previous: "上一个",
    next: "下一个",
    close: "关闭查找",
  },
  you: (machine) => `来自 ${machine}`,
  world: "Fastctx",
  aPage: (name) => `页面「${name}」`,
  compacted: "上下文已压缩",
  compactedTimes: (count) => `上下文已压缩 ${count} 次`,
  compactionFailed: "上下文压缩失败",
  commandRunning: (name) =>
    ({ compact: "正在压缩…", review: "正在审查…", fork: "正在分叉…", rewind: "正在回退…", rename: "正在改名…", model: "正在换模型…", goal: "正在设目标…" })[name] ?? `正在运行 /${name}…`,
  commandFailed: (name) => `/${name} 未成功`,
  commandUnsure: (name) => `/${name} 结果未知`,
  commandRan: (name) => `/${name} 已执行`,
  goalSet: "已设为目标",
  goalTold: (fact, category) =>
    ({
      opened: "目标已开始",
      user_stopped: "你停下了这一轮，目标已暂停",
      requester_paused: "请它来的对话暂停了目标",
      use_paused: "这段对话所用的登录已暂停使用，目标随之暂停",
      compacted: "上一轮放不下上下文，已压缩后继续",
      context_again: "压缩后的第一轮仍放不下上下文",
      standing_remind: "目标仍开着，这次停下没有留下能叫醒它的东西",
      standing_unwoken: "一直挂着的目标连续两次停下、没有留下能叫醒它的东西，已暂停",
      waiting_changed: "同事的目标变了，这段对话等待的事随之改变",
      review_exhausted: "已连续送出两条哨兵的建议，这次停下照准",
      review_failed: "目标的哨兵三次都未能判断这次停下",
      unreviewed: "这个目标没有哨兵核查，这次停下留给你看",
      retry_limit: "目标在这台机器在线时连续出错六小时，已设为阻碍",
      quota_recovered: "额度暂停已结束，目标继续",
      quota_unknown: "宿主尚未确认可以正常使用额度",
      stopped: `上一轮出错停下（${category}），重新开始`,
      advice: "目标的哨兵给了一条建议",
    })[fact],
  goalMore: "详情",
  rewound: (files) => (files ? "已回退到本轮之前" : "已回退到本轮之前，改动的文件未还原"),
  forkPartial: "已分叉，部分内容未带入",
  turnsEarlier: (turns) => (turns > 0 ? `更早的 ${turns} 轮` : "更早的记录"),
  sayUrgent: "要紧",
  viewSaid: "只看对话",
  viewSteps: "显示每一步",
  turnsBetween: (turns) => (turns > 0 ? `中间还有 ${turns} 轮` : "中间还有记录"),
  toLatest: "回到最新",
  stepsEarlier: (steps) => `更早的 ${steps} 步`,
  turn: (how, reason) => {
    if (how === "completed") return null;
    const said = how === "failed" ? "本轮失败" : how === "interrupted" ? "已中断" : `本轮结束：${how}`;
    return reason ? `${said}：${reason}` : said;
  },
  wentOnAs: (job) => `转入后台 ${job}`,
  rowFailed: "失败",
  exited: (code) => `退出 ${code}`,
  cut: "本轮结束时仍在运行",
  unknown: "结果未知",
  declined: "已拒绝",
  showWhole: (size) => `展开全部（${size}）`,
  showWholeAgain: (size) => `未能读取，重试（${size}）`,
  wholeTooLarge: (size) => `整条有 ${size}，无法在此展开`,
  showLess: "− 收起",
  copy: "复制",
  copied: "已复制",
  copyDiff: "复制改动",
  sendPlaceholder: (agent) => `发消息给 ${agent}…`,
  send: "发送",
  stop: "停止",
  stopAgain: "再次停止",
  notStoppedYet: "本轮尚未停止",
  turnNotStopped: () => "停止失败",
  uncertain: () => "送达状态未知",
  sending: "发送中",
  context: (percent) => `上下文 ${percent}%`,
  working: "工作中",
  starting: "启动中",
  startFailed: "启动失败",
  startWhy: (why) => known(why, zhProblems),
  idle: "空闲",
  removed: "已归档",
  removedNote: "已归档，对话仅供查看",
  assistEnded: "协助已结束",
  assistEndedNote: "协助已结束，对话仅供查看",
  departed: "已无法访问",
  departedNote: "所在机器已无法访问，对话仅供查看",
  sealed: "已封存",
  sealedNote: "已触发 Claude 的安全分类器，对话已封存，不再接收输入",
  stoppedForGood: "已停止",
  stoppedForGoodNote: "发起此项工作的对话已封存，此对话已停止，不再接收输入",
  pausedNote: "此对话在该登录上的使用已暂停，待机器持有者解除暂停后方可继续",
  readArchive: "查看留档",
  notConnected: "未连接",
  waitingForYou: "等待回复",
  on: (machine) => machine,
  assistFrom: (owner) => `来自 ${owner}`,
  listSeparator: "、",
  figureGap: "　",
  moreLines: (n) => `+ ${n.toLocaleString("zh-CN")} 行`,
  unchangedLines: (n) => `${n} 行未改动`,
  fullScreen: "查看全部",
  deeds: {
    raw: "原文",
    folded: (steps) => `更早的 ${steps.toLocaleString("zh-CN")} 步`,
    foldedTimes: (count) => `${count.toLocaleString("zh-CN")} 次`,
    foldedSpan: (first, last) => `${moment(first, "zh-CN")} 至 ${moment(last, "zh-CN")}`,
    tests: (passed, failed, ignored) => [`${passed} 个通过`, failed ? `${failed} 个失败` : "", ignored ? `${ignored} 个跳过` : ""].filter(Boolean).join("，"),
    failed: (n) => `${n} 个失败`,
    passed: (n) => `${n} 个通过`,
    skippedTests: (n) => `${n} 个跳过`,
    searches: (n) => `搜索 ${n} 次`,
    pushedTo: (branch) => `推到 ${branch}`,
    commandsRun: (n) => `${n} 条命令`,
    moreCommands: (n) => `等 ${n} 条`,
    looks: { machines: "机器", working: "在做的事", projects: "项目", plan: "计划", goal: "目标", accounts: "账号", usage: (of) => `${of} 的用法` },
    world: { wait: "等待", stop: "停止", enter: "进入", plan: "更新", sense: "盯着", look: "查看" },
    thePlan: "计划",
    goal: {
      complete: { verb: "完成", object: "目标", said: "目标完成了" },
      blocked: { verb: "标记", object: "目标受阻", said: "目标受阻" },
      pause: { verb: "暂停", object: "目标", said: "目标暂停了" },
    },
    ago: (ms) => {
      const minutes = Math.floor(ms / 60_000);
      if (minutes < 1) return "刚刚";
      if (minutes < 60) return `${minutes} 分钟前`;
      const hours = Math.floor(minutes / 60);
      return hours < 24 ? `${hours} 小时前` : `${Math.floor(hours / 24)} 天前`;
    },
    ended: (end) =>
      end.kind === "exited" ? (end.code === 0 ? "已完成" : `退出 ${end.code}`) : end.kind === "stopped" ? "已停止" : end.kind === "not_run" ? "未能运行" : "未完成",
    stopped: (how) => ({ stopped: "已停止", already_stopped: "此前已停止", had_ended: "此前已结束", not_cleanly: "未完全停止", still_running: "仍在运行" })[how],
    machines: (n) => `${n} 台`,
    troubled: (n) => `${n} 台出错`,
    lastLines: "最后几行",
    fed: "用上一行的输出",
    version: (n) => `第 ${n} 版`,
    page: (n) => `第 ${n} 页`,
    copied: (files, size) => `${files} 个文件　${size}`,
    same: (n) => `${n} 个相同`,
    notCopied: (n) => `${n} 个未复制`,
    inBackground: "在后台继续",
    entered: "已进入此项目",
    watching: "有变化时唤醒",
    looked: (n) => `查看 ${n} 次`,
    errors: (n) => `${n} 个错误`,
    warnings: (n) => `${n} 个警告`,
    clean: "没有错误和警告",
    files: (n) => `${n} 个文件`,
    noChanges: "没有改动",
    upToDate: "已是最新",
    rejected: "被拒绝",
    hits: (n, files) => (files > 1 ? `${files} 个文件中 ${n} 处` : `${n} 处`),
    more: (n) => `还有 ${n} 处`,
    skipped: (n) => `省略 ${n} 行`,
    lines: (first, last, of) => (of ? `第 ${first}–${last} 行，共 ${of} 行` : `第 ${first}–${last} 行`),
    states: { modified: "已修改", added: "新文件", deleted: "已删除", renamed: "已重命名", untracked: "未跟踪", conflict: "冲突" },
    verbs: { search: "搜索", read: "读取", test: "测试", check: "检查", build: "构建", commit: "提交", push: "推送", status: "查看", log: "查看", run: "运行" },
    tree: "工作区",
    history: "提交历史",
    commits: (n) => `${n} 次提交`,
  },
  output: {
    input: "输入",
    printed: "输出",
    copyOutput: "复制输出",
    script: "脚本",
    nothing: "没有输出",
    linesLeftOut: (n) => `⋯ 省略 ${n.toLocaleString("zh-CN")} 行`,
    charsLeftOut: (n) => `⋯ 省略 ${n.toLocaleString("zh-CN")} 个字符`,
    unreadable: "此行无法显示",
    modelCopy: "模型收到的",
    whole: "完整输出",
    wholeGone: "完整输出已不在该机器上",
    diffGone: "改动详情已不在该机器上",
    reading: "读取中…",
    readFailed: "读取失败",
    fileMissing: "找不到这个文件",
  },
  turnInfo: {
    model: "模型",
    effort: "推理强度",
    requested: (effort) => `${effort}（请求）`,
    took: "用时",
    tokens: "用量",
    spent: (input, cached, output, reasoning) =>
      [`输入 ${input.toLocaleString("zh-CN")}`, cached ? `缓存命中 ${cached.toLocaleString("zh-CN")}` : "", `输出 ${output.toLocaleString("zh-CN")}`, reasoning ? `其中推理 ${reasoning.toLocaleString("zh-CN")}` : ""]
        .filter(Boolean)
        .join("，"),
    cost: "花费",
    costOf: (usd) => (underCent(usd) ? "不到 $0.01" : `约 ${dollars(usd)}`),
    limits: "额度",
    window: (name, minutes) => (minutes === 300 || name.startsWith("five_hour") ? "5 小时" : minutes === 10080 || name.startsWith("seven_day") ? "7 天" : name),
    requests: "查看每个请求",
  },
  took: (ms) => {
    const seconds = Math.max(0, Math.round(ms / 1000));
    if (seconds < 60) return `${seconds} 秒`;
    const minutes = Math.floor(seconds / 60);
    if (minutes < 60) return seconds % 60 ? `${minutes} 分 ${seconds % 60} 秒` : `${minutes} 分`;
    return minutes % 60 ? `${Math.floor(minutes / 60)} 小时 ${minutes % 60} 分` : `${Math.floor(minutes / 60)} 小时`;
  },
  steps: (n) => `${n} 步`,
  copyAnswer: "复制回答",
  regenerate: "重新回答",
  answered: (label, took) => (took ? `${label} 交回　${took}` : `${label} 交回`),
  answerFailed: (label) => `${label} 本轮失败`,
  colleagueAsks: (question) => `同事问：${question}`,
  colleagueSaid: (label) => `${label} 说`,
  colleagueAsked: "同事有一个问题",
  goalReported: (label, status, took) =>
    status === "blocked" ? `${label} 受阻` : status === "paused" ? `${label} 已暂停` : `${label} 完成　${took}`,
  watchEnded: () => "已停止同步",
  watchRefused: "当前账号无权查看此对话",
  watchInterrupted: () => "连接中断，正在重连…",
  brokenFor: (took, why) => (why ? `已断开 ${took}：${why}` : `已断开 ${took}`),
  notSent: (why) => known(why, zhProblems) ?? "发送失败",
  notDone: (why) => known(why, zhProblems) ?? "未完成",
  waitingToSend: "等待发送",
  notConfirmed: "送达状态未知",
  sendAgain: "重发",
  takeAway: "移除",
  health: {
    reconnecting: "连接中断，正在重试",
    safety: "OpenAI 正在对本轮输出进行额外安全审查",
    rerouted: "OpenAI 已将本轮切换到其他模型",
    tools_missing: "Fastctx 工具未连接",
    tool_server: "部分工具未能启动",
    warning: "有一条提醒",
    error: "本轮出错",
  },
  allowanceUsed: zhProblems.allowanceUsed,
  pluginUnloaded: "Claude Code 已卸载 Fastctx 插件，会话将重新打开",
  files: {
    reveal: "在文件夹中显示",
    copyPath: "复制路径",
    copied: "已复制路径",
    on: (machine, path) => `${machine} 上的 ${path}`,
    openFailed: (why) => known(why, zhProblems) ?? "无法打开此文件",
    gone: "原件已不在",
    fetching: (name, share) => (share === null ? `正在获取 ${name}` : `正在获取 ${name}　${share}%`),
    fetchInterrupted: (name) => `${name}：连接中断，正在重连…`,
  },
  pictures: {
    close: "关闭",
    previous: "上一张",
    next: "下一张",
    copyImage: "复制图片",
    saveAs: "另存为",
    copyPath: "复制路径",
    reveal: "在文件夹中显示",
    copied: "已复制",
    saved: "已保存",
    gone: "原件已不在",
    failed: (why) => known(why, zhProblems) ?? "获取失败",
    counter: (at, of) => `${at} / ${of}`,
    fetching: (share) => (share === null ? "正在获取…" : `正在获取… ${share}%`),
    interrupted: "连接中断，正在重连…",
  },
  openColleague: "查看",
  agents: {
    failed: "失败",
    stopped: "已停止",
    waiting: "等待中",
    more: "展开",
    less: "收起",
    reading: "正在读取…",
    unreadable: "无法读取记录",
    nothing: "尚未开始",
    done: (task) => (task ? `子代理已完成：${task}` : "子代理已完成"),
    failedTold: (task) => (task ? `子代理失败：${task}` : "子代理失败"),
    stoppedTold: (task) => (task ? `子代理已停止：${task}` : "子代理已停止"),
    tools: (n) => `${n} 次工具调用`,
    unknownAgents: (n) => `${n} 个子代理`,
  },
  stillRunning: "运行中",
  stopJobAsk: "停止此命令？智能体将收到手动停止的通知。",
  withdrawSentinel: "撤销",
  withdrawSentinelAsk: "撤销这项观测？",
  sentinelPhase: (phase) =>
    ({ starting: "启动中", watching: "观测中", satisfied: "已成立", unable: "无法观测", withdrawn: "已撤销", unavailable: "暂不可达" })[phase],
  sentinelWakeAt: (at, now) => wakeTime(at, now, "zh-CN", "明天"),
  woke: (why) =>
    ({
      started: "首次观测",
      due: "到达设定时刻",
      reflex: "巡检发现变化",
      broken: "巡检中断",
      withdrawn: "观测已撤销",
      review: "目标已停，复核一次",
    })[why.kind],
  sentinelWakes: (times) => `定时唤醒对话：${times.join("、")}`,
  notStopped: "停止失败",
  cancel: "取消",
  jobOutput: (command) => `${command} 的输出`,
  jobOutputLoading: "正在读取…",
  jobOutputFailed: (why) => known(why, zhProblems) ?? "无法读取输出",
  jobOver: "已结束",
  jobRunning: (job, machine, lasted) => `${job}　${machine}　${lasted}`,
  minutes: (n) => (n < 1 ? "不到 1 分钟" : `${n} 分钟`),
  hours: (hours, minutes) => (minutes ? `${hours} 小时 ${minutes} 分` : `${hours} 小时`),
  // Words that wait for a known reason say it, as a refused turn's do.
  landed: (how, machine, why) =>
    how === "waiting" && why && known(why, zhProblems)
      ? known(why, zhProblems)!
      : how === "sent"
      ? `已发往 ${machine}`
      : how === "uncertain"
        ? "送达状态未知"
        : how === "kept"
          ? "排队中，本轮结束后送达"
          : "下次调用 Fastctx 工具时送达",
  hostRetrying: (agent) => (agent ? `${agent} 未能启动，正在重试` : "未能启动，正在重试"),
  startRetrying: (failures) => `未能启动　第 ${failures} 次重试`,
  hostRetryWhy: (reason) => known(reason, zhProblems) ?? reason,
  queuedTurn: (ahead) => (ahead ? `排队中，前面 ${ahead} 个` : "排队中，下一个执行"),
  queuedTurnWhy: "此登录同时运行的轮数已达上限；主人优先，受协助的账号依次轮流",
  queuedCalleeWhy: "并发协作已达上限，其中一项完成后开始",
  queuedMemory: (ahead) => (ahead ? `等待内存，前面 ${ahead} 个` : "等待内存"),
  queuedMemoryWhy: "该机器可用内存低于为智能体保留的余量；有一轮结束或内存释放后开始",
  jobEnded: (_job, machine) => `后台命令在 ${machine} 上结束`,
  movedTo: (town) => `已移到项目 ${town}`,
  movedOut: "已移出项目",
  focusChanged: (items) => `机器与文件夹：${items}`,
  focusCleared: "机器与文件夹：未选",
  briefHanded: "项目说明",
  deskFree: (who) => `${who} 本轮结束，屏幕已空闲`,
  deskTaken: (who) => `${who} 正在使用屏幕，结束后通知`,
  deskOutside: "屏幕正被 Fastctx 之外的会话占用",
  endUndelivered: (machine) => `${machine} 上后台命令的结果无法送达`,
  stopUndelivered: (machine) => `停止指令未能送达 ${machine}`,
  undelivered: "有内容未能送达",
  goneFromNetwork: (machine) => `${machine} 已不在此账号的网络中`,
  networksLeft: "所属网络均已退出",
  ended: (how) =>
    endedIn(how, {
      exited: (code) => `退出 ${code}`,
      signal: (signal) => `被信号 ${signal} 结束`,
      stopped: "已停止",
      finished: "已完成",
      interrupted: "中断",
      failed: "出错",
      couldNotRun: "未能运行",
      other: "已结束",
      turn: (how, reason) =>
        (how === "completed" ? "本轮完成" : how === "failed" ? "本轮失败" : how === "interrupted" ? "本轮中断" : `本轮 ${how}`) +
        (reason ? `：${reason}` : ""),
      inTurn: "本轮进行中",
    }),
};

export const en: Words = {
  english: true,
  queue: {
    waiting: (count) => `${count} queued`,
    held: "Paused, turn stopped",
    notTaken: "Paused, last one not sent",
    unsure: "Delivery unknown",
    sendNow: "Guide",
    sendNowTitle: "Send now without waiting for this turn",
    edit: "Edit",
    save: "Save",
    cancel: "Cancel",
    remove: "Remove",
    reorder: "Drag to reorder (or Alt+↑↓)",
    files: (count) => `${count} files`,
    empty: "Queue is empty",
    queue: "Add to queue",
    paused: "Paused",
    done: "Done",
    sending: "Sending",
    editingElsewhere: "Being edited elsewhere",
  },
  act: (act, tense) => enActs[act][index(tense)],
  failedTool: (name) => `${name} Failed`,
  tally: (t) => {
    const plural = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;
    const parts: TallyPart[] = [];
    if (t.edited) parts.push({ said: `edited ${plural(t.edited, "file", "files")}`, kind: "edited" });
    if (t.ran) parts.push({ said: `ran ${plural(t.ran, "command", "commands")}`, kind: "done" });
    if (t.copied) parts.push({ said: `copied ${plural(t.copied, "file", "files")}`, kind: "done" });
    if (t.delegated) parts.push({ said: `delegated ${plural(t.delegated, "agent", "agents")}`, kind: "done" });
    if (t.asked) parts.push({ said: `called ${plural(t.asked, "model", "models")}`, kind: "done" });
    if (t.searched) parts.push({ said: t.searched === 1 ? "searched once" : `searched ${t.searched} times`, kind: "done" });
    if (t.read) parts.push({ said: `read ${plural(t.read, "file", "files")}`, kind: "done" });
    if (t.coordinated) parts.push({ said: t.coordinated === 1 ? "coordinated agents once" : `coordinated agents ${t.coordinated} times`, kind: "done" });
    if (t.other) parts.push({ said: plural(t.other, "tool call", "tool calls"), kind: "done" });
    if (!parts.length) parts.push({ said: t.thinking ? "Thought" : "Activity", kind: "done" });
    parts[0] = { ...parts[0]!, said: parts[0]!.said.charAt(0).toUpperCase() + parts[0]!.said.slice(1) };
    if (t.failed) parts.push({ said: `${t.failed} failed`, kind: "failed" });
    return parts;
  },
  tallyGap: ", ",
  thinking: "Thinking…",
  thinkingAbout: (title) => `Thinking… ${title}`,
  thought: "Thought",
  thoughtFor: (ms) => `Thought for ${clock(ms)}`,
  thinkingTokens: (n) => tokensSaid(n),
  plan: "Plan",
  copyMessage: "Copy",
  bubbleMore: "Show all",
  chatMoment: (at, now) => {
    const days = daysBefore(at, now);
    if (days <= 0) return hhmm(at);
    if (days === 1) return `Yesterday ${hhmm(at)}`;
    if (days < 7) return `${at.toLocaleDateString("en", { weekday: "short" })} ${hhmm(at)}`;
    const date = at.toLocaleDateString("en", at.getFullYear() === now.getFullYear() ? { month: "short", day: "numeric" } : { month: "short", day: "numeric", year: "numeric" });
    return `${date} ${hhmm(at)}`;
  },
  chatMomentFull: (at) => at.toLocaleString("en", { dateStyle: "full", timeStyle: "medium" }),
  bubbleLess: "Show less",
  copyCode: "Copy code",
  rewind: "Edit and resend",
  fork: "Fork from here",
  backTo: (name) => `Back to ${name}`,
  find: {
    find: "Find",
    placeholder: "Find in conversation…",
    count: (current, total) => `${current} of ${total}`,
    none: "No matches",
    previous: "Previous",
    next: "Next",
    close: "Close find",
  },
  you: (machine) => `From ${machine}`,
  world: "Fastctx",
  aPage: (name) => `the page “${name}”`,
  compacted: "Context compacted",
  compactedTimes: (count) => `Context compacted ${count} times`,
  compactionFailed: "Context compaction failed",
  commandRunning: (name) =>
    ({ compact: "Compacting…", review: "Reviewing…", fork: "Forking…", rewind: "Rewinding…", rename: "Renaming…", model: "Changing model…", goal: "Setting the goal…" })[name] ?? `Running /${name}…`,
  commandFailed: (name) => `/${name} did not go through`,
  commandUnsure: (name) => `Not sure whether /${name} went through`,
  commandRan: (name) => `/${name} ran`,
  goalSet: "Set as the goal",
  goalTold: (fact, category) =>
    ({
      opened: "The goal is on",
      user_stopped: "You stopped this turn; the goal is paused",
      requester_paused: "The conversation that asked for it paused the goal",
      use_paused: "The login this conversation uses is paused, and the goal with it",
      compacted: "The last turn's context did not fit; compacted, and going on",
      context_again: "The first turn after compaction still did not fit its context",
      standing_remind: "The goal stands, and this stop left nothing to wake it",
      standing_unwoken: "The standing goal stopped twice with nothing to wake it, and is paused",
      waiting_changed: "The colleague's goal changed what this conversation waits for",
      review_exhausted: "Two of the sentinel's suggestions in a row were given; this stop stands",
      review_failed: "The goal's sentinel could not judge this stop in three tries",
      unreviewed: "No sentinel checks this goal; this stop is left for you to look at",
      retry_limit: "The goal failed for six hours while this machine was online, and is blocked",
      quota_recovered: "The usage pause is over; the goal goes on",
      quota_unknown: "The host has not confirmed that ordinary usage is allowed",
      stopped: `The last turn stopped on an error (${category}); starting again`,
      advice: "The goal's sentinel made a suggestion",
    })[fact],
  goalMore: "Details",
  rewound: (files) => (files ? "Back to before this turn" : "Back to before this turn; changed files were not restored"),
  forkPartial: "Forked; part of it did not come over",
  turnsEarlier: (turns) => (turns === 1 ? "1 earlier turn" : turns > 0 ? `${turns} earlier turns` : "Earlier turns"),
  sayUrgent: "Urgent",
  viewSaid: "Show only what was said",
  viewSteps: "Show every step",
  turnsBetween: (turns) => (turns === 1 ? "1 more turn between" : turns > 0 ? `${turns} more turns between` : "More turns between"),
  toLatest: "Back to latest",
  stepsEarlier: (steps) => (steps === 1 ? "1 earlier step" : `${steps} earlier steps`),
  turn: (how, reason) => {
    if (how === "completed") return null;
    const said = how === "failed" ? "Turn failed" : how === "interrupted" ? "Interrupted" : `Turn ended: ${how}`;
    return reason ? `${said}: ${reason}` : said;
  },
  wentOnAs: (job) => `went on as ${job}`,
  rowFailed: "failed",
  exited: (code) => `exit ${code}`,
  cut: "still running when the turn ended",
  unknown: "outcome unknown",
  declined: "denied",
  showWhole: (size) => `Show all (${size})`,
  showWholeAgain: (size) => `Could not read it. Try again (${size})`,
  wholeTooLarge: (size) => `The whole is ${size}, too large to show here`,
  showLess: "− show less",
  copy: "Copy",
  copied: "Copied",
  copyDiff: "Copy diff",
  sendPlaceholder: (agent) => `Message ${agent}…`,
  send: "Send",
  stop: "Stop",
  stopAgain: "Stop again",
  notStoppedYet: "Not stopped yet",
  turnNotStopped: () => "Could not stop",
  uncertain: () => "Delivery unknown",
  sending: "Sending",
  context: (percent) => `Context ${percent}%`,
  working: "Working",
  starting: "Starting",
  startFailed: "Could not start",
  startWhy: (why) => known(why, enProblems),
  idle: "Idle",
  removed: "Archived",
  removedNote: "Archived; the conversation is read-only",
  assistEnded: "Assistance ended",
  assistEndedNote: "Assistance ended; the conversation is read-only",
  departed: "No longer reachable",
  departedNote: "Its machine is no longer reachable; the conversation is read-only",
  sealed: "Sealed",
  sealedNote: "Claude's safety classifier was triggered; the conversation is sealed and accepts no further input",
  stoppedForGood: "Stopped",
  stoppedForGoodNote: "The conversation that started this work was sealed; this conversation has stopped and accepts no further input",
  pausedNote: "This conversation's use of the login is paused; it goes on once the machine's holder lifts the pause",
  readArchive: "View archive",
  notConnected: "not connected",
  waitingForYou: "Waiting for your reply",
  on: (machine) => machine,
  assistFrom: (owner) => `from ${owner}`,
  listSeparator: ", ",
  figureGap: " ",
  moreLines: (n) => `+ ${n.toLocaleString("en")} more line${n === 1 ? "" : "s"}`,
  unchangedLines: (n) => `${n} unchanged lines`,
  fullScreen: "View all",
  deeds: {
    raw: "Raw output",
    folded: (steps) => (steps === 1 ? "1 earlier step" : `${steps.toLocaleString("en")} earlier steps`),
    foldedTimes: (count) => (count === 1 ? "once" : `${count.toLocaleString("en")} times`),
    foldedSpan: (first, last) => `${moment(first, "en")} to ${moment(last, "en")}`,
    tests: (passed, failed, ignored) => [`${passed} passed`, failed ? `${failed} failed` : "", ignored ? `${ignored} skipped` : ""].filter(Boolean).join(", "),
    failed: (n) => `${n} failed`,
    passed: (n) => `${n} passed`,
    skippedTests: (n) => `${n} skipped`,
    searches: (n) => `${n} search${n === 1 ? "" : "es"}`,
    pushedTo: (branch) => `pushed to ${branch}`,
    commandsRun: (n) => `${n} command${n === 1 ? "" : "s"}`,
    moreCommands: (n) => `and ${n} more`,
    looks: { machines: "the machines", working: "what is working", projects: "the projects", plan: "the plan", goal: "the goal", accounts: "the accounts", usage: (of) => `how to use ${of}` },
    world: { wait: "Waited for", stop: "Stopped", enter: "Entered", plan: "Updated", sense: "Watching", look: "Looked at" },
    thePlan: "the plan",
    goal: {
      complete: { verb: "Completed", object: "the goal", said: "The goal is complete" },
      blocked: { verb: "Marked", object: "the goal blocked", said: "The goal is blocked" },
      pause: { verb: "Paused", object: "the goal", said: "The goal is paused" },
    },
    ago: (ms) => {
      const minutes = Math.floor(ms / 60_000);
      if (minutes < 1) return "just now";
      if (minutes < 60) return `${minutes} minute${minutes === 1 ? "" : "s"} ago`;
      const hours = Math.floor(minutes / 60);
      if (hours < 24) return `${hours} hour${hours === 1 ? "" : "s"} ago`;
      const days = Math.floor(hours / 24);
      return `${days} day${days === 1 ? "" : "s"} ago`;
    },
    ended: (end) =>
      end.kind === "exited" ? (end.code === 0 ? "finished" : `exit ${end.code}`) : end.kind === "stopped" ? "stopped" : end.kind === "not_run" ? "did not start" : "did not finish",
    stopped: (how) => ({ stopped: "stopped", already_stopped: "already stopped", had_ended: "had already ended", not_cleanly: "not stopped cleanly", still_running: "still running" })[how],
    machines: (n) => `${n} machine${n === 1 ? "" : "s"}`,
    troubled: (n) => `${n} failed`,
    lastLines: "Last lines",
    fed: "Takes the output of the row above",
    version: (n) => `version ${n}`,
    page: (n) => `page ${n}`,
    copied: (files, size) => `${files} file${files === 1 ? "" : "s"}, ${size}`,
    same: (n) => `${n} already the same`,
    notCopied: (n) => `${n} not copied`,
    inBackground: "Goes on in the background",
    entered: "Works in this project from now on",
    watching: "Wakes the conversation when it happens",
    looked: (n) => `${n} look${n === 1 ? "" : "s"}`,
    errors: (n) => `${n} error${n === 1 ? "" : "s"}`,
    warnings: (n) => `${n} warning${n === 1 ? "" : "s"}`,
    clean: "No errors or warnings",
    files: (n) => `${n} file${n === 1 ? "" : "s"}`,
    noChanges: "Nothing changed",
    upToDate: "Up to date",
    rejected: "Rejected",
    hits: (n, files) => (files > 1 ? `${n} in ${files} files` : `${n} match${n === 1 ? "" : "es"}`),
    more: (n) => `${n} more`,
    skipped: (n) => `${n} line${n === 1 ? "" : "s"} left out`,
    lines: (first, last, of) => (of ? `Lines ${first}–${last} of ${of}` : `Lines ${first}–${last}`),
    states: { modified: "Modified", added: "New", deleted: "Deleted", renamed: "Renamed", untracked: "Untracked", conflict: "Conflict" },
    verbs: { search: "Searched", read: "Read", test: "Tested", check: "Checked", build: "Built", commit: "Committed", push: "Pushed", status: "Looked at", log: "Looked at", run: "Ran" },
    tree: "the working tree",
    history: "the history",
    commits: (n) => `${n} commit${n === 1 ? "" : "s"}`,
  },
  output: {
    input: "Input",
    printed: "Output",
    copyOutput: "Copy output",
    script: "Script",
    nothing: "Nothing printed",
    linesLeftOut: (n) => `⋯ ${n.toLocaleString("en")} line${n === 1 ? "" : "s"} left out`,
    charsLeftOut: (n) => `⋯ ${n.toLocaleString("en")} character${n === 1 ? "" : "s"} left out`,
    unreadable: "This line cannot be shown",
    modelCopy: "What the model got",
    whole: "Full output",
    wholeGone: "The full output is no longer on that machine",
    diffGone: "This change's details are no longer on that machine",
    reading: "Reading…",
    readFailed: "Could not read it",
    fileMissing: "File not found",
  },
  turnInfo: {
    model: "Model",
    effort: "Effort",
    requested: (effort) => `${effort} (requested)`,
    took: "Took",
    tokens: "Usage",
    spent: (input, cached, output, reasoning) =>
      [`${input.toLocaleString("en")} in`, cached ? `${cached.toLocaleString("en")} cached` : "", `${output.toLocaleString("en")} out`, reasoning ? `${reasoning.toLocaleString("en")} reasoning` : ""]
        .filter(Boolean)
        .join(", "),
    cost: "Cost",
    costOf: (usd) => (underCent(usd) ? "under $0.01" : `≈ ${dollars(usd)}`),
    limits: "Limits",
    window: (name, minutes) => (minutes === 300 || name.startsWith("five_hour") ? "5 hours" : minutes === 10080 || name.startsWith("seven_day") ? "7 days" : name),
    requests: "View requests",
  },
  took: (ms) => {
    const seconds = Math.max(0, Math.round(ms / 1000));
    if (seconds < 60) return `${seconds}s`;
    const minutes = Math.floor(seconds / 60);
    if (minutes < 60) return seconds % 60 ? `${minutes}m ${seconds % 60}s` : `${minutes}m`;
    return minutes % 60 ? `${Math.floor(minutes / 60)}h ${minutes % 60}m` : `${Math.floor(minutes / 60)}h`;
  },
  steps: (n) => `${n} step${n === 1 ? "" : "s"}`,
  copyAnswer: "Copy answer",
  regenerate: "Answer again",
  answered: (label, took) => (took ? `${label} handed back after ${took}` : `${label} handed back`),
  answerFailed: (label) => `${label}: turn failed`,
  colleagueAsks: (question) => `A colleague asks: ${question}`,
  colleagueSaid: (label) => `${label} says`,
  colleagueAsked: "A colleague asks a question",
  goalReported: (label, status, took) =>
    status === "blocked" ? `${label} is blocked` : status === "paused" ? `${label} paused` : `${label} done after ${took}`,
  watchEnded: () => "Sync stopped",
  watchRefused: "Your account cannot see this conversation",
  watchInterrupted: () => "Disconnected, reconnecting…",
  brokenFor: (took, why) => (why ? `Disconnected for ${took}: ${why}` : `Disconnected for ${took}`),
  notSent: (why) => known(why, enProblems) ?? "Could not send",
  notDone: (why) => known(why, enProblems) ?? "Could not complete",
  waitingToSend: "Waiting to send",
  notConfirmed: "Delivery unknown",
  sendAgain: "Resend",
  takeAway: "Remove",
  health: {
    reconnecting: "Connection lost, retrying",
    safety: "OpenAI is giving this turn's output extra safety review",
    rerouted: "OpenAI moved this turn to another model",
    tools_missing: "Fastctx's tools are not connected",
    tool_server: "A set of tools did not start",
    warning: "A notice",
    error: "This turn hit an error",
  },
  allowanceUsed: enProblems.allowanceUsed,
  pluginUnloaded: "Claude Code unloaded Fastctx's plugin; the session starts again",
  files: {
    reveal: "Show in folder",
    copyPath: "Copy path",
    copied: "Path copied",
    on: (machine, path) => `${path} on ${machine}`,
    openFailed: (why) => known(why, enProblems) ?? "Could not open the file",
    gone: "The original is gone",
    fetching: (name, share) => (share === null ? `Fetching ${name}` : `Fetching ${name}, ${share}%`),
    fetchInterrupted: (name) => `${name}: disconnected, reconnecting…`,
  },
  pictures: {
    close: "Close",
    previous: "Previous",
    next: "Next",
    copyImage: "Copy image",
    saveAs: "Save as",
    copyPath: "Copy path",
    reveal: "Show in folder",
    copied: "Copied",
    saved: "Saved",
    gone: "The original is gone",
    failed: (why) => known(why, enProblems) ?? "Could not get it",
    counter: (at, of) => `${at} / ${of}`,
    fetching: (share) => (share === null ? "Fetching…" : `Fetching… ${share}%`),
    interrupted: "Disconnected, reconnecting…",
  },
  openColleague: "Open",
  agents: {
    failed: "failed",
    stopped: "stopped",
    waiting: "waiting",
    more: "Show all",
    less: "Show less",
    reading: "Reading…",
    unreadable: "Its record cannot be read",
    nothing: "Not started yet",
    done: (task) => (task ? `Agent finished: ${task}` : "Agent finished"),
    failedTold: (task) => (task ? `Agent failed: ${task}` : "Agent failed"),
    stoppedTold: (task) => (task ? `Agent stopped: ${task}` : "Agent stopped"),
    tools: (n) => (n === 1 ? "1 tool call" : `${n} tool calls`),
    unknownAgents: (n) => (n === 1 ? "1 agent" : `${n} agents`),
  },
  stillRunning: "Still under way",
  stopJobAsk: "Stop this command? The agent will be told you stopped it.",
  withdrawSentinel: "Withdraw",
  withdrawSentinelAsk: "Withdraw this watcher?",
  sentinelPhase: (phase) =>
    ({ starting: "starting", watching: "watching", satisfied: "found", unable: "unable to watch", withdrawn: "withdrawn", unavailable: "unreachable" })[phase],
  sentinelWakeAt: (at, now) => wakeTime(at, now, "en-US", "tomorrow"),
  woke: (why) =>
    ({
      started: "First look",
      due: "A set time came",
      reflex: "A check saw a change",
      broken: "A check broke off",
      withdrawn: "Withdrawn",
      review: "The goal stopped; a review",
    })[why.kind],
  sentinelWakes: (times) => `Wakes the conversation at ${times.join(", ")}`,
  notStopped: "Could not stop it",
  cancel: "Cancel",
  jobOutput: (command) => `Output of ${command}`,
  jobOutputLoading: "Reading…",
  jobOutputFailed: (why) => known(why, enProblems) ?? "Could not read the output",
  jobOver: "Ended",
  jobRunning: (job, machine, lasted) => `${job} on ${machine}, ${lasted}`,
  minutes: (n) => (n < 1 ? "under a minute" : `${n} min`),
  hours: (hours, minutes) => (minutes ? `${hours} h ${minutes} min` : `${hours} h`),
  landed: (how, machine, why) =>
    how === "waiting" && why && known(why, enProblems)
      ? known(why, enProblems)!
      : how === "sent"
      ? `Sent to ${machine}`
      : how === "uncertain"
        ? "Not sure it arrived"
        : how === "kept"
          ? "Queued until this turn ends"
          : "Arrives when it next uses a Fastctx tool",
  hostRetrying: (agent) => (agent ? `${agent} could not start; retrying` : "Could not start; retrying"),
  startRetrying: (failures) => `Could not start; retry ${failures}`,
  hostRetryWhy: (reason) => known(reason, enProblems) ?? reason,
  queuedTurn: (ahead) => (ahead ? `Queued, ${ahead} ahead` : "Queued, next up"),
  queuedTurnWhy: "This agent login runs as many turns at once as it may; the owner's go first, then the assisted accounts' in turn",
  queuedCalleeWhy: "As many colleagues are at work as the settings allow; it goes once one of them is done",
  queuedMemory: (ahead) => (ahead ? `Waiting for memory, ${ahead} ahead` : "Waiting for memory"),
  queuedMemoryWhy: "This machine has less memory available than it keeps free for its agents; it starts when a turn ends or memory frees up",
  jobEnded: (_job, machine) => `Background command on ${machine} ended`,
  movedTo: (town) => `Moved to project ${town}`,
  movedOut: "Removed from project",
  focusChanged: (items) => `Machines and folders: ${items}`,
  focusCleared: "Machines and folders: none",
  briefHanded: "Project brief",
  deskFree: (who) => `${who}'s turn ended; the screen is free`,
  deskTaken: (who) => `${who} is using the screen; you'll be told when it's free`,
  deskOutside: "Computer Use is held by a session outside Fastctx",
  endUndelivered: (machine) => `The background command on ${machine} cannot report back`,
  stopUndelivered: (machine) => `The stop did not reach ${machine}`,
  undelivered: "Something could not be delivered",
  goneFromNetwork: (machine) => `${machine} is no longer in this account's network`,
  networksLeft: "Every network it belongs to was left",
  ended: (how) =>
    endedIn(how, {
      exited: (code) => `exit ${code}`,
      signal: (signal) => `ended by signal ${signal}`,
      stopped: "stopped",
      finished: "finished",
      interrupted: "interrupted",
      failed: "failed",
      couldNotRun: "could not run",
      other: "ended",
      turn: (how, reason) => `turn ${how}${reason ? `: ${reason}` : ""}`,
      inTurn: "in its turn",
    }),
};

interface EndedWords {
  exited(code: string): string;
  signal(signal: string): string;
  stopped: string;
  finished: string;
  /** Interrupted, failed or not run: why rests under the pointer. */
  interrupted: string;
  failed: string;
  couldNotRun: string;
  /** A way of ending this page does not know. */
  other: string;
  turn(how: string, reason: string | null): string;
  inTurn: string;
}

/** Reads the World's wording of how something ended, and says it again;
 *  a trailing duration (`, 14m`) is kept as it is. */
function endedIn(how: string, say: EndedWords): string {
  const timed = /^(.*), (\d+[smhd](?:\d+[mh])?)$/.exec(how);
  const what = timed ? timed[1] : how;
  const took = timed ? `　${timed[2]}` : "";
  let said: string;
  let match: RegExpExecArray | null;
  if ((match = /^exited (\S+)$/.exec(what))) said = say.exited(match[1]);
  else if ((match = /^ended by signal (\d+)$/.exec(what))) said = say.signal(match[1]);
  else if (what === "stopped") said = say.stopped;
  else if (what === "finished") said = say.finished;
  else if (/^interrupted(: |$)/.test(what)) said = say.interrupted;
  else if (/^failed(: |$)/.test(what)) said = say.failed;
  else if (/^could not run(: |$)/.test(what)) said = say.couldNotRun;
  else if (what === "in its turn") said = say.inTurn;
  else if ((match = /^turn (\w+)(?:: (.*))?$/.exec(what))) said = say.turn(match[1], match[2] ?? null);
  else said = say.other;
  return said + took;
}

/** A span as the hosts write it after "Thought for": 4s, 1m 4s, 1h 2m;
 *  never under a second. */
function clock(ms: number): string {
  const seconds = Math.max(1, Math.round(ms / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return seconds % 60 ? `${minutes}m ${seconds % 60}s` : `${minutes}m`;
  return minutes % 60 ? `${Math.floor(minutes / 60)}h ${minutes % 60}m` : `${Math.floor(minutes / 60)}h`;
}

/** A time of day as a sentinel will wake at it: the day too where it is
 *  not today. */
function wakeTime(at: number, now: number, locale: string, tomorrow: string): string {
  const day = new Date(at);
  const time = day.toLocaleTimeString(locale, { hour: "2-digit", minute: "2-digit", hour12: false });
  const start = new Date(now);
  start.setHours(0, 0, 0, 0);
  const days = Math.floor((at - start.getTime()) / 86_400_000);
  if (days === 0) return time;
  if (days === 1) return `${tomorrow} ${time}`;
  return `${day.toLocaleDateString(locale, { month: "short", day: "numeric" })} ${time}`;
}

/** Tokens as the hosts count them in a line: 640 tokens, 1.2k tokens. */
function tokensSaid(n: number): string {
  if (n === 1) return "1 token";
  if (n < 1000) return `${n} tokens`;
  const short = (value: number, unit: string) => `${value >= 100 ? Math.round(value) : Number(value.toFixed(1))}${unit} tokens`;
  return n < 1_000_000 ? short(n / 1000, "k") : short(n / 1_000_000, "M");
}
