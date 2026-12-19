// What the activity page says of itself (`gui-activity-page`); the words of
// the files it lists are the files' own (`files/words.ts`).

export type Span = "day" | "week" | "month" | "quarter";
/** What the files stand under: the conversation that changed them, or the
 *  machine holding them. */
export type Grouping = "talk" | "machine";

export interface ActivityWords {
  title: string;
  spans: Record<Span, string>;
  spanLabel: string;
  groupings: Record<Grouping, string>;
  shortGroups?: Record<Grouping, string>;
  groupingLabel: string;
  /** Nothing was changed in the span shown. */
  quiet: string;
  noData: string;
  reading: string;
  loaded(n: number): string;
  earlier: string;
  offline(n: number): string;
  failed(n: number): string;
  loading(n: number): string;
  limited(n: number): string;
  old: string;
  copy: string;
  retry: string;
  bringFailed: string;
  /** Groups not listed until asked for. */
  moreGroups(n: number): string;
  /** A machine's name leads to its folders. */
  folders: string;
  openFile: string;
  allChanges: string;

  /** A Codex session the user opened on their own on this computer, made a
   *  conversation of Fastctx's (`world-layers.md`, 接进来); and why. */
  bringIn: string;
  bringInWhy: string;
}

export const zhActivity: ActivityWords = {
  title: "活动",
  spans: { day: "今天", week: "7 天", month: "30 天", quarter: "90 天" },
  spanLabel: "时间范围",
  groupings: { talk: "按对话", machine: "按电脑" },
  groupingLabel: "分组方式",
  quiet: "此时段没有文件改动",
  noData: "已读取的记录里没有文件改动",
  reading: "正在读取文件改动",
  loaded: (n) => `已读 ${n} 个文件的改动`,
  earlier: "查看更早的改动",
  offline: (n) => `${n} 台离线`,
  failed: (n) => `${n} 台未能读取`,
  loading: (n) => `正在读取 ${n} 台电脑`,
  limited: (n) => `${n} 台记录不完整`,
  old: "只有旧版记录或历史副本。电脑在线且更新后可读取完整改动。",
  copy: "电脑离线，可尝试读取已有的历史副本。",
  retry: "重新读取",
  bringFailed: "未能接入对话",
  moreGroups: (n) => `还有 ${n} 组`,
  folders: "查看这台电脑的目录",
  openFile: "打开文件",
  allChanges: "全部改动",

  bringIn: "接进来",
  bringInWhy: "把这个 Codex 会话接成这里的对话，历史保留",
};

export const enActivity: ActivityWords = {
  title: "Activity",
  spans: { day: "Today", week: "7 days", month: "30 days", quarter: "90 days" },
  spanLabel: "Span",
  groupings: { talk: "By conversation", machine: "By computer" },
  shortGroups: { talk: "By chat", machine: "By device" },
  groupingLabel: "Grouped by",
  quiet: "No files changed in this period",
  noData: "No file changes in the records loaded so far",
  reading: "Loading file changes",
  loaded: (n) => n === 1 ? "1 file loaded" : `${n} files loaded`,
  earlier: "Load earlier changes",
  offline: (n) => `${n} offline`,
  failed: (n) => `${n} unavailable`,
  loading: (n) => `Reading ${n} more`,
  limited: (n) => `${n} incomplete`,
  old: "Only an older version or a historical copy is available. Reconnect and update this computer for the full history.",
  copy: "Offline. Retry to look for a historical copy.",
  retry: "Retry",
  bringFailed: "Could not bring in the conversation",
  moreGroups: (n) => `${n} more`,
  folders: "This computer's folders",
  openFile: "Open the file",
  allChanges: "All its changes",

  bringIn: "Bring in",
  bringInWhy: "Make this Codex session a conversation here, its history kept",
};
