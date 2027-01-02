// The extension and the local node are updated separately. The editor
// owns Marketplace installs; Fastctx owns only the node and its service.
import { invoke } from "@tauri-apps/api/core";
import { t } from "../labels";
import { escape } from "../conversation/prose";
import { available, showHighlights } from "../whats-new";
import type { Renewing } from "./renewal";
import { compareVersions } from "../world/updates";

interface Status {
  node: string;
  version: string;
  extension: string;
}

export const extensionPage = () => invoke<void>("extension_update");

export function editorRuntime(element: HTMLElement, renewal: Renewing) {
  element.hidden = false;
  let revision = 0;
  let doing = false;
  const draw = async () => {
    const reading = ++revision;
    const status = await invoke<Status>("workbench_status");
    if (reading !== revision) return;
    const upgrade = compareVersions(status.version, status.node) > 0;
    const news = available(status.version)
      ? `<button type="button" class="text-button" data-highlights>${t("本版本新功能", "What’s new")}</button>`
      : "";
    element.innerHTML = `<dt>VS Code</dt>
      <dd><span class="sd-version">${t("扩展", "Extension")} ${escape(status.extension)}</span>${news}</dd>
      <dd class="sd-act"><button class="text-button quiet-button" type="button" data-market>${t("管理扩展", "Manage")}</button></dd>
      <dt>${t("本机内核", "Local kernel")}</dt>
      <dd><span class="sd-version">${escape(status.node)}</span>
      <p class="settings-said" role="status">${upgrade ? t("可使用扩展随附的新版。", "A newer version is included.") : ""}</p></dd>
      <dd class="sd-act"><button class="text-button quiet-button" type="button" data-local>
      ${upgrade ? t("更新内核", "Update kernel") : t("更新设置", "Updates")}</button></dd>`;
    const act = element.querySelector<HTMLButtonElement>("[data-local]")!;
    const say = (why: unknown) => { element.querySelector(".settings-said")!.textContent = String(why); };
    element.querySelector("[data-market]")!.addEventListener("click", () => void extensionPage().catch(say));
    element.querySelector("[data-highlights]")?.addEventListener("click", () => showHighlights(status.version, false));
    act.addEventListener("click", () => {
      if (!upgrade) {
        window.dispatchEvent(new Event("fastctx-update-settings"));
        return;
      }
      if (doing) return;
      doing = act.disabled = true;
      void renewal.renew().then(
        () => say(t("已提交更新，将在空闲时接手。", "Update accepted. The new kernel will take over when idle.")), say,
      ).finally(() => { doing = act.disabled = false; });
    });
  };
  const follow = () => void draw().catch((error) => { element.textContent = String(error); });
  follow();
  window.addEventListener("fastctx-node", follow);
  return () => {
    ++revision;
    window.removeEventListener("fastctx-node", follow);
  };
}

export function editorMode(kept: boolean): string {
  if (kept) return t("后台运行", "Background service");
  if (document.documentElement.dataset.editorLife === "window") return t("随编辑器运行", "With the editor");
  return t("复用本机节点", "Existing local node");
}

export function afterClose(kept: boolean): string {
  if (kept) return t("关闭 VS Code 后，其他设备仍可使用本机。", "Other devices can use this computer after VS Code closes.");
  if (document.documentElement.dataset.editorLife === "window")
    return t("关闭最后一个窗口后，本机节点会在空闲时退出。", "The local node stops when idle after the last window closes.");
  return t("是否常驻由已有的启动方式决定。", "The original launcher controls its lifetime.");
}
