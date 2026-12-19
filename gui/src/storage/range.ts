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
      ? t("适用于未单独设置的设备。", "Applies to devices without a custom range.")
      : changed.length === devices.length
        ? t(
            "此范围只影响本地保存，不影响对话列表。",
            "This only affects local copies. The chat list stays the same."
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
        <p data-for="on_demand" ${history.mode === "on_demand" ? "" : "hidden"}>${t("打开时再读取，常用对话可单独保留。", "Load chats when opened. Pin individual chats to keep them offline.")}</p>
        <p data-for="all" ${history.mode === "all" ? "" : "hidden"}>${t("保存全部可读历史，首次同步可能较慢。", "Keep all readable history. The first sync may take a while.")}</p>
      </section>${coverage ? '<p class="stg-reach" data-coverage aria-live="polite"></p>' : ""}<p class="stg-help">${t("范围外的副本可清理，对话本身会保留。", "Copies outside this range can be cleared. The chats are kept.")}</p>`,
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
