import { link } from "../app/places";
import { residentAt } from "../app/store";
import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import { titleOf } from "../world/names";
import type { FileEntry, StorageView } from "../world/storage";
import { bytesSaid } from "../bytes";
import type { Context } from "./context";
import { fileIcon } from "./file-kind";
import { deviceMark, route as transfer } from "./diagram";
import { button, iconButton, type Words } from "./shared";

export const keyOf = (entry: FileEntry) => entry.file.original.id;
export const needsRelease = (entry: FileEntry) => entry.file.kept && !entry.file.uses.length;
export function machineOf(entry: FileEntry, view: StorageView) {
  return view.devices.find((d) => d.id === entry.file.computer);
}

export function details(ctx: Context, entry: FileEntry): string {
  const { t, view, options } = ctx;
  const { file } = entry;
  const device = machineOf(entry, view);
  const where = device?.name ?? file.name;
  const route = { local: t("就地保存", "Saved locally"), direct: t("直连传输", "Direct transfer"), relay: t("中枢转发", "Hub relay") }[
    file.received
  ];
  const kept = t("单独保留", "Keep separately");
  const lifetime = file.kept
    ? needsRelease(entry)
      ? t("没有关联对话，关闭后将删除原件", "No linked conversations. Turning this off deletes the original.")
      : t("删除关联对话后仍会保留原件", "The original stays even after you delete every linked conversation.")
    : t("原件随最后一段关联对话删除", "Deleting the last linked conversation also deletes the original.");
  const unique = new Map(file.uses.map((u) => [`${u.conversation.resident}@${u.conversation.machine}`, u.conversation]));
  const uses = [...unique.values()]
    .map((address) => {
      const r = residentAt(options.store.world.peek(), address);
      const label = r ? (titleOf(r) ?? address.resident) : address.resident;
      const text = `<span>${escape(label)}</span>${glyph("chevron", 13)}`;
      return r ? `<a href="${link({ kind: "talk", address })}">${text}</a>` : `<span>${escape(label)}</span>`;
    })
    .join("");
  return `<header>${iconButton("back", t("返回文件", "Back to files"), "back")}
      <span>${t("文件详情", "File details")}</span></header>
    <section class="stg-file-meta">
      <div class="stg-file-paper">
        <h2 dir="auto">${escape(file.file.name)}</h2>
        <span class="stg-secondary">${bytesSaid(file.file.size)}</span>
        <div class="stg-file-route">
          <button type="button" data-stg="open">
            <span data-preview>${fileIcon(file.file)}</span>
            <span>${t("打开", "Open")}${glyph("launch", 14)}</span>
          </button>
          ${transfer}
          <button type="button" data-stg="move" aria-haspopup="dialog" title="${escape(where)}" aria-label="${t(`从 ${escape(where)} 移动原件`, `Move original from ${escape(where)}`)}">
            ${deviceMark(device)}
            <span dir="auto">${escape(where)}</span>
            <small>${!device ? t("已不可用", "Unavailable") : !device.online ? t("离线，移动原件", "Offline, move original") : t("移动原件", "Move original")} ${glyph("chevron", 12)}</small>
          </button>
        </div>
        <div class="stg-transfer" role="status" hidden></div>
        <div class="stg-acts">${button("save", t("另存为", "Save as"), "save")}
          ${options.canStart() ? `<button type="button" class="sheet-go" data-stg="attach">${t("添加到对话", "Add to conversation")}</button>` : ""}
        </div>
      </div>
      <div class="stg-property"><div><small>${t("首次存入", "Originally saved")}</small><span>${new Date(file.created).toLocaleDateString(t("zh-CN", "en-US"))}　${route}</span></div></div>
      <button type="button" data-stg="keep" class="stg-property" role="switch" aria-checked="${file.kept}">
        <div><span>${kept}</span><small>${lifetime}</small></div>
        <span class="switch-track" aria-hidden="true"><span class="switch-knob"></span></span></button>
      ${uses ? `<details class="stg-uses"><summary>${t(`关联对话 ${unique.size}`, `Linked conversations ${unique.size}`)}</summary>${uses}</details>` : ""}
      ${button("delete", t("删除文件", "Delete file"), "trash", "danger-text")}
    </section>`;
}

export function confirmFiles(
  ctx: Context,
  files: FileEntry[],
  release: boolean,
  act: (update?: (status: string) => void) => Promise<void>
): void {
  const { t } = ctx;
  const count = files.length;
  const name = count === 1 ? `“${files[0]!.file.file.name}”` : t(`${count} 个文件`, `${count} files`);
  const n = files.reduce((total, e) => total + e.file.uses.length, 0);
  const size = bytesSaid(files.reduce((total, e) => total + e.file.file.size, 0));
  const dropped = files.filter(needsRelease).length;
  ctx.options.confirm.ask({
    title: release ? t("取消单独保留", "Stop keeping separately") : t("删除文件", "Delete files"),
    what: release
      ? t(
          `其中 ${dropped} 个文件已没有关联对话。取消保留后，它们的原件将被删除，无法撤销。`,
          `${dropped} files have no linked conversations. Their originals will be permanently deleted.`
        )
      : t(
          `将从 Fastctx 删除${name}（${size}）。${n ? `已有 ${n} 处引用将无法再打开原件。` : ""}对话文字和另存的文件不受影响。此操作无法撤销。`,
          `Permanently delete ${name} (${size}) from Fastctx? ${n ? `${n} links will stop opening the original. ` : ""}Messages and files saved elsewhere will stay.`
        ),
    go: release ? t("取消保留并删除", "Stop keeping and delete") : t("删除", "Delete"),
    act,
    ...(count > 1 ? { batch: act } : {}),
    done: () => {},
  });
}

/** Keep the cancel button mounted across progress ticks and pointer presses. */
export function byteProgress(status: HTMLElement, total: number, t: Words): (received: number) => void {
  status.hidden = false;
  status.innerHTML = `<span></span><progress value="0" max="100"></progress>${button("stop", t("取消", "Cancel"))}`;
  const label = status.querySelector("span")!;
  const bar = status.querySelector("progress")!;
  const update = (received: number) => {
    if (!status.isConnected) return;
    bar.value = total ? Math.min(100, (100 * received) / total) : 0;
    label.textContent = received ? `${bytesSaid(received)} / ${bytesSaid(total)}` : t("正连接存储电脑…", "Connecting…");
  };
  update(0);
  return update;
}
