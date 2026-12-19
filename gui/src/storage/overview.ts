import { escape } from "../conversation/prose";
import { glyph } from "../conversation/glyphs";
import type { Sheet } from "../app/confirm";
import type { Device } from "../world/storage";
import type { Context, Panel } from "./context";
import { deviceMark, deviceStatus, historyMark, overviewMap } from "./diagram";
import { archive, whereFiles } from "./location";
import { selectHistory } from "./range";
import { button, chosenComputer, historyFor, mark, render, searchBox, shortHistory } from "./shared";

/** Each endpoint refers to the same device as the matching row in the list. */
export class Overview implements Panel {
  readonly element = document.createElement("section");
  private readonly chosen = new Set<string>();
  private editing = false;
  private query = "";
  private mapMarkup = "";
  private sheet: Sheet | null = null;
  private readonly list: HTMLElement;

  constructor(private readonly ctx: Context) {
    this.element.className = "stg-overview scroller";
    this.element.innerHTML = `<div class="stg-map"></div><div class="stg-devices"></div>`;
    this.list = this.element.querySelector(".stg-devices")!;
    this.element.addEventListener("click", (e) => {
      const item = (e.target as Element).closest<HTMLElement>("[data-stg]");
      if (item) this.act(item.dataset.stg!);
    });
    this.element.addEventListener("input", (e) => {
      if (e instanceof InputEvent && e.isComposing) return;
      if (e.target instanceof HTMLInputElement && e.target.matches("[data-find]")) {
        this.query = e.target.value;
        this.rows();
      }
    });
    this.element.addEventListener("pointerover", (event) => {
      if (event.pointerType !== "touch") this.relate(event.target);
    });
    this.element.addEventListener("pointerleave", () => this.relate(null));
    this.element.addEventListener("focusin", (event) => this.relate(event.target));
    this.element.addEventListener("focusout", () => this.relate(null));
    this.changed();
  }

  private relate(target: EventTarget | null): void {
    const host = target instanceof Element ? target.closest<HTMLElement>("[data-points],[data-device]") : null;
    const id = host?.dataset.points ?? host?.dataset.device;
    const previous = this.element.dataset.related;
    if (previous === id) return;
    this.element.querySelectorAll(".stg-related").forEach((el) => el.classList.remove("stg-related"));
    delete this.element.dataset.related;
    if (!id) return;
    this.element.dataset.related = id;
    const key = CSS.escape(id);
    this.element.querySelectorAll(`[data-points="${key}"],[data-device="${key}"]`).forEach((el) => el.classList.add("stg-related"));
  }

  changed(): void {
    const { view } = this.ctx;
    const { policy } = view;
    const map = this.element.querySelector<HTMLElement>(".stg-map")!;
    const html = overviewMap(this.ctx);
    if (this.mapMarkup !== html) {
      render(map, html);
      this.mapMarkup = html;
    }
    const known = new Set(view.devices.map((d) => d.id));
    for (const key of this.chosen) if (!known.has(key) || key === policy.archive) this.chosen.delete(key);
    this.rows();
  }

  private visible(): Device[] {
    const looking = this.query.trim().toLowerCase();
    return this.ctx.view.devices.filter((d) => d.name.toLowerCase().includes(looking));
  }

  private rows(): void {
    const { view, t } = this.ctx;
    const { policy, devices } = view;
    const shown = this.visible();
    const select = shown.filter((d) => d.id !== policy.archive);
    const all = !!select.length && select.every((d) => this.chosen.has(d.id));
    const chosen = chosenComputer(view);
    const row = (device: Device) => {
      const saved = device.id === policy.archive;
      const files = device.id === chosen?.id;
      const hint = [deviceStatus(device, t), files ? t("存储电脑", "File storage") : "", saved ? t("长期保存", "Keep all") : ""]
        .filter(Boolean)
        .join(t("，", ", "));
      const range = historyFor(policy, device.id);
      const mode = shortHistory(range, t);
      const selected = this.chosen.has(device.id);
      const count = policy.pinned[device.id]?.length ?? 0;
      return `<button class="stg-device-row${selected ? " stg-selected" : ""}${device.online ? "" : " stg-offline"}" type="button"
        data-stg="machine-${escape(device.id)}" data-device="${escape(device.id)}" ${this.editing ? `aria-pressed="${selected}" ${saved ? "disabled" : ""}` : 'aria-haspopup="dialog"'}
        title="${escape([device.name, hint, mode, count ? t(`单独保留 ${count} 段`, `${count} kept`) : ""].filter(Boolean).join("\n"))}">
        ${this.editing ? mark(selected) : deviceMark(device)}
        <span class="stg-which"><span dir="auto">${escape(device.name)}</span><small>${escape(hint)}</small></span>
        <span class="stg-how">${historyMark(range)}<span>${escape(mode)}</span></span>
        ${this.editing ? "" : glyph("chevron", 14)}</button>`;
    };
    render(
      this.list,
      `
      <div class="stg-heading">
        <h2>${t("我的设备", "My devices")} <small>${t(`${devices.filter((d) => d.online).length} / ${devices.length} 在线`, `${devices.filter((d) => d.online).length} / ${devices.length} online`)}</small></h2>
        <div class="stg-acts">
          ${this.editing ? button("all", all ? t("取消全选", "Clear") : t("全选", "Select all")) : ""}
          ${devices.length > 1 ? button("edit", this.editing ? t("取消", "Cancel") : t("批量设置", "Select")) : ""}
        </div>
      </div>
      <div class="stg-legend"><span>${t("设备与用途", "Device and role")}</span><span>${t("对话历史范围", "History range")}</span></div>
      ${devices.length > 8 ? searchBox(t("查找设备", "Find a device"), this.query) : ""}
      <div class="stg-devices-table scroller" data-scroll>
        ${
          shown.length
            ? shown.map(row).join("")
            : `<p class="stg-empty-line">${devices.length ? t("未找到设备", "No devices found") : t("账号下还没有可用设备", "No devices on this account")}</p>`
        }
      </div>
      ${this.editing ? `<div class="stg-batch"><span>${t(`已选 ${this.chosen.size} 台`, `${this.chosen.size} selected`)}</span><button class="sheet-go" type="button" data-stg="apply" ${this.chosen.size ? "" : "disabled"}>${t("设置历史范围", "Choose history")}</button></div>` : ""}`
    );
  }

  private act(action: string): void {
    const { view } = this.ctx;
    switch (action) {
      case "destination":
        this.sheet = whereFiles(this.ctx);
        break;
      case "history":
        this.ctx.show("history");
        break;
      case "archive":
        this.sheet = archive(this.ctx);
        break;
      case "defaults":
        this.sheet = selectHistory(this.ctx, []);
        break;
      case "edit":
        this.editing = !this.editing;
        this.chosen.clear();
        this.rows();
        break;
      case "all": {
        const choices = this.visible().filter((d) => d.id !== view.policy.archive);
        const all = choices.every((d) => this.chosen.has(d.id));
        for (const d of choices)
          if (all) this.chosen.delete(d.id);
          else this.chosen.add(d.id);
        this.rows();
        break;
      }
      case "apply":
        this.sheet = selectHistory(
          this.ctx,
          view.devices.filter((d) => this.chosen.has(d.id)),
          () => {
            this.chosen.clear();
            this.editing = false;
            this.rows();
          }
        );
        break;
      default: {
        const picked = view.devices.find((d) => action === `machine-${d.id}`);
        if (!picked) return;
        if (!this.editing) this.sheet = selectHistory(this.ctx, [picked]);
        else {
          if (this.chosen.has(picked.id)) this.chosen.delete(picked.id);
          else this.chosen.add(picked.id);
          this.rows();
        }
      }
    }
  }

  leave(): void {
    this.sheet?.close();
  }
}
