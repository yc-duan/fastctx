//! One projection per signed-in account. Never attach the previous
//! reader's data to a new page or let a late reply replace a newer edit.

import { effect } from "../app/signals";
import type { Store } from "../app/store";
import type { Confirm, Sheet } from "../app/confirm";
import { SwitchChanges } from "../app/switch-change";
import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { recordWatch } from "../side/record-watch";
import { after } from "../world/again";
import { exportText } from "../world/files";
import { readHistorySwitch, writeHistorySwitch } from "../world/history-switch";
import { ask, watch, type Ask, type Collection, type Edit, type Entry, type Piece, type Reader } from "../world/memories";
import { scopeOf, type Visible } from "./access";
import { classic } from "./controls";
import { OrganizerChat } from "./dialogue";
import { Desk, structure } from "./desk";
import { phase } from "./migration";
import type { Chapter } from "./activity";
import { setup } from "./setup";
import { editor } from "./editor";
import { original, showOriginal, type ReadNote } from "./original";
import type { Bookmark, MemoryNavigation } from "./visit";
import { Archive } from "./archive";
import { filterName, matches, type Filter } from "./collection";
import { Articles } from "./articles";
import { menu, nameOf, reason, type Account, type NamedOverview, type Words } from "./shared";

export interface Endpoint {
  ask: Ask;
  watch?: typeof watch;
  note?: ReadNote;
}
const endpoint: Endpoint = { ask, watch, note: original };

export function memoryPage(holder: HTMLElement, store: Store, confirm: Confirm, english: boolean, api = endpoint, visit?: MemoryNavigation): () => void {
  const t: Words = (zh, en) => english ? en : zh;
  let account = visit?.returning?.account ?? "";
  let scope = "";
  let page: Page | null = null;
  holder.classList.add("mem-page");
  const sync = () => {
    const world = store.world.get();
    if (!world) return;
    const users = world.accounts.hubs.flatMap((h) => h.logins.map((name) => ({
      reader: { hub: h.name, account: name }, key: JSON.stringify([h.hub, name, h.accounts.find((a) => a.name === name)?.opened]),
      hub: h, members: h.members, supported: h.automatic_memory ?? false,
    })));
    const selected = users.find((u) => u.key === account) ?? users[0];
    if (!selected) {
      page?.leave();
      page = null;
      holder.replaceChildren();
      scope = "";
      return;
    }
    account = selected.key;
    const next = JSON.stringify([account, selected.reader.hub, users.map((u) => u.key), selected.supported]);
    if (scope !== next) {
      page?.leave();
      scope = next;
      page = new Page(holder, selected.reader, t, confirm, api, selected.supported, selected.key, visit);
      if (visit) visit.returning = null;
      page.select(users.map((u) => u.reader), (i) => {
        account = users[i]!.key;
        sync();
      });
    }
    const access = scopeOf(world, selected.hub, selected.reader.account);
    if (access) page?.access(access);
    page?.online(selected.members.filter((m) => m.online).flatMap((m) => [m.name, ...(m.was ?? [])]));
  };
  const stop = effect(sync);
  return () => {
    stop();
    page?.leave();
    holder.classList.remove("mem-page");
  };
}

class Page implements Account {
  private readonly root = document.createElement("div");
  private articles: Articles | null = null;
  private readonly switches = new SwitchChanges();
  private follow?: ReturnType<typeof recordWatch<Piece>>;
  private overview: NamedOverview | null = null;
  private book: Collection | null = null;
  private project = "personal";
  private classic: boolean | null = null;
  private saving = false;
  private seenOnline: string[] = [];
  private readonly desk: Desk;
  private readonly chat: OrganizerChat;
  private filter: Filter = "all";
  private related: number | null = null;
  private readonly archive: Archive;
  private returning: Bookmark | null = null;
  private identity: HTMLElement | null = null;
  private active = true;
  private authority = 0;
  private blocked = false;
  private visible: Visible | null = null;
  private cancelQuestion: (() => void) | null = null;
  private fresh = true;
  private reading = false;
  private readAgain = false;
  private stopRetry: (() => void) | null = null;
  private failures = 0;
  private sheet: Sheet | null = null;
  private timeout = 0;
  private readonly findInput = () => this.root.querySelector<HTMLInputElement>(".mem-search input")!;
  private readonly find = (selector: string) => this.root.querySelector<HTMLElement>(selector)!;

  constructor(holder: HTMLElement, readonly reader: Reader, readonly t: Words, private readonly confirm: Confirm, private readonly api: Endpoint,
    private readonly supported: boolean, private readonly accountKey: string, visit?: MemoryNavigation) {
    this.root.className = "mem-desk";
    this.root.innerHTML = structure(t);
    this.desk = new Desk(this.root, t, supported);
    this.chat = new OrganizerChat(this.root, reader, api.ask, t, () => this.refresh());
    if (import.meta.env.DEV && !visit?.returning && !api.watch) {
      const chapter = new URLSearchParams(location.search).get("chapter");
      if (chapter === "activity" || chapter === "agents" || chapter === "config") this.desk.turn(chapter);
    }
    holder.replaceChildren(this.root);
    this.archive = new Archive(this.find(".mem-book"), t, () => this.list());
    this.find(".mem-chapters").onkeydown = (event) => {
      const keys = ["ArrowLeft", "ArrowRight", "Home", "End"];
      if (!keys.includes(event.key)) return;
      const tabs = [...this.root.querySelectorAll<HTMLButtonElement>(".mem-chapters [role=tab]")];
      const at = tabs.findIndex((tab) => tab.getAttribute("aria-selected") === "true");
      const next = event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1
        : (at + (event.key === "ArrowLeft" ? -1 : 1) + tabs.length) % tabs.length;
      event.preventDefault();
      tabs[next]?.click();
      this.root.querySelector<HTMLElement>(".mem-chapters [aria-selected=true]")?.focus();
    };
    if (visit?.returning?.account === accountKey && supported) {
      this.returning = visit.returning;
      this.project = this.returning.project;
    }
    this.root.addEventListener("click", (event) => {
      const cite = (event.target as Element).closest<HTMLAnchorElement>("[data-citation]");
      if (visit && cite && !event.defaultPrevented && !event.metaKey && !event.ctrlKey && !event.shiftKey && !event.altKey) {
        event.preventDefault();
        const shelf = this.articles;
        const index = Number(cite.dataset.citation);
        const proof = shelf?.article?.evidence[index];
        if (shelf?.article && proof?.address && shelf.proof && this.current()) {
          visit.open(proof.address, proof.turn, {
            account: this.accountKey, project: this.project, version: shelf.book.version, topic: shelf.article.id,
            citation: index, query: this.findInput().value, filter: this.filter, ...this.archive.position(),
            ...(shelf.search?.stage === "done" ? { matches: Array.from(shelf.search.matches) } : {}),
          });
        }
        return;
      }
      const button = (event.target as Element).closest<HTMLButtonElement>("[data-mem]");
      if (button && !button.disabled) this.click(button, button.dataset.mem!);
    });
    const input = this.findInput();
    input.oninput = () => { this.archive.reset(); this.articles?.filter(input.value); };
    input.onkeydown = (e) => {
      if (e.key === "Enter" && !e.isComposing && this.articles?.search?.stage === "offer") void this.articles.scan();
    };
    this.draw();
    if (supported) {
      this.subscribe();
      this.refresh();
    } else {
      this.root.classList.add("mem-older");
      void this.readClassic();
    }
  }

  access(next: Visible): void {
    if (!this.supported || !this.active) return;
    const prior = this.visible;
    this.visible = next;
    if (next.blocked) {
      this.stopRetry?.();
      this.stopRetry = null;
      if (!this.blocked) this.withdraw(this.t("请在本人未共享的电脑或手机上查看私人记忆。", "Open private memories on your own unshared computer or phone."));
      return;
    }
    if (!prior) return;
    const labelsChanged = prior.labels.size !== next.labels.size
      || [...next.labels].some(([key, title]) => prior.labels.get(key) !== title);
    if (labelsChanged && this.overview) this.overview = { ...this.overview, labels: next.labels };
    const lost = prior.projects.some((id) => !next.projects.includes(id));
    if (prior.blocked || (lost && this.project !== "personal" && !next.projects.includes(this.project))) {
      this.withdraw("");
      this.reload();
    } else if (lost || next.projects.length !== prior.projects.length) {
      menu.close();
      if (lost && this.overview) {
        this.overview = this.visibleProjects(this.overview);
        this.draw();
      }
      this.refresh();
    } else if (labelsChanged) {
      this.draw();
    }
  }

  // Revocation may reach a subscription before the directory, and a
  // quick grant can coalesce both directory updates. Drop all private
  // content immediately. If the directory still permits access, ask the
  // server for a fresh snapshot, never restore the previous one.
  private denied(message: string): void {
    this.withdraw(message);
    const authority = this.authority;
    if (!this.visible?.blocked && ++this.failures <= 5) {
      this.stopRetry = after(this.failures + 1, () => {
        if (this.authority === authority) this.reload();
      });
    }
  }

  private withdraw(message: string): void {
    this.authority++;
    this.blocked = true;
    this.returning = null;
    this.follow?.stop();
    this.stopRetry?.();
    window.clearTimeout(this.timeout);
    menu.close();
    this.sheet?.dismiss();
    this.cancelQuestion?.();
    this.articles?.dispose();
    this.articles = null;
    this.reading = false;
    this.readAgain = false;
    this.saving = false;
    this.overview = null;
    this.filter = "all";
    this.related = null;
    this.desk.turn("archive");
    this.book = null;
    this.project = "personal";
    this.findInput().value = "";
    this.find(".mem-result").textContent = "";
    this.draw();
    this.problem(message);
  }

  private reload(): void {
    if (!this.active || this.visible?.blocked) return;
    this.blocked = false;
    this.fresh = true;
    this.subscribe();
    this.refresh();
  }

  select(readers: Reader[], choose: (at: number) => void): void {
    const field = this.find(".mem-account");
    const rail = this.root.closest(".features-page")?.querySelector("[data-memory-account]");
    if (rail) { rail.append(field); this.identity = field; }
    const name = (who: Reader) => `${who.account}@${who.hub}`;
    field.innerHTML = readers.length > 1
      ? `<button class="mem-action" type="button">${glyph("person", 16)}<span>${escape(name(this.reader))}</span>${glyph("chevron", 12)}</button>`
      : `<span>${glyph("person", 16)}<span>${escape(name(this.reader))}</span></span>`;
    const button = field.querySelector("button");
    if (button) button.onclick = () => menu.open(button, this.t("账号", "Account"), readers.map((r, i) => ({
      act: String(i), label: name(r), checked: this.reader === r,
    })), (key) => choose(Number(key)));
  }

  online(names: string[]): void {
    const machine = this.overview?.settings?.runner.machine;
    const changed = machine && this.seenOnline.includes(machine) !== names.includes(machine);
    this.seenOnline = names;
    if (changed && this.supported) this.draw();
  }

  current(): boolean { return this.active && !this.blocked; }

  leave(): void {
    this.authority++;
    this.active = false;
    this.chat.clear();
    this.archive.destroy();
    this.articles?.dispose();
    this.articles = null;
    window.clearTimeout(this.timeout);
    this.follow?.stop();
    this.stopRetry?.();
    menu.close();
    this.sheet?.dismiss();
    this.cancelQuestion?.();
    this.identity?.remove();
    this.root.remove();
  }

  private subscribe(): void {
    this.follow?.stop();
    const subscribe = this.api.watch;
    if (!subscribe) return;
    this.follow = recordWatch<Piece>((take) => subscribe(this.reader, take), (piece) => {
      if (piece.kind === "interrupted") {
        if (piece.terminal) return this.denied(reason(piece.error, this.t));
        this.problem(reason(piece.error, this.t));
        return;
      }
      if (piece.kind === "reload") this.fresh = true;
      if (piece.kind === "changed") {
        if (piece.key.startsWith("dialogue/")) this.chat.changed(piece.key);
        else if (piece.key !== "settings" && piece.key !== "status" && piece.key !== this.project) return;
      }
      this.refresh();
    }, (error) => this.problem(reason(error, this.t)));
  }

  private problem(message: string): void {
    if (!this.active) return;
    this.find(".mem-problem").innerHTML = message ? escape(message) + (this.supported && !this.visible?.blocked
      ? ` <button type="button" class="text-button" data-mem="reload">${this.t("重试", "Retry")}</button>` : "") : "";
  }

  private async readClassic(): Promise<void> {
    const current = () => this.current() && (!this.supported || this.overview?.intake?.used_classic);
    try {
      const on = await readHistorySwitch(this.reader.hub, this.reader.account);
      if (!current()) return;
      this.classic = on;
      this.find(".mem-classic").innerHTML = classic(this.t, on, false);
      this.find(".mem-classic-error").textContent = "";
    } catch (error) {
      if (!current()) return;
      this.find(".mem-classic-error").innerHTML = `${escape(reason(error, this.t))} <button type="button" class="text-button" data-mem="retry-classic">${this.t("重试", "Retry")}</button>`;
    }
  }

  private async read(key: string): Promise<Collection> {
    const authority = this.authority;
    const reply = await this.api.ask(this.reader, { action: "directory", key });
    if (reply.kind !== "collection" || reply.collection.key !== key || !this.current() || authority !== this.authority) throw new Error("Collection changed");
    return reply.collection;
  }

  async logins() {
    const authority = this.authority;
    const reply = await this.api.ask(this.reader, { action: "logins" });
    if (reply.kind !== "logins" || !this.current() || authority !== this.authority) throw new Error("Account changed");
    return reply.choices;
  }

  refresh(): void {
    if (!this.current() || !this.supported) return;
    this.stopRetry?.();
    if (this.reading || this.saving) { this.readAgain = true; return; }
    this.reading = true;
    this.readAgain = false;
    const authority = this.authority;
    void this.load(authority).catch((error: unknown) => {
      if (authority !== this.authority || !this.current()) return;
      this.problem(reason(error, this.t));
      if (/refused|sign in|not allowed|private device|no longer (accessible|available)/i.test(String(error))) {
        return this.denied(reason(error, this.t));
      }
      this.stopRetry = after(++this.failures + 1, () => this.refresh());
    }).finally(() => {
      if (authority !== this.authority) return;
      this.reading = false;
      if (this.readAgain) this.refresh();
    });
  }

  /** A directory update can precede the fresh archive response. Keep
   * inaccessible projects out of both the scope menu and recent activity. */
  private visibleProjects(view: NamedOverview): NamedOverview {
    if (!this.visible) return view;
    const allowed = new Set(this.visible.projects);
    return { ...view, projects: view.projects.filter((project) => allowed.has(project.id)) };
  }

  private async load(authority: number): Promise<void> {
    const answer = await this.api.ask(this.reader, { action: "overview" });
    if (!this.current() || authority !== this.authority || this.saving || this.readAgain || answer.kind !== "overview") return;
    const view = this.visibleProjects({ ...answer.view, labels: this.visible?.labels ?? new Map() });
    if (phase(view) !== "library") {
      this.overview = view;
      this.failures = 0;
      this.problem("");
      this.articles?.dispose();
      this.articles = null;
      this.book = null;
      this.draw();
      return;
    }
    if (this.project !== "personal" && !view.projects.some((p) => p.id === this.project)) this.choose("personal");
    const key = this.project;
    const version = view.collections.find((c) => c.key === key)?.version ?? null;
    const book = !this.fresh && this.book?.key === key && this.book.version === version ? this.book : await this.read(key);
    if (!this.current() || authority !== this.authority || this.saving || this.readAgain || this.project !== key) return;
    this.failures = 0;
    this.fresh = false;
    this.problem("");
    this.overview = this.visibleProjects(view);
    if (this.book !== book) {
      if (this.sheet?.dialog.classList.contains("mem-original")) this.sheet.dismiss();
      const previous = this.articles;
      this.book = book;
      const current = () => this.current() && this.authority === authority && this.book === book;
      this.articles = new Articles(book, this.reader, this.api.ask, current, () => this.list(), this.t);
      if (previous) {
        this.articles.restore(previous);
        previous.dispose();
      }
      const mark = this.returning;
      this.returning = null;
      if (mark?.project === key) {
        const head = book.entries.find((entry) => entry.id === mark.topic);
        const unchanged = mark.version === book.version;
        if (head) {
          this.filter = unchanged ? mark.filter : "all";
          this.findInput().value = unchanged ? mark.query : "";
          this.articles.filter(this.findInput().value, unchanged ? mark.matches : undefined);
          this.archive.restore(this.articles, head, mark);
        } else this.desk.message(this.t("这篇记忆已不在档案中。", "This article is no longer in the archive."));
      } else this.articles.filter(this.findInput().value);
    }
    this.draw();
    if (this.related !== null) this.openRelated();
  }

  async save(edit: Edit): Promise<void> {
    const authority = this.authority;
    if (!this.current() || this.saving) throw new Error(this.t("正在保存其他更改", "Another change is still saving"));
    this.saving = true;
    window.clearTimeout(this.timeout);
    const switching = edit.action === "enable" && !!this.overview?.settings?.import;
    const control = switching ? this.root.querySelector<HTMLButtonElement>('[data-mem="continue"]') : null;
    if (control) {
      control.disabled = true;
      control.setAttribute("aria-busy", "true");
    }
    this.find(".mem-result").textContent = switching ? "" : this.t("正在保存…", "Saving…");
    try {
      const result = await this.api.ask(this.reader, edit);
      if (result.kind !== "saved") throw new Error(this.t("没有收到保存回执", "No save receipt"));
      if (authority !== this.authority || !this.current()) return;
      this.find(".mem-result").textContent = switching || edit.action === "run" || edit.action === "migrate"
        ? ""
        : this.t("已保存", "Saved");
      this.timeout = window.setTimeout(() => { this.find(".mem-result").textContent = ""; }, 3000);
    } catch (error) {
      if (authority !== this.authority) return;
      this.find(".mem-result").textContent = "";
      throw error;
    } finally {
      if (authority === this.authority) {
        if (control) {
          control.disabled = false;
          control.removeAttribute("aria-busy");
        }
        this.saving = false;
        this.refresh();
      }
    }
  }

  private draw(): void {
    const view = this.overview;
    const machine = view?.settings?.runner.machine;
    const offline = !!machine && !this.seenOnline.includes(machine);
    this.desk.paint(view, this.book, offline, this.saving);
    this.chat.update(view, offline);
    this.find(".mem-introductory").hidden = this.blocked;
    const legacy = this.find(".mem-classic");
    if (!this.supported || view?.intake?.used_classic) {
      if (!legacy.hasChildNodes()) {
        legacy.innerHTML = classic(this.t, this.classic, false);
        if (this.supported) void this.readClassic();
      }
    } else {
      legacy.replaceChildren();
      this.classic = null;
      this.find(".mem-classic-error").textContent = "";
    }
    const filter = this.find("[data-mem=filter]");
    const name = filterName(this.filter, this.t);
    filter.setAttribute("aria-label", name);
    filter.dataset.active = String(this.filter !== "all");
    filter.innerHTML = `${glyph("tune", 19)}<span>${name}</span>${glyph("chevron", 13)}`;
    const project = this.find(".mem-project") as HTMLButtonElement;
    const some = this.book && this.overview;
    project.disabled = !some;
    (this.find(".mem-search input") as HTMLInputElement).disabled = !some;
    project.innerHTML = `${glyph(this.project === "personal" ? "person" : "folder", 18)}
      <span>${escape(some ? nameOf(some, this.project, this.t) : this.t("我的记忆", "My memories"))}</span>${glyph("chevron", 14)}`;
    this.root.querySelectorAll<HTMLButtonElement>(".mem-toolbar .icon-button").forEach((b) => b.disabled = !some);
    this.list();
  }

  private list(): void {
    if (this.articles) this.archive.draw(this.articles, this.filter);
    else {
      this.archive.clear();
      if (this.supported && !this.blocked) this.find(".mem-entries").textContent = this.t("正在读取记忆…", "Loading memories…");
    }
  }

  private choose(key: string, related: number | null = null): void {
    this.desk.turn("archive");
    this.returning = null;
    this.archive.reset();
    this.related = related;
    this.filter = "all";
    this.findInput().value = "";
    if (this.project === key) {
      this.articles?.filter("");
      this.draw();
      if (related !== null) this.openRelated();
      return;
    }
    this.project = key;
    this.articles?.dispose();
    this.articles = null;
    this.book = null;
    this.findInput().value = "";
    this.find(".mem-result").textContent = "";
    this.draw();
    this.refresh();
  }

  private openRelated(): void {
    const id = this.related;
    this.related = null;
    const shelf = this.articles;
    const at = shelf?.book.entries.findIndex((entry) => entry.id === id) ?? -1;
    if (!shelf || at < 0) {
      this.desk.message(this.t("这篇记忆已不在档案中。", "This article is no longer in the archive."));
      return;
    }
    this.archive.read(shelf.book.entries[at]!);
  }

  private click(button: HTMLButtonElement, act: string): void {
    const { t, overview: view, book } = this;
    if (act === "reload") return this.reload();
    if (act === "retry-classic") { void this.readClassic(); return; }
    if (act === "classic" && (!this.supported || view?.intake?.used_classic)) {
      void this.switches.run("classic", button, async (enabled) => {
        try {
          await writeHistorySwitch(this.reader.hub, this.reader.account, enabled);
          this.classic = enabled;
          this.find(".mem-classic-error").textContent = "";
          return true;
        } catch (error) {
          this.find(".mem-classic-error").textContent = reason(error, t);
          return false;
        }
      });
      return;
    }
    if (!view) return;
    if (act === "organizer") { this.chat.open(button.dataset.go ?? "personal"); return; }
    if (act === "setup") { this.sheet = setup(this, view); return; }
    if (act === "auto" && view.version !== null) {
      const expected = view.version;
      void this.switches.run("auto", button, async (on) => {
        try { await this.save({ action: "enable", expected, on }); return true; }
        catch (error) { this.problem(reason(error, t)); return false; }
      }, () => this.root.querySelector("[data-mem=auto]"));
      return;
    }
    if (act === "continue" && view.version !== null && view.settings?.import && !this.saving) {
      const expected = view.version;
      const on = !view.settings.on;
      void this.save({ action: "enable", expected, on }).catch((error) => this.problem(reason(error, t)));
      return;
    }
    if (act === "choose-day" || act === "pick-change") {
      const dates = act === "choose-day";
      const pages = this.desk.pages;
      menu.open(button, dates ? t("选择日期", "Choose a date") : t("筛选记录", "Filter activity"),
        dates ? pages.dates(t) : pages.filters(t), key => {
          if (!this.active || !this.root.contains(button)) return;
          if (dates) pages.move("day", Number(key));
          else pages.filter(key);
          this.draw();
        });
      return;
    }
    if (act === "older" || act === "newer" || act === "day") {
      this.desk.pages.move(act, Number(button.dataset.id));
      this.draw();
      return;
    }
    if (act === "chapter") {
      this.desk.turn(button.dataset.go! as Chapter);
      this.draw();
      return;
    }
    if (act === "related") {
      this.choose(button.dataset.go!, Number(button.dataset.id));
      return;
    }
    if (act === "filter") {
      const filters: Filter[] = ["all", "preference", "decision", "lesson", "handoff", "pinned"];
      const labels = filters.map((key) => {
        const count = this.articles ? matches(this.articles, key).length : 0;
        return { act: key, label: `${filterName(key, t)}　${count}`, checked: key === this.filter };
      });
      menu.open(button, t("按分类筛选", "Filter by category"), labels, (key) => {
        this.filter = key as Filter;
        this.archive.reset();
        this.draw();
      });
      return;
    }
    if (act === "run" && view.version !== null && !this.saving) {
      void this.save({ action: "run", expected: view.version }).catch((error) => this.problem(reason(error, t)));
      return;
    }
    if (!book || this.archive.press(button, act)) return;
    const id = Number(button.closest<HTMLElement>("[data-entry]")?.dataset.entry);
    if (act === "project") {
      menu.open(button, t("查看范围", "Scope"), ["personal", ...view.projects.map((p) => p.id)].map((key) => ({
        act: key, label: nameOf(view, key, t), checked: key === this.project,
      })), (key) => this.choose(key));
    } else if (act === "original") {
      const shelf = this.articles;
      const source = shelf?.article?.evidence[Number(button.dataset.at)];
      if (source?.origin?.kind !== "history" || shelf?.selected !== id) return;
      if (!this.api.note) {
        this.problem(t("原文暂不可用。", "The original is unavailable."));
        return;
      }
      this.sheet = showOriginal(book, source, this.api.note, t, () => this.current() && this.articles === shelf);
    } else if (act === "scan") {
      void this.articles?.scan();
    } else if (act === "add") this.sheet = editor(this, book);
    else if (act === "reset") this.choose(this.project);
    else if (act === "entry-menu") this.edit(button, view, book, book.entries.find((e) => e.id === id));
    else if (act === "book-menu") this.edit(button, view, book);
  }

  private edit(button: HTMLElement, view: NamedOverview, book: Collection, entry?: Entry): void {
    const { t } = this;
    const label = entry?.title ?? nameOf(view, book.key, t);
    const items = entry ? [
      { act: "edit", icon: "edit" as const, label: t("修订", "Edit") },
      { act: "delete", icon: "trash" as const, danger: true, label: t("忘记", "Forget") },
    ] : [
      { act: "all", icon: "save" as const, label: t("导出当前记忆", "Export collection") },
      { act: "reload", icon: "regenerate" as const, label: t("刷新", "Refresh") },
      ...(book.entries.length ? [{ act: "clear", icon: "trash" as const, danger: true, label: t("清空当前范围", "Clear collection") }] : []),
    ];
    menu.open(button, label, items, (act) => {
      if (this.book !== book || !this.current()) return;
      if (act === "reload") { this.fresh = true; this.refresh(); }
      if (act === "edit" && entry) {
        const last = this.sheet;
        void this.articles?.open(entry, "edit").then((full) => {
          if (full && this.current() && this.book === book && this.sheet === last) this.sheet = editor(this, book, full);
        });
      }
      if (act === "all") void this.export(book);
      if ((act === "delete" || act === "clear") && book.version !== null) {
        const what: Edit = entry ? { action: "delete", key: book.key, expected: book.version, id: entry.id }
          : { action: "clear", key: book.key, expected: book.version };
        this.cancelQuestion = this.confirm.question({
          title: entry ? t(`忘记「${label}」？`, `Forget “${label}”?`) : t(`清空「${label}」？`, `Clear “${label}”?`),
          what: t("删除的记忆不会再被引用。来源原文会保留。", "These memories will no longer be recalled. Sources are kept."),
          go: t("删除", "Delete"), act: () => this.save(what), done: () => {},
        });
      }
    });
  }

  private async export(book: Collection): Promise<void> {
    const { t } = this;
    const authority = this.authority;
    const current = () => this.current() && this.authority === authority && this.book === book;
    const articles = this.articles;
    if (!articles || articles.book !== book) return;
    try {
      const saved = await exportText(articles.export(), `fastctx-memory-${book.key}.json`);
      if (!current()) return;
      if (saved.kind === "failed") throw new Error(saved.reason);
      if (saved.kind === "saved") this.find(".mem-result").textContent = t("记忆已导出", "Memories exported");
    } catch (error) {
      if (current()) this.problem(reason(error, t));
    }
  }
}
