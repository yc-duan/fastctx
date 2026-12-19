import type { CopyHeld } from "../world/data";
import { bytesSaid } from "../bytes";
import type { Context } from "./context";
import { edit, value } from "./editor";
import { scale } from "../film/scale";
import { usesMemories } from "./shared";

export async function clearHistory(ctx: Context, only: CopyHeld[] | null, changed: () => void): Promise<void> {
  const { t, view, options } = ctx;
  const base = { do: "clear_copies" as const, hub: view.network, account: view.account };
  try {
    const count = await options.ask({ ...base, only, apply: false });
    if (!ctx.current()) return;
    if (count.data !== "cleared") throw new Error("the cache could not be counted");
    if (!count.scopes || !count.keys?.length) {
      ctx.report(t("当前没有可清理的历史缓存", "No history cache to clear"));
      changed();
      return;
    }
    const bytes = bytesSaid(count.bytes);
    const hub = options.store.world.peek()?.accounts.hubs.find((h) => h.hub === ctx.login.hub);
    const memory = usesMemories(hub, ctx.login.account);
    options.confirm.ask({
      title: t("清理本机历史缓存", "Clear cached history"),
      what: t(
        `仅清理这台设备上 ${count.scopes} 段对话的缓存，约 ${bytes}。对话、${memory ? "记忆" : "笔记"}、计划和原件都会保留。再次打开时需要来源电脑在线。`,
        `Remove about ${bytes} of cached history for ${count.scopes} conversations on this device. Conversations, ${memory ? "memories" : "notes"}, plans and files are kept. You’ll need the source online to reload these pages.`
      ),
      go: t("清理缓存", "Clear cache"),
      gentle: true,
      act: async () => {
        if (!ctx.current()) throw new Error("the account changed");
        const result = await options.ask({ ...base, apply: true, only: count.keys! });
        if (result.data !== "cleared") throw new Error("the cache release was not confirmed");
        if (result.failed) throw new Error(result.failed);
        ctx.report(
          result.scopes === count.scopes
            ? t("已清理本机历史缓存", "History cache cleared")
            : t(`已清理 ${result.scopes} 段，其余仍在使用`, `Cleared ${result.scopes}. The rest are in use.`)
        );
      },
      done: changed,
    });
  } catch (error) {
    ctx.error(error);
  }
}

export function cacheLimits(ctx: Context) {
  const { t, view } = ctx;
  const days = view.policy.cache_days;
  const mib = view.policy.cache_mib;
  const dayOptions = [7, 30, 90, ...(days ? [days] : [])];
  const sizeOptions = [1024, 4096, 10240, ...(mib ? [mib] : [])];
  const sheet = edit(ctx, {
    title: t("历史缓存上限", "History cache limits"),
    text: t(
      "只清理同步范围外的缓存。单独保留的对话和长期保存电脑不受影响。",
      "Only copies outside the sync range are cleared. Pinned chats and the dedicated history computer are exempt."
    ),
    fields:
      scale(
        "age",
        t("对话没有新活动超过", "Inactive for"),
        [
          ...[...new Set(dayOptions)].sort((a, b) => a - b).map((n): [string, string] => [String(n), t(`${n} 天`, `${n} days`)]),
          ["", t("不限", "No limit")],
        ],
        days ? String(days) : ""
      ) +
      scale(
        "size",
        t("每台设备最多缓存", "Maximum per device"),
        [
          ...[...new Set(sizeOptions)].sort((a, b) => a - b).map((n): [string, string] => [String(n), bytesSaid(n * 1048576)]),
          ["", t("不限", "No limit")],
        ],
        mib ? String(mib) : ""
      ) +
      `<p class="stg-help">${t("达到任一上限，先清理闲置最久的缓存。", "At either limit, clear the least recently active caches first.")}</p>`,
    apply: () =>
      ctx.change((policy) => {
        policy.cache_days = Number(value(sheet, "age")) || null;
        policy.cache_mib = Number(value(sheet, "size")) || null;
      }),
  });
  return sheet;
}
