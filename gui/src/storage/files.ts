import { within } from "../world/again";
import { arrive } from "../app/arrive";
import { layerOpened } from "../app/back";
import type { Sheet } from "../app/confirm";
import { bytesSaid } from "../bytes";
import { escape } from "../conversation/prose";
import { attachmentThumbnail, thumbnailUrl } from "../world/files";
import { asAttachment, type FileEntry } from "../world/storage";
import type { Context, Panel } from "./context";
import { byName, files, flag, Pages } from "./directory";
import { filePaths } from "./diagram";
import { locations, locationStrip } from "./file-locations";
import { moveTo, whereFiles } from "./location";
import { byteProgress, confirmFiles, details, keyOf, machineOf, needsRelease } from "./file-actions";
import { fileIcon, kind, typeName } from "./file-kind";
import { FileChanges } from "./live";
import { selectOption } from "./choices";
import { addToDraft } from "./reuse";
import { busy, button, choose, iconButton, mark, problem, render, searchBox, when } from "./shared";

type Order = "new" | "size" | "name";
type Action = "keep" | "release" | "move" | "delete";

export class Files implements Panel {
  readonly element = document.createElement("section");
  private entries: FileEntry[] = [];
  private selected: string | null = null;
  private readonly chosen = new Set<string>();
  private readonly pages = new Pages();
  private sheet: Sheet | null = null;
  private filter = "all";
  private location = "";
  private sort: Order = "new";
  private query = "";
  private batch = false;
  private loading = true;
  private loadError: string | null = null;
  private working = false;
  private closed = false;
  private generation = 0;
  private changes?: FileChanges;
  private transfer: AbortController | null = null;
  private readonly layer = {
    isOpen: () => !this.closed && !!this.selected && this.element.clientWidth < 820,
    close: () => this.select(null),
  };

  constructor(
    private readonly ctx: Context,
    computer?: string
  ) {
    this.location = computer ?? "";
    this.element.className = "stg-files";
    this.element.innerHTML = busy(ctx.t);
    this.element.addEventListener("click", (event) => {
      const target = (event.target as Element).closest<HTMLElement>("[data-stg]");
      if (target) this.act(target.dataset.stg!, target);
    });
    this.element.addEventListener("input", (event) => {
      if (event instanceof InputEvent && event.isComposing) return;
      if (event.target instanceof HTMLInputElement && event.target.matches("[data-find]")) {
        this.query = event.target.value;
        this.reset();
      }
    });
    if (ctx.options.live) {
      this.loading = false;
      this.changes = new FileChanges(
        ctx.login,
        (error) => {
          if (!this.entries.length && !this.loading) void this.load();
          else this.ctx.error(error);
        },
        async (changes) => {
          if (!changes) {
            await this.load();
            return;
          }
          const generation = this.generation;
          try {
            let changed = false;
            for (const change of changes) {
              if (this.closed || !ctx.current()) return;
              const current = this.entries.find((e) => keyOf(e) === change.key);
              if (current && current.version >= change.version) continue;
              let entry: FileEntry | null = null;
              if (!change.deleted) {
                const reply = await ctx.request({ action: "file", id: change.key });
                if (reply.result !== "changed") throw new Error("expected a file entry");
                entry = reply.entry;
              }
              if (this.closed || generation !== this.generation || this.working) {
                if (!this.closed) this.changes?.reload();
                return;
              }
              const index = this.entries.findIndex((e) => keyOf(e) === change.key);
              if (index < 0 && !entry) continue;
              changed = true;
              if (entry) {
                if (index >= 0) this.entries[index] = entry;
                else this.entries.push(entry);
              } else {
                if (index >= 0) this.entries.splice(index, 1);
                this.chosen.delete(change.key);
              }
            }
            if (changed && ctx.current() && !this.closed && !this.working) this.draw();
          } catch (error) {
            ctx.error(error);
          }
        },
        () => !this.working && !this.loading
      );
    } else void this.load();
  }

  private async load(): Promise<void> {
    const { options, login, t } = this.ctx;
    const gen = ++this.generation;
    const active = () => !this.closed && this.generation === gen;
    this.loading = true;
    this.loadError = null;
    try {
      const entries = await files(options.ask, login, active, (batch) => {
        if (!this.entries.length) {
          this.entries = batch;
          this.draw();
        }
      });
      if (!active()) return;
      this.entries = entries;
      const known = new Set(entries.map(keyOf));
      for (const id of this.chosen) if (!known.has(id)) this.chosen.delete(id);
      this.loading = false;
      this.draw();
    } catch (error) {
      if (active()) {
        this.loading = false;
        this.loadError = problem(error, t);
        this.draw();
      }
    } finally {
      this.changes?.resume();
    }
  }

  changed(): void {
    if (!this.loading && !this.working) this.draw();
  }

  private visible(): FileEntry[] {
    const { view } = this.ctx;
    return this.entries
      .filter((entry) => {
        const file = entry.file;
        if (this.location && file.computer !== this.location) return false;
        const which = this.filter;
        if (which !== "all" && !(which === "kept" && file.kept) && which !== kind(file.file)) return false;
        return byName(`${file.file.name} ${machineOf(entry, view)?.name ?? file.name}`, this.query);
      })
      .sort((a, b) =>
        this.sort === "new"
          ? b.file.created.localeCompare(a.file.created)
          : this.sort === "size"
            ? b.file.file.size - a.file.file.size
            : a.file.file.name.localeCompare(b.file.file.name)
      );
  }

  private reset(): void {
    this.pages.offset = 0;
    this.draw();
    this.element.querySelector<HTMLElement>("[data-scroll]")?.scrollTo(0, 0);
  }

  private draw(): void {
    // A later directory page can arrive during a download. Keep its progress
    // and cancel control mounted until the transfer has finished.
    if (this.transfer) return;
    if (this.working) this.element.setAttribute("aria-busy", "true");
    else this.element.removeAttribute("aria-busy");
    if (this.loadError) {
      this.element.innerHTML = this.loadError;
      return;
    }
    const { view, t } = this.ctx;
    if (!this.entries.length && !this.loading) {
      this.selected = null;
      this.batch = false;
      this.chosen.clear();
      this.element.classList.remove("stg-inspecting");
      this.element.innerHTML = `<section class="stg-empty stg-no-files"><h2>${t("还没有文件", "No files yet")}</h2><p>${t("新发送的文件会列在这里。旧版附件仍可从原对话打开。", "New uploads appear here. Open older attachments in their original conversations.")}</p>${filePaths(this.ctx)}</section>`;
      return;
    }
    const places = locations(this.entries, view);
    if (this.location && !places.some((p) => p.id === this.location)) {
      const device = view.devices.find((d) => d.id === this.location);
      if (device) places.push({ id: device.id, name: device.name, count: 0, size: 0 });
      else if (!this.loading) this.location = "";
    }
    const all = this.visible();
    const rows = this.pages.slice(all);
    const selected = rows.find((e) => keyOf(e) === this.selected);
    if (!selected) this.selected = null;
    const paper = this.batch ? null : (selected ?? rows[0]);
    const previous = this.element.querySelector<HTMLElement>(".stg-file-detail");
    const same = paper && previous?.dataset.entry === keyOf(paper);
    const open = same && previous?.querySelector("details[open]");
    const position = same ? previous?.scrollTop : 0;
    const bytes = all.reduce((s, e) => s + e.file.file.size, 0);
    const label = this.filters().find((f) => f.act === this.filter)?.label ?? t("筛选", "Filter");
    const on = all.length > 0 && all.every((e) => this.chosen.has(keyOf(e)));
    const row = (entry: FileEntry) => {
      const { file } = entry;
      const key = keyOf(entry);
      const active = this.batch ? this.chosen.has(key) : paper === entry;
      const where = machineOf(entry, view)?.name ?? file.name;
      return `<button type="button" data-stg="file-${escape(key)}" class="stg-file-row${active ? " stg-selected" : ""}" ${this.batch ? `aria-pressed="${active}"` : active ? 'aria-current="true"' : ""}>
        <span class="stg-ident">${this.batch ? mark(active) : fileIcon(file.file)}<span title="${escape(file.file.name)}" dir="auto">${escape(file.file.name)}</span>
        ${file.kept ? flag(true, t("单独保留", "Kept separately")) : ""}</span>
        <span class="stg-origin" title="${escape(where)}">${escape(where)}</span>
        <span class="stg-size">${bytesSaid(file.file.size)}</span>
        <span class="stg-at">${when(Date.parse(file.created), t)}</span>
      </button>`;
    };
    this.element.classList.toggle("stg-inspecting", !!selected && !this.batch);
    const chosen = this.entries.filter((e) => this.chosen.has(keyOf(e)));
    const release = chosen.length > 0 && chosen.every((e) => e.file.kept);
    render(
      this.element,
      `<div class="stg-file-list">
        <div class="stg-heading">
          <h2>${t(`${all.length} 个文件`, `${all.length} files`)}<small>${this.loading ? "…" : bytesSaid(bytes)}</small></h2>
          <div class="stg-acts">${button("destination", t("存放位置", "Location"), "tune")}${button("select", this.batch ? t("取消", "Cancel") : t("选择", "Select"), undefined, "", this.loading)}</div>
        </div>
        ${locationStrip(places, this.location, view, this.loading, t)}
        <div class="stg-filters">${searchBox(t("查找文件", "Find a file"), this.query)}
          ${button("filter", label, "rows", this.filter !== "all" ? "stg-strong" : "")}${iconButton("order", t("排序", "Sort"), "steps")}
        </div>
        <div class="stg-table scroller" data-scroll>
          <div class="stg-file-labels"><span>${t("名称", "Name")}</span><span>${t("原件位置", "Location")}</span><span>${t("大小", "Size")}</span><span>${t("存入时间", "Added")}</span></div>
          ${rows.map(row).join("") || `<p class="stg-empty-line">${t("没有匹配的文件", "No matching files")}</p>`}
        </div>${this.loading ? `<div role="status" class="stg-paging">${t("正在读取更多…", "Loading more…")}</div>` : this.pages.footer(all.length, t)}
        ${
          this.batch
            ? `<div class="stg-batch"><div class="stg-acts">${button("all", on ? t("取消全选", "Clear") : t("全选", "Select all"))}<span>${chosen.length}</span></div>
          <div class="stg-acts" ${chosen.length ? "" : "hidden"}>${button("keep", release ? t("取消保留", "Unkeep") : t("保留", "Keep"))}${button("move", t("移动", "Move"))}${button("delete", t("删除", "Delete"), undefined, "danger-text")}</div></div>`
            : ""
        }
      </div>
      ${paper ? `<aside class="stg-file-detail scroller" data-entry="${escape(keyOf(paper))}">${details(this.ctx, paper)}</aside>` : ""}`
    );
    const holder = this.element.querySelector<HTMLElement>("[data-preview]");
    if (holder && paper && kind(paper.file.file) === "image" && this.ctx.options.live && (selected || this.element.clientWidth >= 820)) {
      void attachmentThumbnail(asAttachment(paper.file), 300)
        .then((thumb) => {
          if (!holder.isConnected) return;
          const picture = new Image();
          picture.src = thumbnailUrl(thumb);
          picture.alt = paper.file.file.name;
          holder.replaceChildren(picture);
        })
        .catch(() => {});
    }
    const detail = this.element.querySelector<HTMLElement>(".stg-file-detail");
    if (detail && open) detail.querySelector("details")?.setAttribute("open", "");
    if (detail && position) detail.scrollTop = position;
  }

  private filters() {
    const { t } = this.ctx;
    const types = [...new Set(this.entries.map((e) => kind(e.file.file)))];
    return [
      { act: "all", label: t("全部", "All") },
      { act: "kept", label: t("已保留", "Kept") },
      ...types.map((k) => ({ act: k, label: typeName(t, k) })),
    ].map((item) => ({ ...item, checked: this.filter === item.act }));
  }

  private select(id: string | null): void {
    this.transfer?.abort();
    const former = this.selected;
    this.selected = id;
    this.draw();
    if (id) {
      if (this.layer.isOpen()) layerOpened(this.layer);
      const paper = this.element.querySelector<HTMLElement>(".stg-file-detail");
      if (paper) arrive(paper, this.layer.isOpen() ? "forward" : "quiet");
      if (this.layer.isOpen()) paper?.querySelector<HTMLButtonElement>("button")?.focus({ preventScroll: true });
    } else if (former) this.element.querySelector<HTMLElement>(`[data-stg="file-${CSS.escape(former)}"]`)?.focus({ preventScroll: true });
  }

  private act(action: string, target: HTMLElement): void {
    const { t } = this.ctx;
    if (action === "stop") {
      this.transfer?.abort();
      return;
    }
    if (action === "back") {
      this.select(null);
      return;
    }
    if (this.working) return;
    const all = this.visible();
    if (this.pages.move(action, all.length)) {
      this.selected = null;
      this.draw();
      this.element.querySelector<HTMLElement>("[data-scroll]")?.scrollTo(0, 0);
      return;
    }
    if (action === "places" || action.startsWith("store-")) {
      const show = (id: string) => {
        this.location = id;
        this.selected = null;
        this.reset();
      };
      if (action === "places") {
        this.sheet = selectOption(
          this.ctx,
          target,
          t("按原件位置筛选", "Filter by file location"),
          locations(this.entries, this.ctx.view).map((p) => ({
            act: p.id,
            label: `${p.name} (${bytesSaid(p.size)})`,
            checked: p.id === this.location,
          })),
          show
        );
      } else show(action.slice(6));
      return;
    }
    if (action.startsWith("file-")) {
      const key = action.slice(5);
      if (this.batch) {
        if (this.chosen.has(key)) this.chosen.delete(key);
        else this.chosen.add(key);
        this.draw();
      } else this.select(key);
      return;
    }
    if (action === "filter") {
      this.sheet = selectOption(this.ctx, target, t("筛选文件", "Filter files"), this.filters(), (key) => {
        this.filter = key;
        this.reset();
      });
      return;
    }
    if (action === "order")
      return choose(
        target,
        t("排序", "Sort"),
        [
          { act: "new", label: t("最近存入", "Newest first") },
          { act: "size", label: t("占用最多", "Largest first") },
          { act: "name", label: t("文件名", "File name") },
        ].map((item) => ({ ...item, checked: item.act === this.sort })),
        (key) => {
          this.sort = key as Order;
          this.reset();
        }
      );
    if (action === "destination") {
      this.sheet = whereFiles(this.ctx);
      return;
    }
    if (action === "select") {
      this.batch = !this.batch;
      this.selected = null;
      this.chosen.clear();
      this.draw();
      return;
    }
    if (action === "all") {
      const allSelected = all.every((e) => this.chosen.has(keyOf(e)));
      for (const entry of all)
        if (allSelected) this.chosen.delete(keyOf(entry));
        else this.chosen.add(keyOf(entry));
      this.draw();
      return;
    }
    const one = all.find((e) => keyOf(e) === this.selected) ?? this.pages.slice(all)[0];
    const picked = this.batch ? this.entries.filter((e) => this.chosen.has(keyOf(e))) : one ? [one] : [];
    if (!picked.length) return;
    const remaining = [...picked];
    if (action === "move") {
      this.sheet = moveTo(
        this.ctx,
        (device) => this.apply(remaining, "move", device.id),
        picked.length,
        picked.length === 1 ? picked[0]!.file.computer : undefined
      );
    } else if (action === "delete") confirmFiles(this.ctx, picked, false, (status) => this.apply(remaining, "delete", undefined, status));
    else if (action === "keep") {
      const mode = picked.every((e) => e.file.kept) ? "release" : "keep";
      const act = (status?: (text: string) => void) => this.apply(remaining, mode, undefined, status);
      if (mode === "release" && picked.some(needsRelease)) confirmFiles(this.ctx, picked, true, act);
      else void act().catch((error) => this.ctx.error(error));
    } else if (one && action === "attach" && this.ctx.options.canStart()) {
      this.sheet = addToDraft(this.ctx, one, () => void this.load());
    } else if (one && (action === "open" || action === "save")) void this.fetch(one, action);
  }

  private async apply(selected: FileEntry[], action: Action, computer?: string, update?: (text: string) => void): Promise<void> {
    if (this.working) throw new Error("a file operation is already in progress");
    this.working = true;
    this.generation++;
    const { t } = this.ctx;
    if (!this.batch && (action === "keep" || action === "release")) {
      const control = this.element.querySelector<HTMLButtonElement>('[data-stg="keep"]');
      if (control) {
        control.setAttribute("aria-checked", String(action === "keep"));
        control.setAttribute("aria-busy", "true");
        control.setAttribute("aria-disabled", "true");
        const status = control.querySelector("small");
        if (status) status.textContent = t("正在保存…", "Saving…");
      }
    }
    let completed = 0;
    try {
      const count = selected.length;
      while (selected.length) {
        const entry = selected[0]!;
        if (this.closed || !this.ctx.current()) throw new Error("the account changed");
        update?.(`${count - selected.length + 1} / ${count}`);
        const expected = entry.version;
        const id = keyOf(entry);
        if ((action === "move" && computer === entry.file.computer) || (action === "keep" && entry.file.kept)) {
          selected.shift();
          continue;
        }
        this.element.setAttribute("aria-busy", "true");
        const sent = this.ctx.request(
          action === "move"
            ? { action: "transfer", transfer: { computer: computer!, id, expected, change: { kind: "move" } } }
            : action === "delete"
              ? { action, id, expected }
              : { action: "keep", id, expected, kept: action === "keep" }
        );
        const result = await (action === "move" ? sent : within(sent));
        if (result.result !== "changed") throw new Error("unexpected file result");
        const at = this.entries.findIndex((e) => keyOf(e) === id);
        if (at >= 0) {
          if (result.entry) this.entries[at] = result.entry;
          else this.entries.splice(at, 1);
        }
        this.chosen.delete(id);
        selected.shift();
        completed++;
      }
      if (action === "move" && computer && this.location && !this.batch) {
        this.location = computer;
        if (this.selected) {
          const visible = this.visible();
          const index = visible.findIndex((entry) => keyOf(entry) === this.selected);
          this.pages.reveal(index);
        }
      }
      this.batch = false;
      this.chosen.clear();
      this.ctx.report(
        {
          delete: t("文件已删除", "File deleted"),
          keep: t("已单独保留", "Kept separately"),
          release: t("已取消保留", "No longer kept"),
          move: t("原件已移动", "Original moved"),
        }[action]
      );
    } catch (error) {
      if (completed)
        this.ctx.report(t(`已完成 ${completed} 项，其余未完成`, `${completed} completed. Some files could not be changed.`), true);
      throw error;
    } finally {
      this.working = false;
      this.changes?.resume();
      if (!this.closed) {
        this.draw();
        if (this.loading) void this.load();
      }
    }
  }

  private async fetch(entry: FileEntry, action: "save" | "open"): Promise<void> {
    this.working = true;
    const { options, t } = this.ctx;
    const controller = (this.transfer = new AbortController());
    const status = this.element.querySelector<HTMLElement>(".stg-transfer")!;
    const progress = byteProgress(status, entry.file.file.size, t);
    const find = this.element.querySelector<HTMLInputElement>(".stg-file-list [data-find]");
    if (find) find.disabled = true;
    try {
      const result = await options[action](asAttachment(entry.file), progress, controller.signal);
      if (!this.closed && result === true) this.ctx.report(t("文件已另存", "File saved"));
    } catch (error) {
      if (!controller.signal.aborted) this.ctx.error(error);
    } finally {
      this.transfer = null;
      this.working = false;
      this.changes?.resume();
      if (!this.closed) this.draw();
    }
  }

  leave(): void {
    this.closed = true;
    this.changes?.close();
    this.transfer?.abort();
    this.sheet?.close();
  }
}
