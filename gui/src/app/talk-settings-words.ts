// The words of the conversations' settings (`./talk-settings`).

import type { Host, SettingsTab } from "./talk-settings";

export interface TalkSettingsWords {
  title: string;
  tabs: Record<SettingsTab, string>;
  short: Partial<Record<SettingsTab, string>>;
  narrowTitle: string;
  /** The agents, as the models tab's cards name them. */
  agents: Record<Host, string>;
}

export const zhTalkSettings: TalkSettingsWords = {
  title: "对话设置",
  narrowTitle: "对话设置",
  short: { collab: "协作" },
  tabs: { skills: "技能", mcp: "MCP", models: "模型", tasks: "目标与计划", collab: "模型协作" },
  agents: { claude: "Claude Code", codex: "Codex", antigravity: "Antigravity" },
};

export const enTalkSettings: TalkSettingsWords = {
  title: "Conversation settings",
  narrowTitle: "Settings",
  short: { collab: "Collab" },
  tabs: { skills: "Skills", mcp: "MCP", models: "Models", tasks: "Goals & plans", collab: "Collaboration" },
  agents: { claude: "Claude Code", codex: "Codex", antigravity: "Antigravity" },
};
