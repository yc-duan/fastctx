import type { Facet } from "./model";

export interface TeamWords {
  back: string;
  parent: string;
  find: string;
  filter: string;
  current: string;
  none: string;
  reset: string;
  states: Record<Facet, string>;
  goals: Record<"active" | "blocked" | "complete" | "paused", string>;
}

export const zhTeam: TeamWords = {
  back: "返回侧栏",
  parent: "发起对话",
  find: "搜索任务、模型或机器",
  filter: "按状态筛选",
  current: "定位当前派生代理",
  none: "没有匹配的结果",
  reset: "清除筛选",
  states: { all: "全部", waiting: "等你回复", working: "工作中", issue: "有异常", queued: "排队中", quiet: "空闲", offline: "离线" },
  goals: { active: "目标进行中", blocked: "目标受阻", complete: "目标已完成", paused: "目标暂停" },
};

export const enTeam: TeamWords = {
  back: "Back to sidebar",
  parent: "Requester",
  find: "Search tasks, models or machines",
  filter: "Filter by status",
  current: "Find current delegated agent",
  none: "No matches",
  reset: "Clear filters",
  states: { all: "All", waiting: "Waiting", working: "Working", issue: "Issues", queued: "Queued", quiet: "Idle", offline: "Offline" },
  goals: { active: "Active goal", blocked: "Goal blocked", complete: "Goal met", paused: "Goal paused" },
};
