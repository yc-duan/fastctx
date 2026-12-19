import type { Overview } from "../world/memories";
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
        ? t("开始迁移后无法切回经典笔记。迁移可暂停，原件可导出。", "Once migration starts you cannot switch back. You can pause and export the originals.")
        : t("启用后无法切回经典笔记。可以随时关闭记忆。", "Once enabled, memory permanently replaces classic notes. You can turn memory off at any time.")}</strong>` : ""}
    ${runnerFields(t)}
    <label class="mem-limit"><span>${t("每天最多整理", "Daily limit")}</span>
      <span><input type="number" inputmode="numeric" name="daily" min="1" max="2000" required value="${view.settings?.daily ?? 120}">
      ${t("轮", "turns")} (UTC)</span></label>
    <div class="mem-disclosure">
      ${migrating ? `<p>${t(`将把可读的 ${view.intake!.notes} 篇笔记和已有计划交给所选 Codex 整理。迁移完成后，才开始整理新对话。`,
        `Codex will process ${view.intake!.notes} accessible notes and existing plans. Processing new conversations starts after migration finishes.`)}</p>` : ""}
      <p>${t("消息、工作汇报、回答和计划会通过 Codex 发给模型服务商，使用所选登录的额度。每轮可能有多次请求。",
        "Codex sends messages, progress reports, answers and plans to the model provider. A turn may use this login’s allowance for several requests.")}</p>
      <p>${t("只整理你的私人工作台对话。工具调用、内部推理和附件原件不参与。",
        "Only your private workbench conversations are included. Tool calls, internal reasoning and attachments are excluded.")}</p>

    </div>`, action, async () => {
    const runner = selection();
    const daily = Number(sheet.body.querySelector<HTMLInputElement>("[name=daily]")!.value);
    if (!Number.isInteger(daily) || daily < 1 || daily > 2000) throw new Error(t("每日上限为 1 到 2000 轮。", "Choose a limit from 1 to 2000 turns."));
    await ctx.save(migrating ? { action: "migrate", runner, daily } : { action: "configure", expected: view.version, runner, daily });
  });
  const selection = selectRunner(ctx, sheet, view.settings?.runner);
  return sheet;
}
