import { within } from "../world/again";
import type { Sheet } from "../app/confirm";
import { link } from "../app/places";
import { residentAt } from "../app/store";
import { agentGlyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { bytesSaid } from "../bytes";
import type { Conversation, Device } from "../world/storage";
import { cacheLimits, clearHistory } from "./cleanup";
import type { Context, Panel } from "./context";
import { Pages, byName, flag, histories, historyKey } from "./directory";
import { archive } from "./location";
import { selectHistory } from "./range";
import { busy, button, choose, deviceIcon, historyFor, iconButton, mark, problem, render, searchBox, when } from "./shared";
import { selectOption } from "./choices";
import { historyControls, included } from "./history-range";

type Filter = "all" | "pinned" | "cached" | "archived";
export class HistoryList implements Panel {
  readonly element = document.createElement("section");
  private readonly pages = new Pages();
  private device = "";
  private rows: Conversation[] = [];
  private filter: Filter = "all";
  private query = "";
  private selected = new Set<string>();
  // A late directory page can still contain an acknowledged deletion.
  private readonly removed = new Set<string>();
  private batch = false;
  private saving = false;
  private loading = true;
  private loadError: string | null = null;
  private closed = false;
  private generation = 0;
  private sheet: Sheet | null = null;

  constructor(private readonly ctx: Context) {
    this.element.className = "stg-history";
    this.element.innerHTML = busy(ctx.t);
    this.element.addEventListener("input", (e) => {
      if (e instanceof InputEvent && e.isComposing) return;
      if (e.target instanceof HTMLInputElement && e.target.matches("[data-find]")) {
        this.query = e.target.value;
        this.reset();
      }
    });
    this.element.addEventListener("click", (e) => {
      const target = (e.target as Element).closest<HTMLElement>("[data-stg]");
      if (target) this.act(target.dataset.stg!, target);
    });
    const requested = ctx.options.target;
    const device = requested && requested.hub === ctx.login.hub && requested.account === ctx.login.account ? requested.device : undefined;
    this.device = ctx.view.devices.find((d) => d.id === device)?.id ?? this.here()?.id ?? "";
    if (device && device !== this.device)
      ctx.report(ctx.t("此账号已无法设置该设备，当前显示其他设备", "Device unavailable. Showing another device."), true);
    void this.load();
  }
  private here(): Device | undefined {
    return this.ctx.view.devices.find((d) => d.id === this.device) ?? this.ctx.view.devices.find((d) => d.here) ?? this.ctx.view.devices[0];
  }
  private async load(): Promise<void> {
    const { options, login, t } = this.ctx;
    const ticket = ++this.generation;
    const active = () => !this.closed && this.generation === ticket;
    this.loading = true;
    this.loadError = null;
    try {
      const entries = await histories(options.ask, login, active, (rows) => {
        if (!this.rows.length) this.rows = rows.filter((h) => !this.removed.has(h.key));
        this.draw();
      });
      if (!active()) return;
      this.rows = entries.filter((h) => !this.removed.has(h.key)).sort((a, b) => b.active_ms - a.active_ms);
      this.loading = false;
      this.draw();
    } catch (error) {
      if (active()) {
        this.loading = false;
        this.loadError = problem(error, t);
        this.draw();
      }
    }
  }

  private kept(): Set<string> {
    return new Set(this.ctx.view.policy.pinned[this.here()?.id ?? ""] ?? []);
  }

  private follows(row: Conversation, d: Device, pinned: boolean): boolean {
    const mode = historyFor(this.ctx.view.policy, d.id);
    return pinned || included(mode, row, Date.now());
  }

  private visible(): Conversation[] {
    const local = this.here();
    const pinned = this.kept();
    return this.rows.filter((row) => {
      if (this.filter === "pinned" && !pinned.has(row.key)) return false;
      if (this.filter === "archived" && !row.archived) return false;
      if (this.filter === "cached" && (!local?.here || !row.cached || this.follows(row, local, pinned.has(row.key)))) return false;
      return byName(`${row.title} ${row.project ?? ""} ${row.resident} ${row.machine}`, this.query);
    });
  }

  private filters() {
    const { t } = this.ctx;
    return [
      { act: "all", label: t("全部", "All") },
      { act: "pinned", label: t("单独保留", "Pinned") },
      { act: "archived", label: t("已归档", "Archived") },
      ...(this.here()?.here ? [{ act: "cached", label: t("可清理", "Cached") }] : []),
    ].map((f) => ({ ...f, checked: f.act === this.filter }));
  }

  private status(row: Conversation, d: Device, pinned: boolean): string {
    const { t } = this.ctx;
    if (d.name === row.machine) return t("原始记录", "Original");
    if (this.follows(row, d, pinned)) {
      if (!d.here) return t("自动保存", "Auto-save");
      return row.readable ? t("本机有副本", "Local copy") : t("待同步", "Waiting to sync");
    }
    return d.here && row.cached ? t("缓存", "Cached") : t("按需", "On demand");
  }

  private draw(): void {
    if (this.loadError) {
      this.element.innerHTML = this.loadError;
      return;
    }
    const { t, view } = this.ctx;
    const d = this.here();
    if (!d) {
      this.element.innerHTML = `<div class="stg-empty"><p>${t("没有可配置的设备", "No devices to configure")}</p></div>`;
      return;
    }
    const all = this.visible();
    const kept = this.kept();
    const filter = this.filters().find((f) => f.act === this.filter);
    const checked = all.length > 0 && all.every((h) => this.selected.has(historyKey(h)));
    const picked = this.rows.filter((h) => this.selected.has(historyKey(h)));
    const cacheable = picked.filter((h) => h.cached && !this.follows(h, d, kept.has(h.key)));
    const unpin = picked.length > 0 && picked.every((h) => kept.has(h.key));
    const markLabel = (on: boolean) => (on ? t("取消单独保留", "Unpin history") : t("单独保留", "Pin history"));
    const item = (h: Conversation) => {
      const key = escape(historyKey(h));
      const pinned = kept.has(h.key);
      const chosen = this.selected.has(historyKey(h));
      const name = `<span class="stg-ident">${this.batch ? mark(chosen) : agentGlyph(h.agent, 19)}<span dir="auto" title="${escape(h.title)}">${escape(h.title)}</span></span>
        <span class="stg-origin">${escape(h.machine)}</span><span class="stg-at">${when(h.active_ms, t)}</span>
        <span class="stg-where" title="${h.bytes ? bytesSaid(h.bytes) : ""}">${this.status(h, d, pinned)}</span>`;
      return `<div class="stg-history-row${chosen ? " stg-selected" : ""}">
        ${
          this.batch
            ? `<button type="button" data-stg="pick-${key}" aria-pressed="${chosen}">${name}</button>`
            : `<a href="${link({ kind: "talk", address: { resident: h.resident, machine: h.machine } })}">${name}</a>`
        }
        <div class="stg-acts">
          <button type="button" class="icon-button" title="${markLabel(pinned)}" aria-label="${markLabel(pinned)}" data-stg="pin-${key}" aria-pressed="${pinned}" ${this.batch || this.saving ? "disabled" : ""}>${flag(pinned, markLabel(pinned))}</button>
          ${iconButton("more-" + historyKey(h), t("更多", "More"), "more")}
        </div>
      </div>`;
    };
    render(
      this.element,
      `${historyControls(view, d, t)}
      <div class="stg-filters">${searchBox(t("对话或项目", "Search"), this.query, t("查找对话或项目", "Find a conversation or project"))}${button("filter", filter?.label ?? t("筛选", "Filter"), "rows")}${button("batch", this.batch ? t("取消", "Cancel") : t("选择", "Select"), undefined, "", this.loading)}</div>
      <div class="stg-table scroller" data-scroll>
        <div class="stg-history-labels"><span>${t("对话", "Conversation")} ${all.length}${this.loading ? "…" : ""}</span><span>${t("来源", "Source")}</span><span>${t("最近活动", "Last active")}</span><span>${t("保存方式", "Storage")}</span><span class="stg-pin-heading">${t("保留", "Pin")}</span></div>
        ${this.pages.slice(all).map(item).join("") || `<div class="stg-empty"><p>${this.rows.length ? t("没有匹配的对话", "No matches") : t("还没有已同步的对话", "No conversations synced yet")}</p></div>`}
      </div>
      ${this.loading ? `<div role="status" class="stg-paging">${t("正在读取更多…", "Loading more…")}</div>` : this.pages.footer(all.length, t)}
      ${
        this.batch
          ? `<div class="stg-batch"><div class="stg-acts">${button("all", checked ? t("取消全选", "Clear") : t("全选", "Select all"))}<span>${picked.length}</span></div><div class="stg-acts" ${picked.length ? "" : "hidden"}>
        ${button("pins", markLabel(unpin))}${d.here && cacheable.length === picked.length ? button("evict", t("清理缓存", "Clear cached")) : ""}
        ${button("delete", t("删除对话", "Delete"), undefined, "danger-text")}</div></div>`
          : `<div class="stg-history-foot">${button("limits", t("缓存上限", "Cache limits"), "tune")}
         <a class="text-button quiet-button" href="#/archived">${t("已归档的对话", "Archived conversations")}</a></div>`
      }`
    );
  }
  private reset(): void {
    this.pages.offset = 0;
    this.draw();
    this.element.querySelector<HTMLElement>("[data-scroll]")?.scrollTo(0, 0);
  }
  changed(): void {
    const d = this.here();
    if (d?.id !== this.device) {
      this.device = d?.id ?? "";
      this.selected.clear();
      this.filter = "all";
      this.batch = false;
      this.pages.offset = 0;
    }
    if (!this.loading || this.rows.length) this.draw();
  }
  leave(): void {
    this.closed = true;
    this.sheet?.close();
  }

  private act(action: string, target: HTMLElement): void {
    const { t, view } = this.ctx;
    const device = this.here();
    if (this.saving || !device) return;
    const all = this.visible();
    if (this.pages.move(action, all.length)) {
      this.draw();
      this.element.querySelector<HTMLElement>("[data-scroll]")?.scrollTo(0, 0);
      return;
    }
    const selected = this.rows.filter((row) => this.selected.has(historyKey(row)));
    switch (action) {
      case "choose":
        this.sheet = selectOption(
          this.ctx,
          target,
          t("选择设备", "Select a device"),
          view.devices.map((d) => ({ act: d.id, label: d.name, icon: deviceIcon(d), checked: d.id === device.id })),
          (id) => {
            this.device = id;
            this.filter = "all";
            this.selected.clear();
            this.reset();
          }
        );
        return;
      case "range":
        this.sheet = selectHistory(
          this.ctx,
          [device],
          undefined,
          this.loading ? undefined : { rows: this.rows, source: device.name, pinned: this.kept() }
        );
        return;
      case "archive":
        this.sheet = archive(this.ctx);
        return;
      case "limits":
        this.sheet = cacheLimits(this.ctx);
        return;
      case "batch":
        this.batch = !this.batch;
        this.selected.clear();
        this.draw();
        return;
      case "all": {
        const remove = all.every((h) => this.selected.has(historyKey(h)));
        for (const h of all)
          if (remove) this.selected.delete(historyKey(h));
          else this.selected.add(historyKey(h));
        this.draw();
        return;
      }
      case "filter":
        return choose(target, t("筛选", "Filter"), this.filters(), (key) => {
          this.filter = key as Filter;
          this.reset();
        });
      case "pins":
        void this.pin(device, selected);
        return;
      case "evict":
        return this.clear(selected);
      case "delete":
        return this.delete(selected);
    }
    const row = all.find((h) => historyKey(h) === action.slice(action.indexOf("-") + 1));
    if (!row) return;
    const key = historyKey(row);
    if (action.startsWith("pick-")) {
      if (this.selected.has(key)) this.selected.delete(key);
      else this.selected.add(key);
      this.draw();
    } else if (action.startsWith("pin-")) void this.pin(device, [row]);
    else if (action.startsWith("more-")) {
      choose(
        target,
        row.title,
        [
          { act: "open", label: t("打开对话", "Open conversation"), icon: "launch" },
          ...(row.cached && device.here && !this.follows(row, device, this.kept().has(row.key))
            ? [{ act: "clear", label: t("清理本机缓存", "Clear local cache") }]
            : []),
          { rule: true },
          { act: "delete", label: t("删除对话", "Delete conversation"), icon: "trash", danger: true },
        ],
        (key) => {
          if (key === "delete") this.delete([row]);
          else if (key === "clear") this.clear([row]);
          else location.hash = link({ kind: "talk", address: { resident: row.resident, machine: row.machine } });
        }
      );
    }
  }

  private async pin(device: Device, chosen: Conversation[]): Promise<void> {
    const { t } = this.ctx;
    const pinned = this.kept();
    const release = chosen.every((h) => pinned.has(h.key));
    for (const h of chosen)
      if (release) pinned.delete(h.key);
      else pinned.add(h.key);
    this.saving = true;
    try {
      await this.ctx.change((policy) => {
        if (pinned.size) policy.pinned[device.id] = [...pinned];
        else delete policy.pinned[device.id];
      });
      this.ctx.report(
        release ? t("已恢复设备设置", "Following device setting") : t(`已在 ${device.name} 上单独保留`, `Pinned on ${device.name}`)
      );
      this.batch = false;
      this.selected.clear();
    } catch (error) {
      this.ctx.error(error);
    } finally {
      this.saving = false;
      if (!this.closed) this.draw();
    }
  }

  private clear(rows: Conversation[]): void {
    void clearHistory(
      this.ctx,
      rows.flatMap((h) => (h.cached ? [h.cached] : [])),
      () => {
        this.batch = false;
        this.selected.clear();
        if (!this.closed) void this.load();
      }
    );
  }

  private delete(rows: Conversation[]): void {
    const { t, options } = this.ctx;
    const busy = rows.filter(
      (r) => residentAt(options.store.world.peek(), { resident: r.resident, machine: r.machine })?.now?.activity === "busy"
    );
    if (busy.length) {
      this.ctx.report(t("所选对话仍在工作，停止后才能删除", "Stop active conversations before deleting them."), true);
      return;
    }
    const title =
      rows.length === 1
        ? t(`删除“${rows[0]!.title}”`, `Delete “${rows[0]!.title}”`)
        : t(`删除 ${rows.length} 段对话`, `Delete ${rows.length} conversations`);
    const left = [...rows];
    let queued = 0;
    const remove = async (update?: (status: string) => void) => {
      try {
        while (left.length) {
          const row = left[0]!;
          update?.(`${rows.length - left.length + 1} / ${rows.length}`);
          const result = await within(this.ctx.forget(row.resident, row.machine));
          if (result === "queued") queued++;
          this.removed.add(row.key);
          this.selected.delete(historyKey(row));
          left.shift();
        }
      } finally {
        this.rows = this.rows.filter((h) => !this.removed.has(h.key));
        if (!this.closed) this.draw();
      }
    };
    options.confirm.ask({
      title,
      go: t("从所有设备删除", "Delete everywhere"),
      what: t(
        "删除对话及所有设备上的副本。只用于这些对话且未单独保留的文件也会删除，无法撤销。",
        "Conversations and their copies on every device will be deleted permanently, including files used only by them that you have not kept separately."
      ),
      act: remove,
      ...(rows.length > 1 ? { batch: remove } : {}),
      done: () => {
        this.batch = false;
        if (queued) this.ctx.report(t(`${queued} 段对话将在重新连接后删除`, `${queued} conversations queued for deletion on reconnect`));
        if (!this.closed) this.draw();
      },
    });
  }
}
