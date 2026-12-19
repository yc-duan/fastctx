import type { Overview } from "../world/memories";
import { glyph } from "../conversation/glyphs";
import { form } from "./editor";
import type { Account } from "./shared";
import { runnerFields, selectRunner } from "./runner";

export function setup(ctx: Account, view: Overview) {
  const { t } = ctx;
  const migrating = !!view.intake?.notes;
  const before = !view.settings && view.intake?.used_classic;
  const heading = migrating ? t("迁移到记忆", "Migrate to memory") : t("设置记忆智能体", "Memory agent");
  const action = migrating ? t("开始迁移", "Start migration") : view.settings?.on ? t("保存", "Save") :
    view.settings?.import ? t("继续迁移", "Resume migration") : t("开启记忆", "Enable memory");
  const sheet = form(ctx, heading, `
      ${before ? `<strong class="mem-permanent">${migrating
        ? t("开始后无法切回经典笔记。迁移可暂停，原件可导出。", "Once migration starts you cannot switch back. You can pause and export the originals.")
        : t("启用后无法切回经典笔记。可以随时关闭记忆。", "Once enabled, memory permanently replaces classic notes. You can turn memory off at any time.")}</strong>` : ""}
    ${runnerFields(t)}
    <div class="mem-disclosure">
      ${migrating ? `<p>${t(`先整理 ${view.intake!.notes} 篇经典笔记，保留原件。`,
        `The agent reviews ${view.intake!.notes} classic notes first. Originals are kept.`)}</p>` : ""}
      <p>${t("整理器可查阅你的私人工作台对话、经典笔记和当前计划。选取的文字会发给模型服务商，使用所选登录的额度。",
        "The organizer can look up private chats, classic notes and current plans. Selected text goes to the model provider using this login’s allowance.")}</p>
      <details class="mem-path">
        <summary>${t("查阅范围", "What can it read?")}${glyph("chevron", 16)}</summary>
        <p>${t("包括以前的对话、进度汇报和回答。计划仅供临时查阅。协助对话、工具输出、内部推理和附件原件不参与。",
          "Includes earlier chats, progress updates and replies. Plans are live references only. Assisted chats, tool output, internal reasoning and attachments are excluded.")}</p>
      </details>
    </div>`, action, async () => {
    const runner = selection();
    await ctx.save(migrating ? { action: "migrate", runner } : { action: "configure", expected: view.version, runner });
  });
  const selection = selectRunner(ctx, sheet, view.settings?.runner);
  return sheet;
}
