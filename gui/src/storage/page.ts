import { arrive } from "../app/arrive";
import { AccountChoice } from "../app/profile-account";
import { enProfile, zhProfile } from "../app/profile-words";
import type { Page } from "../app/shell";
import { effect } from "../app/signals";
import { escape } from "../conversation/prose";
import type { Login } from "../world/accounts";
import { storage, type StoragePolicy, type StorageView } from "../world/storage";
import type { Context, Options, Panel } from "./context";
import { listen } from "./live";
import { Overview } from "./overview";
import { Files } from "./files";
import { HistoryList } from "./history";
import { SpacePanel } from "./space";
import { busy, button, dismiss, iconButton, label, language, problem, sayError, sections, usesMemories, type Section, type Words } from "./shared";
import "./storage.css";

/** Save only against the policy shown. A stale editor cannot discard a
 *  choice just made on another device. */
class Account implements Context {
  constructor(
    private readonly page: StoragePage,
    readonly options: Options,
    readonly login: Login,
    public view: StorageView,
    readonly t: Words
  ) {}

  current(): boolean {
    return this.page.session === this;
  }
  request(request: Parameters<typeof storage>[2]) {
    if (!this.current()) throw new Error(this.t("账号已切换", "Account changed"));
    return storage(this.options.ask, this.login, request);
  }
  async change(edit: (policy: StoragePolicy) => void): Promise<void> {
    const policy = structuredClone(this.view.policy);
    edit(policy);
    const entries = new Set(this.view.devices.map((d) => d.id));
    // A removed device can never receive this account's copy again.
    for (const map of [policy.devices, policy.pinned]) {
      for (const key of Object.keys(map)) if (!entries.has(key)) delete map[key];
    }
    const result = await this.request({ action: "save", expected: this.view.version, policy });
    if (result.result !== "settings") throw new Error("unexpected preferences reply");
    if (!this.current()) return;
    this.view = result.view;
    this.page.changed();
  }
  show(tab: Section, computer?: string): void {
    if (this.current()) this.page.open(tab, computer);
  }
  report(message: string, bad = false): void {
    if (this.current()) this.page.report(message, bad);
  }
  error(error: unknown): void {
    this.report(sayError(error, this.t), true);
  }
  async forget(id: string, machine: string) {
    if (!this.current()) throw new Error("the account changed");
    return this.options.forget(id, machine);
  }
}

export class StoragePage implements Page {
  readonly element = document.createElement("div");
  readonly title: string;
  private readonly body: HTMLElement;
  private readonly tabs: HTMLElement;
  private readonly message: HTMLElement;
  private readonly choice: AccountChoice;
  private readonly stop: () => void;
  private readonly t: Words;
  private tab: Section;
  private timer = 0;
  private request = 0;
  private deviceList = "";
  private account: Login | null = null;
  private panel: Panel | null = null;
  private failure: unknown = null;
  private watching: (() => void) | undefined;
  private ready = false;
  private left = false;
  session: Account | null = null;

  constructor(private readonly options: Options) {
    const t = (this.t = language(options.english));
    this.title = options.title;
    this.tab = options.tab;
    this.choice = new AccountChoice(options.english ? enProfile : zhProfile, (login) => this.select(login), options.target);
    const title = `<h1 class="page-title" aria-label="${escape(options.title)}"><span class="stg-full">${escape(options.title)}</span><span class="stg-brief">${t("存储", "Storage")}</span></h1><span data-login></span>`;
    this.element.className = "stg-page";
    this.element.innerHTML = `${options.head(title, iconButton("refresh", t("刷新", "Refresh"), "reread"))}
      <div class="stg-nav">
        <div class="segmented stg-tabs" role="tablist" aria-label="${escape(options.title)}">${sections
          .map(
            (tab) =>
              `<button type="button" class="segment" role="tab" aria-controls="storage-panel" data-tab="${tab}">${label(tab, t)}</button>`
          )
          .join("")}</div>
        <a class="text-button quiet-button stg-sync" href="#/sync">${t("同步状态", "Sync status")}</a>
      </div>
      <div class="stg-body" id="storage-panel" role="tabpanel"></div>
      <div class="stg-message" role="status" hidden></div>`;
    this.body = this.element.querySelector(".stg-body")!;
    this.tabs = this.element.querySelector(".stg-tabs")!;
    this.message = this.element.querySelector(".stg-message")!;
    this.element.querySelector("[data-login]")!.replaceWith(this.choice.element);
    this.element.addEventListener("click", (event) => {
      const target = (event.target as Element).closest<HTMLElement>("[data-tab],[data-stg]");
      if (!target) return;
      const tab = target.dataset.tab as Section;
      if (tab) this.open(tab);
      else if (target.dataset.stg === "refresh" || target.dataset.stg === "retry") void this.refresh(true);
    });
    this.tabs.addEventListener("keydown", (event) => {
      const i = sections.indexOf(this.tab);
      const next =
        event.key === "Home"
          ? sections[0]
          : event.key === "End"
            ? sections.at(-1)
            : event.key === "ArrowRight"
              ? sections[(i + 1) % sections.length]
              : event.key === "ArrowLeft"
                ? sections[(i + sections.length - 1) % sections.length]
                : null;
      if (next) {
        event.preventDefault();
        this.open(next);
        this.tabs.querySelector<HTMLElement>(`[data-tab="${next}"]`)?.focus();
      }
    });
    this.present();
    this.stop = effect(() => {
      const world = options.store.world.get();
      if (!world) return;
      this.choice.draw(world);
      const login = this.choice.chosen();
      const hub = login ? world.accounts.hubs.find((h) => h.hub === login.hub) : undefined;
      const list = login
        ? hub?.members.filter((m) => m.logins.includes(login.account) && (m.home === login.account || m.kind === "phone"))
            .map((m) => [m.name, m.online, m.since, m.direct])
        : [];
      const stamp = JSON.stringify([list ?? [], login && usesMemories(hub, login.account)]);
      const different = stamp !== this.deviceList;
      this.deviceList = stamp;
      if (!this.ready || login !== this.account) {
        this.select(login);
      } else if (login && different) void this.refresh(false);
    });
    window.addEventListener("focus", this.focus);
  }

  private readonly focus = () => {
    if (!document.querySelector("dialog[open]") && !this.left && this.account) void this.refresh(false);
  };

  leave(): void {
    this.stop();
    this.choice.leave();
    this.watching?.();
    this.left = true;
    this.session = null;
    this.panel?.leave();
    this.panel = null;
    dismiss();
    window.removeEventListener("focus", this.focus);
    clearTimeout(this.timer);
  }

  private select(login: Login | null): void {
    this.watching?.();
    this.watching = undefined;
    clearTimeout(this.timer);
    this.message.hidden = true;
    this.message.textContent = "";
    this.element.querySelector('[data-stg="refresh"]')?.removeAttribute("aria-busy");
    this.ready = true;
    this.account = login;
    this.failure = null;
    this.session = null;
    this.present();
    void this.refresh(false);
  }

  private async refresh(reset: boolean): Promise<void> {
    const ticket = ++this.request;
    const login = this.account;
    if (reset && this.panel instanceof SpacePanel) this.panel.refresh();
    if (!login) return;
    const control = this.element.querySelector<HTMLButtonElement>('[data-stg="refresh"]')!;
    control.setAttribute("aria-busy", "true");
    const previous = this.session?.view;
    try {
      const answer = await storage(this.options.ask, login, { action: "settings" });
      if (this.left || ticket !== this.request || this.session?.view !== previous) return;
      if (answer.result !== "settings") throw new Error("unexpected storage settings");
      this.failure = null;
      if (!answer.view.supported) {
        this.watching?.();
        this.watching = undefined;
      }
      if (answer.view.supported && this.options.live && !this.watching) {
        this.watching = listen(
          login,
          false,
          (event) => {
            if (event.kind === "reload" || (event.kind === "preferences" && event.version !== this.session?.view.version))
              void this.refresh(false);
          },
          (error) => this.session?.error(error)
        );
      }
      if (this.session && !reset && this.session.view.supported === answer.view.supported) {
        if (JSON.stringify(this.session.view) !== JSON.stringify(answer.view)) {
          this.session.view = answer.view;
          this.panel?.changed();
        }
        return;
      }
      this.session = new Account(this, this.options, login, answer.view, this.t);
      if (this.panel instanceof SpacePanel) this.panel.account(this.session);
      else this.present();
    } catch (error) {
      if (this.left || ticket !== this.request) return;
      if (this.session && !reset) return this.session.error(error);
      this.session = null;
      this.failure = error;
      if (this.panel instanceof SpacePanel) {
        this.panel.account(null);
        this.report(sayError(error, this.t), true);
      } else this.present();
    } finally {
      if (ticket === this.request) control.removeAttribute("aria-busy");
    }
  }

  report(message: string, bad = false): void {
    clearTimeout(this.timer);
    this.message.classList.toggle("stg-bad", bad);
    this.message.textContent = message;
    this.message.hidden = false;
    this.timer = window.setTimeout(() => (this.message.hidden = true), bad ? 5400 : 2600);
  }

  changed(): void {
    this.panel?.changed();
  }

  open(tab: Section, computer?: string): void {
    if (this.tab === tab) return;
    const forwards = sections.indexOf(tab) > sections.indexOf(this.tab);
    this.tab = tab;
    this.options.showing(tab);
    this.present(computer);
    arrive(this.body, forwards ? "right" : "left");
  }

  private present(computer?: string): void {
    const { t, tab, session } = this;
    this.panel?.leave();
    this.panel = null;
    dismiss();
    for (const choice of this.tabs.querySelectorAll<HTMLElement>("[data-tab]")) {
      const selected = choice.dataset.tab === tab;
      choice.setAttribute("aria-selected", String(selected));
      choice.classList.toggle("chosen", selected);
      choice.tabIndex = selected ? 0 : -1;
    }
    this.body.setAttribute("aria-label", label(tab, t));
    this.element.querySelector<HTMLElement>(".stg-sync")!.hidden = !this.account;
    if (tab === "device" && this.ready) {
      this.panel = new SpacePanel(this.options, session, t, this.report.bind(this));
    } else if (this.failure) {
      this.body.innerHTML = problem(this.failure, t);
    } else if (this.ready && !this.account) {
      this.body.innerHTML = `<section class="stg-empty"><h3>${t("登录后管理账号的文件和历史", "Sign in to manage your files and history")}</h3><a class="text-button" href="#/login">${t("加入网络", "Join a network")}</a>${button("local", label("device", t))}</section>`;
      this.body.querySelector('[data-stg="local"]')!.addEventListener("click", () => this.open("device"));
    } else if (!session) {
      this.body.innerHTML = busy(t);
    } else if (!session.view.supported) {
      this.body.innerHTML = `<section class="stg-empty"><h3>${t("中枢更新后可配置存储", "Update the hub to configure storage")}</h3><p>${t("现有文件仍可从对话中打开。", "Existing files can still be opened in conversations.")}</p></section>`;
    } else {
      switch (tab) {
        case "overview":
          this.panel = new Overview(session);
          break;
        case "files":
          this.panel = new Files(session, computer);
          break;
        case "history":
          this.panel = new HistoryList(session);
          break;
        case "device":
          break;
      }
    }
    if (this.panel) this.body.replaceChildren(this.panel.element);
  }
}
