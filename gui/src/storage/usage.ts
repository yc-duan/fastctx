import { bytesSaid } from "../bytes";
import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import { machine } from "../film/picture";
import { scale } from "../film/scale";
import { bar } from "../pen/bar";
import { OUTPUT_DAYS, type Space } from "../world/data";
import { deviceMark } from "./diagram";
import type { Context } from "./context";
import { period } from "./retention";
import type { Words } from "./shared";

interface Amount {
  name: string;
  bytes: number;
  action?: string;
  verb?: string;
  disabled?: boolean;
}

/** A bar and its verb are a single target. Only the measured inventory
 * supplies bytes. A library's size never stands for the reclaimable part. */
function meter(item: Amount, total: number): string {
  const { name, bytes, action, verb } = item;
  const share = total ? Math.min(1, bytes / total) : 0;
  const amount = bytesSaid(bytes);
  const percent = share > 0 && share < 0.001 ? "< 0.1%" : `${Math.round(share * 1000) / 10}%`;
  const content = `<span>${name}</span>
    ${bar({ seed: name, parts: [{ share, fill: "var(--stg-level, var(--pen-graphite))" }], thick: 7 })}
    <span class="stg-quantity">${amount}</span>
    <span class="stg-verb">${verb ? verb + glyph("chevron", 13) : ""}</span>`;
  const props = `class="stg-disk-row" title="${escape(name)}　${amount} (${percent})"`;
  return action
    ? `<button type="button" ${props} data-stg="${action}" ${item.disabled ? "disabled" : ""}>${content}</button>`
    : `<div ${props}>${content}</div>`;
}

function thresholds(space: Space, t: Words): string {
  const days = (n: number): [string, string] => [String(n), period(n, t)];
  return `<section class="stg-life">
    <h2>${t("本机保留期限", "Keep on this device")}</h2>
    ${scale("output", t("完整命令输出", "Full command output"), OUTPUT_DAYS.map(days), String(space.output_days))}
    ${
      space.local?.guest_days != null
        ? scale(
            "guest",
            t("跨机任务临时文件", "Remote working files"),
            [...OUTPUT_DAYS.map(days), ["0", t("不限", "Never")]],
            String(space.local.guest_days)
          )
        : ""
    }
    <p class="stg-help">${t("到期只清理对应的文件，对话文字仍然保留。", "Only the files expire. Conversation text stays.")}</p>
  </section>`;
}

export function usage(space: Space, t: Words, ctx: Context | null, desktop: boolean): string {
  const { local, kinds: k, root_bytes } = space;
  const policy = ctx?.view.supported ? ctx.view.policy : null;
  const total = root_bytes + k.host_records;
  const records = !!(local && space.conversations.length);
  const here = ctx?.view.devices.find((d) => d.here);
  const name = here?.name ?? space.machine;
  const originals = local?.originals ?? 0;
  const library = local?.library ?? 0;
  const scratch = local?.scratch ?? 0;
  const expiring = desktop && !!local;
  const rows: Amount[] = [
    { name: t("文件原件", "Originals"), bytes: originals, ...(policy && here ? { action: "originals", verb: t("查看", "View") } : {}) },
    { name: t("资料与历史库", "Data and history"), bytes: library, ...(policy ? { action: "copies", verb: t("查缓存", "Cache") } : {}) },
    {
      name: t("智能体记录", "Agent records"),
      bytes: k.host_records,
      ...(records ? { action: "recordings", verb: t("明细", "Details") } : {}),
    },
    {
      name: t("对话目录", "Conversations"),
      bytes: k.conversations - originals - library,
      ...(records ? { action: "recordings", verb: t("明细", "Details") } : {}),
    },
    {
      name: t("命令输出", "Command output"),
      bytes: k.command_output - scratch,
      ...(records ? { action: "recordings", verb: t("明细", "Details") } : {}),
    },
    {
      name: t("临时文件", "Working files"),
      bytes: scratch,
      ...(expiring ? { action: "scratch", verb: t("选择", "Select"), disabled: !local.rooms.length } : {}),
    },
    { name: t("浏览缓存", "Viewer cache"), bytes: k.cache, action: "cache", verb: t("清理", "Clear"), disabled: !k.cache },
    { name: t("程序", "Software"), bytes: k.program },
    { name: t("其他", "Other"), bytes: k.other },
  ];
  const visible = rows
    .filter((item) => item.bytes > 0 || item.action === "cache" || item.action === "scratch")
    .sort((a, b) => b.bytes - a.bytes);
  const selected = visible.some((item) => item.action === "copies");
  const sizes = policy
    ? [policy.cache_days ? period(policy.cache_days, t) : "", policy.cache_mib ? bytesSaid(policy.cache_mib * 1048576) : ""]
        .filter(Boolean)
        .join(" / ")
    : "";
  const manage = (key: string, what: string, description: string) => `<button type="button" class="stg-manage" data-stg="${key}">
    <span>${what}</span><span>${description}</span>${glyph("chevron", 14)}</button>`;
  return `<section class="stg-volume">
    <div class="stg-device-top">
      ${here ? deviceMark(here) : machine(desktop ? "desktop" : "phone")}
      <div><span class="stg-secondary">${t(`Fastctx 在 ${escape(name)} 上的占用`, `Fastctx usage on ${escape(name)}`)}</span>
        <div class="stg-used">${bytesSaid(total)}</div>
      </div>
      ${local?.available == null ? "" : `<small>${t("磁盘可用", "Free on disk")}<span>${bytesSaid(local.available)}</span></small>`}
    </div>
    <div class="stg-measures">${visible.map((item) => meter(item, total)).join("")}</div>
    ${records && !visible.some((i) => i.action === "recordings") ? manage("recordings", t("对话占用明细", "Conversation sizes"), String(space.conversations.length)) : ""}
    ${policy && !selected ? manage("copies", t("历史缓存", "Cached history"), t("查看可清理项", "Review")) : ""}
    ${k.host_records > 0 ? `<p class="stg-help">${t("含智能体在 Fastctx 目录外保存的记录。资料库占用中只有部分历史缓存可以清理。", "Includes agent records outside Fastctx. Only some cached history in the library may be cleared.")}</p>` : ""}
    ${local ? "" : `<p class="stg-help">${t("更新本机服务后可查看详细分类和临时文件。", "Update the local service for a full breakdown and working files.")}</p>`}
  </section>
  <div class="stg-device-actions">
    ${expiring ? thresholds(space, t) : ""}
    ${
      policy
        ? `<section><h2>${t("账号设置", "Account settings")}</h2>
      ${manage("limits", t("历史缓存上限", "History cache limits"), sizes || t("不限", "No limit"))}
      ${manage("retention", t("闲置对话自动删除", "Automatic deletion"), t("按电脑设置", "Per computer"))}
      <p class="stg-help">${t("清理缓存只影响本机。自动删除对话会同时移除所有设备上的记录。", "Clearing the cache affects this device. Automatic deletion removes the conversation everywhere.")}</p>
    </section>`
        : ""
    }
  </div>`;
}
