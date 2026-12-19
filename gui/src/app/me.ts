// The signed-in account, devices that joined it, and access it gives.

import { glyph } from "../conversation/glyphs";
import { escape } from "../conversation/prose";
import { circle, seeded } from "../pen/shapes";
import { loginsOf, type Arrival, type HubAccounts, type Login, type MemberSeen } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import { AccountActions } from "./account-actions";
import { assistKey, grantsOf } from "./account-grants";
import type { ChangeAccount } from "./account-writes";
import type { MachinesWords, AccessWords } from "./account-words";
import { AssistSheet, assistChange, endAssist } from "./assist-sheet";
import { GiveSheet } from "./machine-sheets";
import { editAssistance, editShares } from "./machine-access";
import { codeName, codeRow, codesOf } from "./code-rows";
import { Confirm, Sheet } from "./confirm";
import { redrawKeepingFocus } from "./focus";
import { row } from "./rows";
import { linkSaid } from "./machine-spot";
import type { MeWords } from "./me-words";
import { newPasswordFields, passwordReady, sayPassword } from "./new-password";
import { link } from "./places";
import { isComputer, superOf } from "./reach";
import type { Page } from "./shell";
import { effect } from "./signals";
import type { Store } from "./store";
import { factsByMachine } from "./talk-row";
import { syncRing } from "./sync-draw";

export interface MeOptions {
  store: Store;
  words: MeWords;
  machines: MachinesWords;
  access: AccessWords;
  head(title: string, actions?: string): string;
  /** When, as the front page says it. */
  when(at: Date, now: Date): string;
  /** How long until a moment, short, as the assistance tags say it. */
  short(until: Date, now: Date): string;
  change: ChangeAccount;
  confirm: Confirm;
  /** Says a line for a moment, with the way back where there is one. */
  say(text: string, options?: { undo?: () => void; detail?: string }): void;
}

/** The page's tabs, in their order, and where this device keeps the one
 *  last open. */
const TABS = ["given", "devices", "codes"] as const;
type Tab = (typeof TABS)[number];
const TAB_KEY = "me.tab";
/** A phone's width: the password is its key alone there. */
const narrow = matchMedia("(max-width: 760px)");

function keptTab(): Tab {
  try {
    const kept = localStorage.getItem(TAB_KEY);
    return TABS.find((tab) => tab === kept) ?? "given";
  } catch {
    return "given";
  }
}

export class MePage implements Page {
  readonly element: HTMLElement;
  readonly title: string;
  private readonly top: HTMLElement;
  private readonly tabs: HTMLElement;
  private readonly sheet: HTMLElement;
  private readonly stop: () => void;
  private drawn = "";
  private tab: Tab = keptTab();
  private readonly password = new Sheet("device-sheet password-sheet");
  private readonly actions: AccountActions;
  private assist?: AssistSheet;
  private give?: GiveSheet;
  private cancelEnd?: () => void;
  private rendered: WorldNow | null = null;
  private minute = -1;
  private left = false;

  constructor(private readonly options: MeOptions) {
    const { words } = options;
    this.actions = new AccountActions(options, () => this.redraw());
    this.title = words.title;
    this.element = document.createElement("div");
    this.element.className = "settings-page me-page";
    this.element.innerHTML = `${options.head(`<h1 class="page-title">${escape(words.title)}</h1>`)}<div class="me st-room"><div class="me-top"></div><div class="st-tabs me-tabs page-choices segmented" role="tablist" aria-label="${escape(words.title)}"></div><div class="st-sheet scroller" role="tabpanel"></div></div>`;
    this.top = this.element.querySelector<HTMLElement>(".me-top")!;
    this.tabs = this.element.querySelector<HTMLElement>(".me-tabs")!;
    this.sheet = this.element.querySelector<HTMLElement>(".me .st-sheet")!;
    for (const part of [this.top, this.sheet]) part.addEventListener("click", (event) => this.click(event));
    this.tabs.addEventListener("click", (event) => {
      const tab = (event.target as HTMLElement).closest<HTMLElement>("[data-tab]")?.dataset.tab as Tab | undefined;
      if (tab) this.show(tab);
    });
    // The arrow keys go from tab to tab, as a row of tabs does.
    this.tabs.addEventListener("keydown", (event) => {
      if (event.key !== "ArrowLeft" && event.key !== "ArrowRight") return;
      const shown = [...this.tabs.querySelectorAll<HTMLElement>("[data-tab]")].map((button) => button.dataset.tab as Tab);
      const at = shown.indexOf(this.tab);
      const next = shown[(at + (event.key === "ArrowRight" ? 1 : shown.length - 1)) % shown.length];
      if (!next) return;
      event.preventDefault();
      this.show(next);
      this.tabs.querySelector<HTMLElement>(`[data-tab="${next}"]`)?.focus();
    });
    this.stop = effect(() => this.draw(options.store.world.get(), options.store.clock.get()));
  }

  leave(): void {
    this.left = true;
    this.stop();
    this.password.dismiss();
    this.cancelEnd?.();
    this.assist?.dismiss();
    this.give?.dismiss();
  }

  private loginAt(element: HTMLElement): Login | undefined {
    const at = element.closest<HTMLElement>("[data-hub]");
    return loginsOf(this.options.store.world.peek()?.accounts).find((login) => login.hub === at?.dataset.hub && login.account === at?.dataset.account);
  }

  private hubOf(login: Login): HubAccounts | null {
    return this.options.store.world.peek()?.accounts.hubs.find((hub) => hub.hub === login.hub) ?? null;
  }

  private click(event: Event): void {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-act]");
    if (!button || button.disabled) return;
    const login = this.loginAt(button);
    if (!login) return;
    const { words, confirm, change, store } = this.options;
    const name = button.dataset.name ?? "";
    const refresh = () => void store.refresh();
    switch (button.dataset.act) {
      case "password":
        return this.changePassword(login);
      case "seen":
        return this.actions.seen(login, [name], `device:${name}`);
      case "not-me": {
        const arrival = this.hubOf(login)?.arrivals.find((one) => one.account === login.account && one.name === name);
        if (arrival) this.actions.remove(login, [arrival]);
        return;
      }
      case "remove-device":
        return confirm.ask({ title: words.removeTitle(name), what: words.removeDeviceWhat(name), go: words.removeGo, act: () => change(login, { change: "remove", name, reason: "removed" }, false), done: refresh });
      case "stop-reaching":
        return confirm.ask({
          title: words.stopReachingTitle(name),
          what: words.stopReachingWhat(name),
          go: words.stopReaching,
          act: () => change(login, { change: "stop_acting", machine: name }, false),
          done: refresh,
        });
      case "edit-share":
      case "unshare":
      case "unshare-group": {
        const hub = this.hubOf(login);
        if (!hub) return;
        const { machine, group } = button.dataset;
        const mine = new Set(hub.members.filter((member) => member.home === login.account
          && (group ? member.group === group : member.name === machine)).map((member) => member.name));
        const shares = hub.shares.filter((share) => share.account === name && mine.has(share.machine));
        const label = group ? words.groupOf(group, shares.length) : machine!;
        if (button.dataset.act === "edit-share" && shares.length) {
          this.give ??= new GiveSheet(this.options.access);
          return editShares(this.give, this.options, login, shares.map((one) => one.machine), this.options.access.shareTitle(label));
        }
        return this.actions.takeBack(login, shares, words.sharedLabel(label, name));
      }
      case "edit-assist":
      case "unassist": {
        const assist = this.hubOf(login)?.assists.find((one) => assistKey(one) === button.dataset.assist);
        if (!assist) return;
        if (button.dataset.act === "edit-assist") {
          this.assist ??= new AssistSheet(this.options.access);
          return editAssistance(this.assist, this.options, login, assist.machine, assist.machine, assist.agent, assist.home, assist.account);
        }
        const take = assistChange(assist.machine, assist.agent, assist.home, assist.account, null, assist.grants ?? []);
        this.cancelEnd = endAssist(confirm, this.options.machines, assist.account, assist.grants ?? [], () => change(login, take, false), refresh);
        return;
      }
      case "leave":
        return this.leaveNetwork(login);
      case "accept":
      case "decline":
        return this.actions.respond(login, button.dataset.act === "accept");
      case "revoke": {
        const token = this.hubOf(login)?.tokens?.find((one) => one.key === button.dataset.key);
        if (!token) return;
        const codes = words.codeRows;
        return confirm.ask({
          title: codes.revokeTitle(codeName(token, codes)),
          what: codes.revokeWhat,
          go: codes.revokeGo,
          act: () => change(login, { change: "revoke_token", token: token.key }, false),
          done: refresh,
        });
      }
      case "seen-code":
      case "not-me-code": {
        const code = button.dataset.code ?? "";
        const came = this.byCode(login, code);
        if (button.dataset.act === "seen-code") return this.actions.seen(login, came.map((one) => one.name), `code:${code}`);
        const token = this.hubOf(login)?.tokens?.find((one) => one.key === code);
        return this.actions.remove(login, came, token ? { label: codeName(token, words.codeRows), revoke: token.key } : { label: words.someCode });
      }
    }
  }

  /** The managed machines that came into `login`'s account by `code`, not
   *  yet shown. */
  private byCode(login: Login, code: string): Arrival[] {
    return (this.hubOf(login)?.arrivals ?? []).filter((arrival) => arrival.account === login.account && arrival.code === code);
  }

  private changePassword(login: Login): void {
    const { words, change, say } = this.options;
    const { password: sheet } = this;
    sheet.body.innerHTML = `
      ${sheet.head(words.passwordTitle, words.close)}
      <p class="confirm-what">${escape(words.passwordWhat)}</p>
      ${newPasswordFields(words, { pair: false })}
      <p class="sheet-note" role="alert" hidden></p>
      <footer class="sheet-foot"><span></span><button class="sheet-go" type="submit">${escape(words.passwordGo)}</button></footer>`;
    sheet.body.oninput = () => sayPassword(sheet.body, words, login.account);
    sheet.body.onsubmit = (event) => {
      event.preventDefault();
      if (sheet.busy || !passwordReady(sheet.body, words, login.account)) return;
      const button = sheet.body.querySelector<HTMLButtonElement>(".sheet-go")!;
      const note = sheet.body.querySelector<HTMLElement>(".sheet-note")!;
      const password = sheet.body.querySelector<HTMLInputElement>("[name=password]")!.value;
      sheet.busy = true;
      button.disabled = true;
      button.textContent = words.working;
      note.hidden = true;
      change(login, { change: "set_password", target: login.account, password }).then(
        () => {
          sheet.busy = false;
          sheet.close();
          say(words.passwordDone);
        },
        (error: unknown) => {
          sheet.busy = false;
          button.disabled = false;
          button.textContent = words.passwordGo;
          note.textContent = words.failed(error instanceof Error ? error.message : String(error));
          note.hidden = false;
        },
      );
    };
    sheet.show();
    sheet.body.querySelector<HTMLInputElement>("input")?.focus();
  }

  /** Leaves the network: every account this device has there logs out, the
   *  one this computer is registered under last, so the others are not left
   *  on a machine already gone. A phone logs out. */
  private leaveNetwork(login: Login): void {
    const { words, store, confirm, change } = this.options;
    const world = store.world.peek();
    const hub = this.hubOf(login);
    if (!world || !hub) return;
    const computer = isComputer(world);
    const logins = loginsOf(world.accounts).filter((one) => one.hub === hub.hub);
    const ordered = [...logins.filter((one) => one.account !== hub.home), ...logins.filter((one) => one.account === hub.home)];
    confirm.ask({
      title: computer ? words.leaveTitle(hub.name) : words.logoutTitle(hub.name),
      what: computer ? words.leaveWhat(hub.name, hub.home !== null) : words.logoutWhat(hub.name),
      go: computer ? words.leaveGo : words.logoutGo,
      act: async () => {
        for (const one of ordered) await change(one, { change: "logout" });
      },
      done: () => {
        // A phone in no network any more shows only the way in again.
        void store.refresh().then(() => {
          const left = !computer && !loginsOf(store.world.peek()?.accounts).length;
          location.hash = link(left ? { kind: "login" } : { kind: "agents", machine: null });
        });
      },
    });
  }

  private redraw(): void {
    this.rendered = null;
    this.draw(this.options.store.world.peek(), this.options.store.clock.peek());
  }

  /** Shows `tab`'s sheet, kept on this device for the next time. */
  private show(tab: Tab): void {
    this.tab = tab;
    try {
      localStorage.setItem(TAB_KEY, tab);
    } catch {
      // Kept for this visit only.
    }
    this.redraw();
    this.sheet.scrollTo({ top: 0 });
    const room = this.tabs.parentElement!;
    if (room.scrollTop) room.scrollTop = this.tabs.offsetTop;
  }

  private draw(world: WorldNow | null, now: Date): void {
    if (this.left) return;
    if (!world) {
      this.rendered = null;
      this.drawn = "";
      for (const box of [this.top, this.tabs, this.sheet]) box.replaceChildren();
      return;
    }
    const minute = Math.floor(now.getTime() / 60000);
    if (world === this.rendered && minute === this.minute) return;
    this.rendered = world;
    this.minute = minute;
    const { words } = this.options;
    const logins = loginsOf(world.accounts);
    const hubOf = (login: Login) => world.accounts.hubs.find((one) => one.hub === login.hub);
    const signed = logins.filter((login) => hubOf(login));
    const offered = new Set<Tab>();
    for (const login of signed) {
      const hub = hubOf(login)!;
      offered.add("devices");
      if (hub.tokens?.some((token) => new Date(token.expires) > now)) offered.add("codes");
      const own = new Set(hub.members.filter((member) => member.home === login.account).map((member) => member.name));
      if (hub.shares.some((share) => own.has(share.machine)) || hub.assists.some((assist) => own.has(assist.machine))
        || hub.acting.some((acting) => acting.account === login.account)) offered.add("given");
    }
    const shown = TABS.filter((one) => offered.has(one));
    const tab = offered.has(this.tab) ? this.tab : (shown[0] ?? "devices");
    const top = signed.length
      ? signed.map((login) => this.head(login, hubOf(login)!, world, now)).join("")
      : `<p class="me-none">${escape(words.none)} <a class="text-link" href="${link({ kind: "login" })}">${escape(words.logIn)}</a></p>`;
    // A row of tabs only where there is more than one.
    const tabs =
      shown.length > 1
        ? shown.map((one) => `<button class="st-tab segment${one === tab ? " chosen" : ""}" type="button" role="tab" data-tab="${one}" aria-selected="${one === tab}" tabindex="${one === tab ? 0 : -1}">${escape(words.tabs[one])}</button>`).join("")
        : "";
    const sheet = signed.map((login) => {
      const inside = this.pane(tab, login, hubOf(login)!, world, now);
      if (!inside) return "";
      const named = signed.length > 1 ? `<h3 class="me-login-name">${escape(login.account)}</h3>` : "";
      return `<section class="me-login" data-hub="${escape(login.hub)}" data-account="${escape(login.account)}">${named}${inside}</section>`;
    }).join("");
    const html = `${top}\n${tabs}\n${sheet}`;
    if (html === this.drawn) return;
    this.drawn = html;
    redrawKeepingFocus(this.top, () => {
      this.top.innerHTML = top;
    });
    redrawKeepingFocus(this.tabs, () => {
      this.tabs.innerHTML = tabs;
    });
    this.tabs.hidden = !tabs;
    this.sheet.hidden = !sheet;
    redrawKeepingFocus(this.sheet, () => {
      this.sheet.innerHTML = sheet;
    });
  }

  /** What stays at the top for a login: an ask to become a member, who the
   *  user is, and the devices that came in lately. */
  private head(login: Login, hub: HubAccounts, world: WorldNow, now: Date): string {
    const { words } = this.options;
    const me = hub.accounts.find((account) => account.name === login.account);
    return `<section class="me-login" data-hub="${escape(login.hub)}" data-account="${escape(login.account)}">
      ${me?.promotion ? this.promotion(login, world) : ""}
      ${this.card(login, hub, world)}
      ${me?.level === "visitor" ? `<p class="me-note">${escape(words.visitorGives)}</p>` : ""}
      ${this.arrivals(login, hub.arrivals.filter((arrival) => arrival.account === login.account), hub, world, now)}
    </section>`;
  }

  /** A tab's part for a login, or nothing where it holds nothing; leaving
   *  the network is always on the devices' sheet, last. */
  private pane(tab: Tab, login: Login, hub: HubAccounts, world: WorldNow, now: Date): string {
    const { words } = this.options;
    if (tab === "given") return this.given(login, hub, now) + this.reaching(login, hub, now);
    if (tab === "codes") return this.codes(login, hub, world, now);
    const computer = isComputer(world);
    return `${this.devices(login, hub, world, now)}<div class="me-leave"><button class="text-button danger-text" type="button" data-act="leave">${glyph("logout", 16)}<span>${escape(computer ? words.leave : words.logout)}</span></button></div>`;
  }

  /** Who the user is: a seal with their initial, their name, whether they
   *  are the administrator, the network and how it is reached. */
  private card(login: Login, hub: HubAccounts, world: WorldNow): string {
    const { words, machines } = this.options;
    const me = hub.accounts.find((account) => account.name === login.account);
    const admin = superOf(world, login);
    // How the server is reached, in a word; where and through what, for a
    // pointer resting on it.
    const state = hub.link.kind === "online" ? machines.hubOnline : hub.link.kind === "connecting" ? machines.hubConnecting : machines.hubOff;
    const facts = [
      me ? `<span${me.level === "visitor" ? ` title="${escape(words.visitorNote)}"` : ""}>${escape(words.level[me.level])}</span>` : "",
      `<span>${escape(hub.name)}</span>`,
      // The administrator may use a member's machines, never a visitor's.
      admin && admin !== login.account ? `<span class="me-admin"${me?.level === "visitor" ? "" : ` title="${escape(words.superNote(admin))}"`}>${glyph("shield", 13)}${escape(words.adminIs(admin))}</span>` : "",
      hub.link.kind === "alone" ? "" : `<span class="me-link ${hub.link.kind}" title="${escape(linkSaid(hub.link, machines))}"><i aria-hidden="true"></i>${escape(state)}</span>`,
      this.syncWay(login, hub),
    ].filter(Boolean);
    return `<header class="me-card">
      <span class="me-seal" aria-hidden="true">${seal(login.account)}</span>
      <div class="me-who"><h2 class="me-name">${escape(login.account)}</h2><p class="me-facts">${facts.join("")}</p></div>
      <button class="text-button quiet-button me-password" type="button" data-act="password" aria-label="${escape(words.changePassword)}"${narrow.matches ? ` title="${escape(words.changePassword)}"` : ""}>${glyph("key", 16)}<span>${escape(words.changePassword)}</span></button>
    </header>`;
  }

  /** The way to how the user's devices stand in syncing: the small ring of
   *  how many are caught up, as the hub last sampled them. */
  private syncWay(login: Login, hub: HubAccounts): string {
    const { words } = this.options;
    if (hub.link.kind === "alone") return "";
    const sampled = hub.synced?.find((one) => one.account === login.account);
    const said = sampled ? words.sync(sampled.synced, sampled.devices) : words.syncPlain;
    const ring = sampled ? syncRing(sampled.synced, sampled.devices, 14, `me-sync:${login.hub}`) : "";
    return `<span><a class="me-sync" href="${link({ kind: "sync" })}">${ring}${escape(said)}</a></span>`;
  }

  /** The administrator asks a visitor to become a member: what it means,
   *  and the two answers, first on the page. */
  private promotion(login: Login, world: WorldNow): string {
    const { words } = this.options;
    const admin = superOf(world, login) ?? "";
    const pending = this.actions.busy(login, "role") ? ' disabled aria-busy="true"' : "";
    return `<div class="me-promotion" role="alert">
      <div class="me-promotion-text"><b>${escape(words.promotionTitle(admin))}</b><span>${escape(words.promotionWhat)}</span></div>
      <div class="me-promotion-acts"><button class="text-button quiet-button" type="button" data-act="decline"${pending}>${escape(words.decline)}</button><button class="sheet-go" type="button" data-act="accept"${pending}>${escape(words.accept)}</button></div>
    </div>`;
  }

  /** The codes that still let devices into this account, of every way in,
   *  and for the administrator every account's: each with how many came
   *  in, until when, and a way to revoke it (`code-rows`). */
  private codes(login: Login, hub: HubAccounts, world: WorldNow, now: Date): string {
    const { words, when } = this.options;
    const codes = codesOf(hub, login, now);
    if (!codes.length) return "";
    const rows = codes.map((token) => codeRow(token, login, world.accounts.machine, words.codeRows, (at) => when(at, now)));
    return `<ul class="me-rows">${rows.join("")}</ul>`;
  }

  private arrivals(login: Login, all: Arrival[], hub: HubAccounts, world: WorldNow, now: Date): string {
    if (!all.length) return "";
    const { words, when } = this.options;
    const facts = factsByMachine(world);
    // Managed machines that came in by one code are one line: a code given
    // out lets a batch in.
    const codes = new Map<string, Arrival[]>();
    for (const arrival of all) {
      if (!arrival.code) continue;
      if (!codes.has(arrival.code)) codes.set(arrival.code, []);
      codes.get(arrival.code)!.push(arrival);
    }
    const batches = [...codes].map(([code, came]) => {
      const attrs = this.actions.busy(login, `code:${code}`) ? ' disabled aria-busy="true"' : "";
      const last = came.reduce((late, arrival) => (arrival.noticed_at > late ? arrival.noticed_at : late), came[0]!.noticed_at);
      const token = hub.tokens?.find((one) => one.key === code);
      const named = token ? codeName(token, words.codeRows) : words.someCode;
      return `<li class="me-arrival">${glyph("machine", 16)}<span class="me-arrival-text" title="${escape(came.map((arrival) => arrival.name).join(words.separator))}">${escape(words.arrivedByCode(named, came.length, when(new Date(last), now)))}</span><span class="me-arrival-acts"><button class="text-button quiet-button" type="button" data-act="seen-code" data-code="${escape(code)}"${attrs}>${escape(words.me)}</button><button class="text-button quiet-button danger" type="button" data-act="not-me-code" data-code="${escape(code)}"${attrs}>${escape(words.notMe)}</button></span></li>`;
    });
    const arrivals = all.filter((arrival) => !arrival.code);
    return `<ul class="me-arrivals" aria-live="polite">${batches.join("")}${arrivals
      .map((arrival) => {
        const attrs = this.actions.busy(login, `device:${arrival.name}`) ? ' disabled aria-busy="true"' : "";
        const form = arrival.device ? undefined : facts.get(arrival.name)?.form;
        const kind = form ? words.forms[form] : words.kinds[arrival.device ? "phone" : "computer"];
        return `<li class="me-arrival">${glyph(arrival.device ? "phone" : "machine", 16)}<span class="me-arrival-text">${escape(words.arrived(kind, arrival.name, when(new Date(arrival.noticed_at), now)))}</span><span class="me-arrival-acts"><button class="text-button quiet-button" type="button" data-act="seen" data-name="${escape(arrival.name)}"${attrs}>${escape(words.me)}</button><button class="text-button quiet-button danger" type="button" data-act="not-me" data-name="${escape(arrival.name)}"${attrs}>${escape(words.notMe)}</button></span></li>`;
      })
      .join("")}</ul>`;
  }

  private given(login: Login, hub: HubAccounts, now: Date): string {
    const { words, short } = this.options;
    const rows = grantsOf(hub, login.account, words, (until) => short(until, now), (key) => this.actions.busy(login, key));
    return rows ? part(words.given, "", rows) : "";
  }

  private reaching(login: Login, hub: HubAccounts, now: Date): string {
    const { words, when } = this.options;
    const reaching = hub.acting.filter((acting) => acting.account === login.account);
    if (!reaching.length) return "";
    const rows = reaching.map((acting) => {
      const owner = hub.members.find((member) => member.name === acting.machine)?.home ?? null;
      return row(
        glyph("shield", 16),
        escape(words.reachingLine(acting.machine, owner)),
        "",
        "",
        `<button class="text-button quiet-button" type="button" data-act="stop-reaching" data-name="${escape(acting.machine)}">${escape(words.stopReaching)}</button>`,
        "",
        words.reachingSince(when(new Date(acting.since), now)),
      );
    });
    return part(words.reaching, words.reachingWhat, `<ul class="me-rows">${rows.join("")}</ul>`);
  }

  /** The phones, and any web AI, logged in to the account; a computer
   *  logged in is a machine, on the drawing. */
  private devices(login: Login, hub: HubAccounts, world: WorldNow, now: Date): string {
    const { words, when } = this.options;
    const devices = hub.members.filter((member) => member.kind !== "computer" && member.logins.includes(login.account));
    if (!devices.length) return "";
    const rows = devices.map((device: MemberSeen) => {
      const here = device.name === world.accounts.machine;
      const state = device.online ? words.onlineNow : device.since ? words.lastSeen(when(new Date(device.since), now)) : words.neverSeen;
      return row(
        glyph(device.kind === "phone" ? "phone" : "web", 16),
        `${escape(device.name)}${here ? `<span class="tag">${escape(words.thisOne)}</span>` : ""}`,
        escape([words.since(when(new Date(device.added), now)), state].join(" ")),
        "",
        here ? "" : `<button class="text-button quiet-button" type="button" data-act="remove-device" data-name="${escape(device.name)}">${escape(words.removeDevice)}</button>`,
        device.online ? " online" : "",
      );
    });
    return part(words.devices(devices.some((device) => device.kind === "web")), "", `<ul class="me-rows">${rows.join("")}</ul>`);
  }
}

/** A part of the page: a quiet head ruled across, and what it holds. */
function part(title: string, what: string, body: string): string {
  return `<section class="me-part"><h3 class="picker-title"${what ? ` title="${escape(what)}"` : ""}>${escape(title)}</h3>${body}</section>`;
}

/** A seal for the user: a ring drawn by hand round the first letter of
 *  their name. */
function seal(account: string): string {
  const ring = circle([24, 24], 20, 1.6, seeded(`seal:${account}`));
  return `<svg viewBox="0 0 48 48" width="48" height="48"><path class="me-seal-ring" d="${ring}"/><text x="24" y="30.5" text-anchor="middle">${escape(account.slice(0, 1).toUpperCase())}</text></svg>`;
}
