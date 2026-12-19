import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { conversation, machine, pages, picture, thread } from "../film/picture";
import type { Device, History } from "../world/storage";
import { chosenComputer, deviceIcon, shortHistory, usesMemories, type Words } from "./shared";
import type { Context } from "./context";

export const next = glyph("chevron", 14);

/** A row of pages, from the oldest at the left to the latest at the right. */
function shelf(pages: number): string {
  return picture("stg-shelf", 172, 64, (r) => {
    for (let i = 0; i < 5; i++) {
      const x = 4 + 34 * i;
      const held = i >= 5 - pages;
      r.block(x, 8, 27, 47, held ? "clay" : "raised", 4);
      if (held) {
        r.line([x + 6, 23], [x + 21, 23], 3.4, "clay");
        r.line([x + 6, 33], [x + 17, 33], 3, "clay");
      }
    }
    if (!pages) r.frame(137, 5, 33, 53, 10, 2.8, "graphite");
  });
}
const scopes = [0, 1, 2, 3, 4, 5].map(shelf);
export const historyMark = (range: History) =>
  scopes[range.mode === "all" ? 5 : range.mode === "recent" ? { 3: 1, 7: 2, 30: 3, 90: 4 }[range.days] : 0]!;
export const deviceMark = (device?: Device) => machine(device ? deviceIcon(device) : "desktop");

export function deviceStatus(device: Device, t: Words): string {
  return !device.online ? t("离线", "Offline") : device.here ? t("本机", "Here") : t("在线", "Online");
}

const fork = picture(
  "stg-fork",
  92,
  112,
  (r) => {
    r.line([0, 56], [38, 56], 2.8, "graphite");
    r.line([38, 0], [38, 112], 2.6, "graphite");
    for (const y of [1.5, 110.5]) r.line([38, y], [92, y], 2.8, "graphite");
    r.blot([38, 56], 5.4, "clay");
  },
  true
);

export const route = picture(
  "stg-route",
  90,
  28,
  (r) => {
    r.dashes(
      [
        [0, 14],
        [74, 14],
      ],
      12,
      2.9,
      "graphite"
    );
    r.pen(
      [
        [74, 6],
        [86, 14],
        [74, 22],
      ],
      3.4,
      "graphite"
    );
    r.layer("fm-traveller", () => r.blot([4, 14], 5.5, "clay"));
  },
  true
);

function label(value: string, under = ""): string {
  return `<span class="stg-caption"><span dir="auto" title="${escape(value)}">${escape(value)}</span>${under ? `<small>${escape(under)}</small>` : ""}</span>`;
}

export function filePaths(ctx: Context): string {
  const { t, view } = ctx;
  const { policy } = view;
  const storage = chosenComputer(view);
  const together = policy.files === "designated";
  const computer = t("电脑发送", "Computer");
  const phone = t("手机发送", "Phone");
  const target = storage?.name ?? (policy.computer ? t("重新选择", "Reassign") : t("自动选择", "Automatic"));
  const how = !storage
    ? t("没有可用电脑", "No available computer")
    : !storage.online
      ? t("离线", "Offline")
      : policy.computer
        ? ""
        : t("自动选择", "Automatic");
  const source = (mobile: boolean) => `<span class="stg-source">${machine(mobile ? "phone" : "laptop")}${mobile ? phone : computer}</span>`;
  return `<button type="button" data-stg="destination" title="${t("设置文件存放位置", "Choose where to store files")}" class="stg-paths film-path${together ? " stg-together" : ""}" aria-haspopup="dialog">
    ${source(false)}
    ${together ? fork : route}
    ${together ? "" : `<span class="stg-place">${label(t("留在发送电脑", "Keep locally"))}${next}</span>`}
    ${source(true)}
    ${together ? "" : route}
    <span class="stg-place stg-receiver" ${storage ? `data-points="${escape(storage.id)}"` : ""}>
      ${deviceMark(storage)}${label(target, how)}${next}
    </span>
  </button>`;
}

export function historyPaths(ctx: Context): string {
  const { t, view } = ctx;
  const saved = view.devices.find((d) => d.id === view.policy.archive);
  const archive = saved?.name ?? (view.policy.archive ? t("重新选择", "Reassign") : t("未指定", "Not set"));
  return `<div class="stg-paths stg-branches">
    <button type="button" class="stg-chats" data-stg="history" title="${t("查看对话历史", "View conversation history")}" aria-label="${t("查看对话历史", "View conversation history")}">${conversation}</button>${fork}
    <button type="button" class="stg-place" data-stg="defaults" aria-haspopup="dialog">
      <small>${t("默认范围", "Default")}</small>${label(shortHistory(view.policy.history, t))}${next}
    </button>
    <button type="button" class="stg-place" data-stg="archive" aria-haspopup="dialog" ${saved ? `data-points="${escape(saved.id)}"` : ""}>
      <small>${t("长期保存", "Keep all")}</small>${label(archive, saved && !saved.online ? t("离线", "Offline") : "")}${next}
    </button>
  </div>`;
}

export function overviewMap(ctx: Context): string {
  const { t } = ctx;
  const hub = ctx.options.store.world.peek()?.accounts.hubs.find((h) => h.hub === ctx.login.hub);
  const memory = usesMemories(hub, ctx.login.account);
  return `<section class="stg-map-group">
      <h2>${t("文件原件", "Original files")} <small>${t("每份只存一处", "One location per file")}</small></h2>
      ${filePaths(ctx)}
    </section>
    <section class="stg-map-group">
      <h2>${t("对话历史", "Conversation history")}</h2>
      ${historyPaths(ctx)}
    </section>
    <section class="stg-map-group">
      <h2>${t("随身资料", "Essentials")}</h2>
      <a class="stg-essentials film-path" href="#/sync">
        ${pages}<span>${memory ? t("记忆、计划与技能", "Memories, plans & skills") : t("笔记、计划与技能", "Notes, plans & skills")}</span>
        ${thread}<span class="stg-place">${t("自动同步", "Auto-sync")}${next}</span>
      </a>
    </section>`;
}
