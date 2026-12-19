import type { Sheet } from "../app/confirm";
import type { Device, History, StoragePolicy } from "../world/storage";
import { escape } from "../conversation/prose";
import { historyMark } from "./diagram";
import { summary, type Coverage } from "./history-range";
import type { Context } from "./context";
import { edit, value } from "./editor";
import { scale } from "../film/scale";
import { archive } from "./location";
import { historyFor, shortHistory, type Words } from "./shared";

function rangeChoices(history: History, t: Words): string {
  const options: [History, string][] = [
    [{ mode: "on_demand" }, t("按需读取", "On demand")],
    [{ mode: "recent", days: history.mode === "recent" ? history.days : 7 }, t("近期", "Recent")],
    [{ mode: "all" }, t("全部", "All")],
  ];
  return `<fieldset class="stg-field" aria-label="${t("对话历史", "Conversation history")}"><div class="stg-range-options">${options
    .map(
      ([item, text]) =>
        `<label><input type="radio" name="mode" value="${item.mode}" ${item.mode === history.mode ? "checked" : ""}><span>${historyMark(item)}${escape(text)}</span></label>`
    )
    .join("")}</div></fieldset>`;
}

export function selectHistory(ctx: Context, devices: Device[], done?: () => void, coverage?: Coverage): Sheet {
  const { view, t } = ctx;
  const changed = devices.filter((d) => d.id !== view.policy.archive);
  const first = changed[0];
  const defaults = devices.length === 0;
  const history = first ? historyFor(view.policy, first.id) : view.policy.history;
  const title = defaults
    ? t("默认历史范围", "Default history range")
    : devices.length === 1
      ? t(`${devices[0]!.name} 的对话历史`, `History on ${devices[0]!.name}`)
      : t(`设置 ${devices.length} 台设备`, `Set history on ${devices.length} devices`);
  const editPolicy = async (change: (p: StoragePolicy) => void) => {
    await ctx.change(change);
    done?.();
  };
  if (!defaults && !first) return archive(ctx);
  const setting = (): History => {
    const mode = value(sheet, "mode");
    return mode === "recent"
      ? { mode, days: Number(value(sheet, "days")) as 3 | 7 | 30 | 90 }
      : { mode: mode === "all" ? "all" : "on_demand" };
  };
  const sheet = edit(ctx, {
    title,
    text: defaults
      ? t("未单独设置的设备也会跟随这个选择。", "Devices with no individual setting will also follow this choice.")
      : changed.length === devices.length
        ? t(
            "所有设备都能查看对话列表。选择要自动保存在本地的内容。",
            "Every device sees the conversation list. Choose which histories to keep locally."
          )
        : t(
            "长期保存电脑始终接收全部历史，其余设备按新设置执行。",
            "The dedicated history computer always keeps everything. This choice applies to the other devices."
          ),
    style: "stg-range-editor",
    fields:
      rangeChoices(history, t) +
      `<section class="stg-mode-info">
        <div data-for="recent" ${history.mode === "recent" ? "" : "hidden"}>${scale(
          "days",
          t("最近活跃", "Active in the last"),
          [3, 7, 30, 90].map((n) => [String(n), t(`${n} 天`, `${n} days`)]),
          String(history.mode === "recent" ? history.days : 7)
        )}</div>
        <p data-for="on_demand" ${history.mode === "on_demand" ? "" : "hidden"}>${t("打开对话时读取所需内容，减少空间和流量占用。可单独保留常用对话。", "Load pages as you open them to save space and data. Keep individual conversations for offline reading.")}</p>
        <p data-for="all" ${history.mode === "all" ? "" : "hidden"}>${t("自动保存所有可读对话的历史。第一次同步可能需要一些时间。", "Keep all readable history locally. The first sync may take some time.")}</p>
      </section>${coverage ? '<p class="stg-reach" data-coverage aria-live="polite"></p>' : ""}<p class="stg-help">${t("调整范围不会删除对话。范围外的副本可作为缓存清理。", "Changing this setting deletes no conversations. Other local copies become eligible for cleanup.")}</p>`,
    apply: () =>
      editPolicy((p) => {
        const choice = setting();
        if (defaults) p.history = choice;
        else for (const d of changed) p.devices[d.id] = choice;
      }),
    ...(!defaults
      ? {
          reset: {
            label: t(`使用默认设置（${shortHistory(view.policy.history, t)}）`, `Use default (${shortHistory(view.policy.history, t)})`),
            run: () =>
              editPolicy((p) => {
                for (const d of changed) delete p.devices[d.id];
              }),
          },
        }
      : {}),
  });
  const reflect = () => {
    const choice = setting();
    sheet.body.querySelectorAll<HTMLElement>("[data-for]").forEach((el) => (el.hidden = el.dataset.for !== choice.mode));
    if (choice.mode === "recent") {
      const target = sheet.body.querySelector<SVGElement>('.stg-range-options input[value="recent"] + span svg')!;
      target.outerHTML = historyMark(choice);
    }
    if (coverage) sheet.body.querySelector("[data-coverage]")!.textContent = summary(choice, coverage, t);
  };
  sheet.body.addEventListener("change", reflect);
  reflect();
  return sheet;
}
