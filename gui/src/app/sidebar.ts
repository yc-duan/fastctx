// The sidebar: the places of the World, always at hand, so who is working
// can be seen from any page (`world-gui.md`, 界面的结构). At its top, the
// network shown, by its server's name (this computer's own name while it is
// in none); pressed, every network this device is in, the way to make a new
// one or join one, and each one's management. Then the places, each a line
// with its mark: the agents first, the activity and the machines. While the
// workbench is open (`world-layers.md`), its places follow as a group of
// their own: a new conversation, the front page and the projects, then each
// project, its name and its folder both opening and closing
// on its conversations (the rest from its "⋯"), and the conversations in
// no project, most recent first; a conversation is listed as long as it is not archived,
// whether its agent's process runs or not, and the archived ones are in
// away at the end. Each conversation's "⋯" (a long press on a touch screen)
// moves, renames, archives or deletes it (`talk-menu.ts`). Logged in to more
// than one account of the network, the projects and conversations come
// account by account, each only what that account may use. The account and
// the settings are at its foot.

import { syncedOf } from "../world/sync";
import { inEditor } from "../world/editor";
import { syncRing } from "./sync-draw";
import { glyph } from "../conversation/glyphs";
import { HISTORY } from "./preview";
import { keptSettings, settingsTabOf } from "./talk-settings";
import { dropZones, followDrags } from "./sidebar-drag";
import "./sidebar-drag.css";
import { ActsMenu, type MenuAct, type MenuEntry } from "./acts-menu";
import { Popover } from "../conversation/popover";
import { escape } from "../conversation/prose";
import { workbenchShown } from "./workbench-shown";
import { networksOf, shownNetwork } from "./network";
import { redrawKeepingFocus } from "./focus";
import { loginsOf, type Login } from "../world/accounts";
import { inShell, restartLocalService, retryNow, type WorldNow } from "../world/bridge";
import { onPhone } from "./phone";
import type { MachineFacts, ResidentNow } from "../world/world";
import type { Place } from "./places";
import { link } from "./places";
import { assistantsOf, isComputer, loginLabel, machinesOf } from "./reach";
import { Folders, sections, type Folder } from "./sidebar-groups";
import { SidebarTeams } from "./sidebar-teams";
import { PinnedShelf, splitPins } from "./sidebar-pins";
import { TeamShelf } from "./team-shelf";
import "./sidebar-layout.css";
import { effect, type Signal } from "./signals";
import type { Store } from "./store";
import type { TalkActs } from "./talk-acts";
import type { TalkMenu } from "./talk-menu";
import type { TalkMenuWords } from "./talk-menu-words";
import { assistedBy, isUnreached } from "./store";
import { requestsOf } from "../home/model";
import { TalkList } from "./talk-list";
import { factsByMachine, keepWriting, talkRow, talksOf } from "./talk-row";
import type { ShellWords } from "./words";
import type { Offered } from "./updates";
import type { UpdateWords } from "./update-words";
import { onHeld } from "./press";
import { morph } from "./morph";

export interface SidebarOptions {
  store: Store;
  words: ShellWords;
  /** The place shown now. */
  place(): Place;
  newTalk(): void;
  /** A new project, in the account whose part of the sidebar it was
   *  asked from. */
  newProject(login: Login | null): void;
  fold(): void;
  find(): void;
  acts: TalkActs;
  menu: TalkMenu;
  menuWords: TalkMenuWords;
  /** A new version of the application, offered above the foot. */
  updates?: { offered: Signal<Offered | null>; open(): void; words: UpdateWords } | undefined;
  /** What is done to a project from its "⋯": a new conversation in it, its
   *  record; then sharing it and handing it on, where the reader may. */
  projects?: ProjectMenuOptions | undefined;
}

export interface ProjectMenuOptions {
  newTalk(town: string): void;
  edit(town: string): void;
  /** Sharing and handing on, as the project's own page offers them. */
  acts(town: string): MenuAct[];
  run(act: string, town: string, name: string): void;
}

/** An answer usually comes within a second and is asked for every two;
 *  after this many seconds without one, the sidebar says so. */
const SLOW = 5;

/** How many conversations a project, or the conversations in none, show
 *  before the rest are behind "all": enough for a day's work, few enough
 *  that the projects below stay in sight. */
const SHOWN = 6;

/** How long a project's folder takes to open or close: no redraw cuts it
 *  short meanwhile. A little over the motion's own `--expand`. */
const FOLDING_MS = 560;

export class Sidebar {
  readonly element: HTMLElement;
  private readonly list: HTMLElement;
  private readonly foot: HTMLElement;
  private readonly switcher: HTMLButtonElement;
  private readonly networks: HTMLElement;
  private readonly popover: Popover;
  private drawn = "";
  private readonly folders = new Folders();
  private readonly pinned = new PinnedShelf();
  private readonly teams: SidebarTeams;
  private readonly shelf: TeamShelf;
  private beforeTeam = 0;
  private selection = "";
  private frame = 0;
  private collection: {
    world: WorldNow | null;
    revision: number;
    rows: ResidentNow[];
    pinned: ResidentNow[][];
    sections: ReturnType<typeof sections>;
  } | null = null;
  /** The local service being started anew: `""` while asked, why it failed
   *  after, `null` otherwise. */
  private restarting: string | null = null;
  /** The conversations' menus, presses and renaming. */
  private readonly talkList: TalkList;
  /** A project's "⋯". */
  private readonly projectMenu = new ActsMenu();
  /** Until when a folder opens or closes: drawing waits for it. */
  private folding = 0;
  private foldingTimer = 0;

  constructor(private readonly options: SidebarOptions) {
    const { words } = options;
    this.teams = new SidebarTeams(words);
    this.element = document.createElement("nav");
    this.element.className = "sidebar";
    this.element.setAttribute("aria-label", words.app);
    this.element.innerHTML = `
      <div class="sidebar-head">
        <button class="network-switch" type="button" aria-haspopup="menu">${mark()}<span class="network-name"></span>${glyph("chevron", 14)}</button>
        <button class="icon-button sidebar-search" type="button" aria-label="${escape(words.search)}"${inEditor() ? "" : ' aria-keyshortcuts="Control+k Meta+k"'} title="${escape(words.search)}${inEditor() ? "" : " Ctrl+K"}">${glyph("search", 18)}</button>
        <button class="icon-button sidebar-fold" type="button" aria-label="${escape(words.foldSidebar)}" title="${escape(words.foldSidebar)}${inEditor() ? "" : " Ctrl+B"}">${glyph("sidebar", 18)}</button>
        <div class="network-pop" role="menu" aria-label="${escape(words.networks)}" hidden></div>
      </div>
      <div class="sidebar-places"></div>
      <div class="sidebar-update" hidden></div>
      ${dropZones(options.menuWords)}
      <div class="sidebar-foot"></div>`;
    this.list = this.element.querySelector<HTMLElement>(".sidebar-places")!;
    this.shelf = new TeamShelf(options, () => this.backFromTeam());
    this.list.after(this.shelf.element);
    this.foot = this.element.querySelector<HTMLElement>(".sidebar-foot")!;
    this.switcher = this.element.querySelector<HTMLButtonElement>(".network-switch")!;
    this.networks = this.element.querySelector<HTMLElement>(".network-pop")!;
    this.popover = new Popover(this.networks, this.switcher);
    this.switcher.addEventListener("click", () => {
      if (!this.popover.open) this.drawNetworks();
      this.popover.toggle();
    });
    this.networks.addEventListener("click", (event) => {
      const target = event.target as HTMLElement;
      const pick = target.closest<HTMLElement>("[data-network]");
      if (pick) {
        options.store.showNetwork(pick.dataset.network!);
        this.popover.hide();
        this.drawn = "";
        this.draw();
        return;
      }
      // A link in it goes where it says, and the list folds away.
      if (target.closest("a")) this.popover.hide();
    });
    this.element.querySelector(".sidebar-search")!.addEventListener("click", () => options.find());
    this.list.addEventListener("click", (event) => {
      const clicked = event.target as HTMLElement;
      if (clicked.closest("[data-new-talk]")) options.newTalk();
      if (clicked.closest("[data-reconnect]")) {
        void retryNow(true).catch((error: unknown) => console.error("reconnecting", error));
      }
      if (clicked.closest("[data-restart-service]") && this.restarting !== "") this.restartService();
    });
    const updates = options.updates;
    if (updates) {
      const bar = this.element.querySelector<HTMLElement>(".sidebar-update")!;
      bar.addEventListener("click", (event) => {
        if ((event.target as HTMLElement).closest("button")) updates.open();
      });
      effect(() => drawUpdate(bar, updates.offered.get(), updates.words));
    }
    this.element.querySelector(".sidebar-fold")!.addEventListener("click", () => options.fold());
    // A conversation carried from the list moves, is archived or deleted
    // within the sidebar, or opens beside the one shown.
    followDrags({
      sidebar: this.element,
      words: options.menuWords,
      find: (resident, machine) => {
        const { listed, archived } = talksOf(options.store.world.peek(), options.acts);
        return [...listed, ...archived].find((r) => r.about.id === resident && r.about.machine === machine) ?? null;
      },
      acts: options.acts,
      askDelete: (r) => options.menu.askDelete(r),
    });
    this.talkList = new TalkList(this.list, {
      acts: options.acts,
      menu: options.menu,
      menuWords: options.menuWords,
      reachable: (r) => !isUnreached(this.options.store.world.peek(), r),
      redraw: () => {
        this.drawn = "";
        this.draw();
      },
    });
    this.list.addEventListener("click", (event) => {
      if (this.pinned.press(event.target as HTMLElement) || this.teams.press(event.target as HTMLElement)) {
        event.preventDefault();
        this.draw();
        return;
      }
      const add = (event.target as HTMLElement).closest<HTMLElement>("[data-new-project]");
      if (add) {
        const group = add.dataset.newProject;
        options.newProject(loginsOf(options.store.world.peek()?.accounts).find((login) => `${login.hub}/${login.account}` === group) ?? null);
        return;
      }
      const more = (event.target as HTMLElement).closest<HTMLElement>("[data-project-more]");
      if (more) {
        this.openProjectMenu(more);
        return;
      }
      const toggle = (event.target as HTMLElement).closest<HTMLElement>("[data-fold]");
      if (!toggle) return;
      event.preventDefault();
      const key = toggle.dataset.fold!;
      const open = this.folders.toggle(key);
      // A project's folder opens and closes where it is, its conversations
      // sliding in and out under it; the rest of the list is drawn again.
      const place = toggle.closest<HTMLElement>(".project-place");
      if (place && this.foldInPlace(place, open)) return;
      this.drawn = "";
      this.draw();
    });
    // A project held on a touch screen, or pressed with the right button,
    // opens its "⋯" too.
    onHeld(this.list, ".project-row", (row) => {
      const more = row.querySelector<HTMLElement>("[data-project-more]");
      if (!more) return false;
      this.openProjectMenu(more);
    });
    effect(() => {
      options.store.world.get();
      options.acts.changed.get();
      workbenchShown.on.get();
      options.store.trouble.get();
      options.store.clock.get();
      options.store.unanswered.get();
      this.draw();
    });
  }

  /** Draws again, as when the place shown changed. */
  draw(): void {
    // A name being typed is kept until it is done.
    if (this.talkList.held || this.shelf.held) return;
    // A folder opening or closing is not cut short; the list is drawn as
    // it stands once it has.
    const wait = this.folding - performance.now();
    if (wait > 0) {
      clearTimeout(this.foldingTimer);
      this.foldingTimer = window.setTimeout(() => this.draw(), wait);
      return;
    }
    const html = this.compose();
    if (this.shelf.open || html === this.drawn) return;
    this.drawn = html;
    const atEnd = this.list.scrollTop > 0 && this.list.scrollHeight - this.list.clientHeight - this.list.scrollTop < 1;
    redrawKeepingFocus(this.list, () => {
      morph(this.list, html);
    });
    keepWriting(this.list);
    const selected = this.list.querySelector<HTMLElement>('[aria-current="page"],.project-link.current,.talk-all.current');
    const key = selected?.getAttribute("href") ?? selected?.dataset.fold ?? (selected ? "new" : "");
    if (key !== this.selection) {
      this.selection = key;
      if (selected) this.reveal();
    } else if (atEnd) {
      this.list.scrollTop = this.list.scrollHeight;
    }
  }

  /** Bring the current row into view on navigation, never as a result of
   *  a status tick. Only the sidebar is allowed to move. */
  reveal(): void {
    cancelAnimationFrame(this.frame);
    if (this.shelf.open) return this.shelf.reveal();
    this.frame = requestAnimationFrame(() => {
      const selected = this.list.querySelector<HTMLElement>('[aria-current="page"],.project-link.current,.talk-all.current');
      if (!selected || this.element.closest("[inert]")) return;
      const target = selected.closest(".project-place.shut")?.querySelector(".project-row") ?? selected;
      const row = target.getBoundingClientRect();
      const list = this.list.getBoundingClientRect();
      if (row.height && (row.top < list.top || row.bottom > list.bottom)) {
        const gap = Math.min(20, list.height / 8);
        this.list.scrollTop += row.top < list.top ? row.top - list.top - gap : row.bottom - list.bottom + gap;
      }
    });
  }

  private backFromTeam(): void {
    const id = this.teams.close();
    this.draw();
    const button = id && this.list.querySelector<HTMLButtonElement>(`.team-toggle[data-team="${CSS.escape(id)}"]`);
    if (button) {
      button.focus({ preventScroll: true });
      const box = button.getBoundingClientRect();
      const port = this.list.getBoundingClientRect();
      if (box.bottom <= port.top || box.top >= port.bottom) this.list.scrollTop += box.top - port.top - port.height / 3;
    }
  }

  /** What the sidebar says while the local service cannot be followed, with
   *  the ways to try again: on a computer, starting its node anew too. */
  private serviceTrouble(): string {
    const { store, words } = this.options;
    const trouble = store.trouble.peek();
    const slow = store.unanswered.peek() >= SLOW;
    if (!trouble && !slow && !this.restarting) {
      const hub = store.world.peek()?.accounts.hubs[0];
      if (!store.live || hub?.link.kind !== "connecting") return "";
      if (!hub.link.last_error && store.clock.peek().getTime() - Date.parse(hub.link.since) < SLOW * 1000) return "";
      return `<p class="sidebar-trouble" role="status" title="${escape(hub.link.last_error ?? "")}">${escape(words.connectingHub(hub.name))}</p>
        <div class="sidebar-trouble-acts"><button type="button" class="sidebar-trouble-act" data-reconnect>${escape(words.reconnect)}</button></div>`;
    }
    const asked = this.restarting === "";
    const restart = inShell() && !onPhone()
      ? `<button type="button" class="sidebar-trouble-act" data-restart-service${asked ? " disabled" : ""}>${escape(asked ? words.restartingService : words.restartService)}</button>`
      : "";
    return `${trouble ? `<p class="sidebar-trouble" title="${escape(trouble)}">${escape(words.unreachable)}</p>` : ""}
      ${slow ? `<p class="sidebar-trouble" role="status">${escape(words.unanswered(store.unanswered.peek()))}</p>` : ""}
      ${this.restarting ? `<p class="sidebar-trouble" role="alert">${escape(words.restartServiceFailed(this.restarting))}</p>` : ""}
      <div class="sidebar-trouble-acts"><button type="button" class="sidebar-trouble-act" data-reconnect>${escape(words.reconnect)}</button>${restart}</div>`;
  }

  /** Asks the local service to start its node anew, then follows the World
   *  again as soon as it answers. */
  private restartService(): void {
    this.restarting = "";
    this.drawn = "";
    this.draw();
    restartLocalService()
      .then(
        () => {
          this.restarting = null;
          void retryNow().catch(() => {});
        },
        (error: unknown) => {
          this.restarting = String(error);
        },
      )
      .finally(() => {
        this.drawn = "";
        this.draw();
      });
  }

  /** The list as things now stand, and everything around it brought up to
   *  date: the switcher, the new conversation's line, the foot. */
  private compose(): string {
    const { store, words } = this.options;
    const world = store.world.peek();
    const place = this.options.place();
    const now = store.clock.peek();
    // The new conversation outside any project is a place of the
    // workbench's, among its others.
    const talking = workbenchShown.on.peek();
    this.drawSwitcher();
    const network = shownNetwork(store.whole.peek()) ?? "local";
    this.folders.select(network);
    const pins = this.options.acts.pins;
    if (pins.select(network, loginsOf(world?.accounts).map((login) => login.account))) this.collection = null;
    const beginning = place.kind === "new" && place.town === null;
    // The clock changes busy labels, not membership, sorting or grouping.
    const revision = this.options.acts.changed.peek();
    if (!talking) {
      if (this.collection) this.talkList.drawing([]);
      this.collection = null;
    } else if (!this.collection || this.collection.world !== world || this.collection.revision !== revision) {
      const rows = talksOf(world, this.options.acts).listed;
      this.talkList.drawing(rows);
      const { pinned, ordinary } = splitPins(world, rows, pins);
      this.collection = { world, revision, rows, pinned, sections: sections(world, ordinary) };
    }
    const facts = talking ? factsByMachine(world) : new Map<string, MachineFacts>();
    const waiting = talking ? requestsOf(world).length : 0;

    const machines = !!world && machinesOf(world).length > 0;
    // Agents of others assisting the user show on the agents page too.
    const assisted = assistantsOf(world).length > 0;
    const loggedIn = loginsOf(world?.accounts).length > 0;
    const at = (kinds: Place["kind"][]) => (kinds.includes(place.kind) ? " current" : "");
    const label = (name: string, brief = name) =>
      name === brief ? `<span class="place-name">${escape(name)}</span>` :
        `<span class="place-name"><span class="place-full">${escape(name)}</span><span class="place-brief">${escape(brief)}</span></span>`;
    const top = (href: string, current: string, mark: string, name: string, extra = "", brief = name) =>
      `<a class="place home${current}" href="${href}"${current.includes("current") ? ' aria-current="page"' : ""}${brief !== name ? ` aria-label="${escape(name)}"` : ""}><span class="place-mark">${mark}</span>${label(name, brief)}${extra}</a>`;
    // The conversations' settings are the workbench's: they reach no agent
    // that is only connected (`./talk-settings`).
    const settings = settingsTabOf(place) !== null;
    const agentsAt = settings ? "" : at(["agents", "usage"]);
    // The agents come first: connecting them is what the interface is for
    // (`world-gui.md`, 界面的结构).
    const bench = talking
      ? `<section class="sidebar-group side-bench"><h2 class="side-group-title">${escape(words.workbench)}</h2><div class="side-places">
          <button class="place home side-begin${beginning ? " current" : ""}" type="button" data-new-talk aria-label="${escape(words.newTalk)}"${inEditor() ? "" : ' aria-keyshortcuts="Control+n Meta+n"'}${beginning ? ' aria-current="page"' : ""}><span class="place-mark">${glyph("plus", 18)}</span>${label(words.newTalk, words.brief.newTalk)}${inEditor() ? "" : "<kbd>Ctrl N</kbd>"}</button>
          ${top(link({ kind: "home" }), at(["home"]), knotMark(), words.world, waiting ? `<span class="count waiting"><span class="spoken">${escape(words.waiting)}</span>${waiting}</span>` : "")}
          ${top(link({ kind: "projects" }), at(["projects"]), glyph("folder", 18), words.allProjects)}
          ${HISTORY && loggedIn ? top(link({ kind: "feature", feature: "history" }), place.kind === "feature" && place.feature === "history" ? " current" : "", glyph("journal", 18), words.memory) : ""}
          ${loggedIn ? top(link(keptSettings()), settings ? " current" : "", glyph("settings", 18), words.talkSettings, "", words.brief.talkSettings) : ""}
        </div></section>`
      : "";
    const places = `<div class="side-places">
        ${machines || assisted || !talking ? top(link({ kind: "agents", machine: null }), agentsAt, glyph("agents", 18), words.agents) : ""}
        ${top(link({ kind: "activity" }), at(["activity"]), glyph("history", 18), words.activity)}
        ${machines ? top(link({ kind: "machines" }), at(["machines", "machine"]), glyph("machine", 18), words.machines) : ""}
        ${top(link({ kind: "storage" }), at(["storage"]), glyph("disk", 18), words.storage, "", words.brief.storage)}
      </div>
      ${bench}
      ${this.serviceTrouble()}`;

    // A project's document read from one of its conversations keeps that
    // conversation marked, as the way back leads there.
    const marked: Place = place.kind === "history" && place.from ? { kind: "talk", address: place.from } : place;
    this.teams.select(network, marked);
    // Logged in to more than one account, the sidebar is the World as each
    // of them sees it, one after another; with one, it is that account's.
    const body = (this.collection?.sections ?? []).map(({ group, folders, outside, asking }) => {
      const login = group?.login;
      const key = login ? `${login.hub}/${login.account}` : null;
      const shut = !!key && this.folders.has(`group:${key}`);
      const rows = shut ? "" : this.projects(folders, marked, now, facts, key) + this.loose(outside, marked, now, facts, key);
      if (!login || !key) return rows;
      return `<section class="sidebar-account${shut ? " shut" : ""}">
        <h2 class="side-account-title"><button class="side-account-fold${shut && asking ? " asking" : ""}" type="button" data-fold="group:${escape(key)}" aria-expanded="${!shut}" aria-label="${escape(words.groupOf(loginLabel(login)))}">${glyph("chevron", 14)}<span class="side-account-name">${escape(login.hubName)}<span class="side-account-sep"></span>${escape(login.account)}</span></button></h2>
        ${shut ? "" : `<div class="side-account-body">${rows}</div>`}
      </section>`;
    }).join("");

    const pinned = this.pinned.show(this.collection?.pinned ?? [], marked, this.options.menuWords, (group) =>
      this.teams.rows(world, group, "pins", 1, (row) =>
        talkRow(world, row, marked, now, facts, words, this.talkList.rowActs(row), assistedBy(world, row))).html);
    this.drawFoot(world, place);
    const browsing = this.teams.directory;
    if (browsing && this.shelf.show(browsing, this.teams.member, marked, facts)) {
      if (!this.list.hidden) {
        this.beforeTeam = this.list.scrollTop;
        this.list.hidden = true;
      }
    } else {
      this.teams.close();
      if (this.list.hidden) {
        this.shelf.hide();
        this.list.hidden = false;
        this.list.scrollTop = this.beforeTeam;
      }
    }
    return places + pinned + body;
  }

  /** The network shown, by name: its server's, or this computer's own while
   *  it is in none. In none, the name is only a name, opening nothing: the
   *  network begins on the machines page (`world-gui.md`, 界面的结构). */
  private drawSwitcher(): void {
    const { store, words } = this.options;
    const whole = store.whole.peek();
    const networks = networksOf(whole);
    const shown = shownNetwork(whole);
    const network = networks.find((one) => one.hub === shown);
    const name = network?.name ?? (whole && isComputer(whole) ? whole.here : words.app);
    const label = this.switcher.querySelector(".network-name")!;
    if (label.textContent !== name) label.textContent = name;
    const alone = networks.length === 0;
    this.switcher.disabled = alone;
    this.switcher.classList.toggle("alone", alone);
    if (alone) {
      this.popover.hide();
      this.switcher.removeAttribute("aria-haspopup");
      this.switcher.removeAttribute("title");
    } else {
      this.switcher.setAttribute("aria-haspopup", "menu");
      this.switcher.title = words.networks;
    }
  }

  /** Every network this device is in, the one shown checked; then the
   *  ways into another. The people and machines of one are on its drawing,
   *  the user's own things on 「我」. */
  private drawNetworks(): void {
    const { store, words } = this.options;
    const whole = store.whole.peek();
    const shown = shownNetwork(whole);
    const rows = networksOf(whole)
      .map(
        (network) => `<li class="network-row">
          <button class="network-pick${network.hub === shown ? " current" : ""}" type="button" role="menuitemradio" aria-checked="${network.hub === shown}" data-network="${escape(network.hub)}">
            <span class="network-dot${network.online ? " online" : ""}" aria-hidden="true"></span>
            <span class="network-row-text"><span class="network-row-name">${escape(network.name)}</span><span class="network-row-note">${escape(network.admin ? words.admin : words.member)} ${escape(words.machinesCount(network.machines))}</span></span>
            ${network.hub === shown ? glyph("check", 14) : ""}
          </button>
        </li>`,
      )
      .join("");
    const computer = !whole || isComputer(whole);
    this.networks.innerHTML = `${rows ? `<ul class="network-rows">${rows}</ul>` : ""}
      <div class="network-ways">
        <a class="network-way" href="${link({ kind: "login", way: "join" })}" role="menuitem">${glyph("link", 16)}<span>${escape(rows ? words.joinAnother : words.joinNetwork)}</span></a>
        ${computer ? `<a class="network-way" href="${link({ kind: "login", way: "new" })}" role="menuitem">${glyph("plus", 16)}<span>${escape(words.newNetwork)}</span></a>` : ""}
      </div>`;
  }

  /** Where the foot is on the screen, while the sidebar shows whole. */
  footBox(): DOMRect | null {
    const box = this.foot.getBoundingClientRect();
    return box.width > 0 && box.left >= 0 && box.right <= innerWidth ? box : null;
  }

  /** The foot: the user, by their name in the network shown, marked when a
   *  device came into their account; and the settings. */
  private drawFoot(world: WorldNow | null, place: Place): void {
    const { words } = this.options;
    // Managed machines that came in by one code are one thing to see.
    const arrivals = (world?.accounts.hubs ?? []).reduce((n, hub) => n + new Set(hub.arrivals.map((arrival) => arrival.code ?? `${arrival.account}\n${arrival.name}`)).size, 0);
    const [me] = loginsOf(world?.accounts);
    // While some of the user's devices are not caught up, a small ring
    // beside 「我」 draws how many are, and opens how they stand.
    const { devices, synced } = syncedOf(world?.accounts.hubs);
    const ring =
      devices > 0 && synced < devices
        ? `<a class="place sync-place${place.kind === "sync" ? " current" : ""}" href="${link({ kind: "sync" })}" title="${escape(words.syncing(synced, devices))}" aria-label="${escape(words.syncing(synced, devices))}">${syncRing(synced, devices, 16)}</a>`
        : "";
    const account = me
      ? `<div class="account-row"><a class="place account-place${place.kind === "account" ? " current" : ""}" href="${link({ kind: "account" })}" title="${escape(words.account)}">${glyph("person", 18)}<span class="place-name">${escape(me.account)}</span>${arrivals ? `<span class="count waiting"><span class="spoken">${escape(words.arrivals(arrivals))}</span>${arrivals}</span>` : ""}</a>${ring}</div>`
      : "";
    const html = `${account}<a class="place settings${place.kind === "settings" ? " current" : ""}" href="${link({ kind: "settings" })}" title="${escape(words.settings)}" aria-label="${escape(words.settings)}">${glyph("settings", 18)}<span class="place-name">${escape(words.settings)}</span></a>`;
    if (html !== this.foot.innerHTML) this.foot.innerHTML = html;
  }

  private projects(folders: Folder[], place: Place, now: Date, facts: Map<string, MachineFacts>, group: string | null): string {
    const { words } = this.options;
    const rows = folders
      .map(({ town, name, known, inside }) => {
        const shut = this.folders.has(town);
        const asking = inside.some((r) => r.now?.waiting_for_user);
        const current = (place.kind === "project" || place.kind === "history") && place.town === town;
        // Its folder and its name alike open and close it on its
        // conversations where it is; its overview is in its "⋯" (user
        // 2026-10-29). Shut, it says how many are in it, in clay while one
        // of them waits on the user.
        return `<li class="project-place${shut ? " shut" : ""}" data-drop="town" data-town="${escape(town)}" data-name="${escape(name)}"${known ? "" : " data-unknown"}>
          <div class="place-row project-row" data-own-press>
            <button class="project-fold" type="button" data-fold="${escape(town)}" aria-expanded="${!shut}" aria-label="${escape(words.agentsIn(name))}" title="${escape(words.agentsIn(name))}">${glyph(shut ? "folder" : "folder-open", 18)}</button>
            <button class="place project-link${current ? " current" : ""}" type="button" data-fold="${escape(town)}" aria-expanded="${!shut}">
              <span class="place-name">${escape(name)}</span>
              <span class="project-shut-marks">${inside.length ? `<span class="count${asking ? " waiting" : ""}">${inside.length}</span>` : ""}</span>
            </button>
            ${this.options.projects ? `<button class="side-project-more" type="button" data-project-more="${escape(town)}" aria-haspopup="menu" aria-expanded="false" aria-label="${escape(words.projectMore)}" title="${escape(words.projectMore)}">${glyph("more", 18)}</button>` : ""}
          </div>
          <div class="project-talks${shut ? " shut" : ""}"${shut ? " inert" : ""}><div class="project-talks-inner">${
            inside.length ? this.talks(inside, place, now, facts, town, "talks in-project", group) : `<p class="project-empty">${escape(words.noTalks)}</p>`
          }</div></div>
        </li>`;
      })
      .join("");
    return `<section class="sidebar-group"><h2 class="side-group-title">${escape(words.projects)}<button class="side-add" type="button" data-new-project="${escape(group ?? "")}" aria-label="${escape(words.newProject)}" title="${escape(words.newProject)}">${glyph("plus", 14)}</button></h2>
      ${rows ? `<ul class="projects-places">${rows}</ul>` : ""}
    </section>`;
  }

  /** Opens or closes a project's folder where it is: its mark, its state,
   *  and its conversations sliding in or out, the list's drawing brought to
   *  match without drawing it again. Says whether it could. */
  private foldInPlace(place: HTMLElement, open: boolean): boolean {
    const row = place.querySelector<HTMLElement>(".project-fold");
    const talks = place.querySelector<HTMLElement>(".project-talks");
    if (!row || !talks) return false;
    place.classList.toggle("shut", !open);
    talks.classList.toggle("shut", !open);
    talks.inert = !open;
    row.setAttribute("aria-expanded", String(open));
    place.querySelector(".project-link")?.setAttribute("aria-expanded", String(open));
    row.innerHTML = glyph(open ? "folder-open" : "folder", 18);
    // The next drawing is the one that matches what is now shown.
    // One shared project can be visible to two signed-in accounts.
    if (this.list.querySelectorAll(`.project-place[data-town="${CSS.escape(place.dataset.town ?? "")}"]`).length > 1) {
      this.drawn = "";
      this.draw();
      return true;
    }
    this.drawn = this.compose();
    this.folding = performance.now() + FOLDING_MS;
    return true;
  }

  /** A project's "⋯": a new conversation in it, its record; then sharing
   *  and handing it on where the reader may. */
  private openProjectMenu(button: HTMLElement): void {
    const projects = this.options.projects;
    const place = button.closest<HTMLElement>(".project-place");
    if (!projects || !place) return;
    const { words } = this.options;
    const town = place.dataset.town!;
    const name = place.dataset.name ?? town;
    const more = projects.acts(town);
    // A project the account's list does not hold cannot be edited from here.
    const editable = !("unknown" in place.dataset);
    const entries: MenuEntry[] = [
      { act: "overview", icon: "page", label: words.projectOverview },
      { act: "new", icon: "plus", label: words.projectNewTalk },
      ...(editable ? [{ act: "edit", icon: "edit" as const, label: words.projectEdit }] : []),
      ...(more.length ? [{ rule: true as const }, ...more] : []),
    ];
    this.projectMenu.open(button, name, entries, (act) => {
      if (act === "overview") location.hash = link({ kind: "project", town });
      else if (act === "new") projects.newTalk(town);
      else if (act === "edit") projects.edit(town);
      else projects.run(act, town, name);
    });
  }

  /** The conversations in no project, and those kept from before in a
   *  project that has no folder. */
  private loose(outside: ResidentNow[], place: Place, now: Date, facts: Map<string, MachineFacts>, group: string | null): string {
    // With none outside a project, the group is still a place to drop one
    // into while a conversation is dragged (`sidebar-drag.ts`).
    return outside.length
      ? `<section class="sidebar-group" data-drop="loose"><h2 class="side-group-title">${escape(this.options.words.outside)}</h2>${this.talks(outside, place, now, facts, null, "talks", group)}</section>`
      : `<section class="sidebar-group sb-loose-empty" data-drop="loose"><h2 class="side-group-title">${escape(this.options.words.outside)}</h2></section>`;
  }

  /** The most recent conversations of a list, and a way to all of them.
   *  One waiting on the reader is never left behind "all". */
  private talks(talks: ResidentNow[], place: Place, now: Date, facts: Map<string, MachineFacts>, town: string | null, kind: string, group: string | null): string {
    const { words, store } = this.options;
    const world = store.world.peek();
    const { html, more } = this.teams.rows(world, talks, group, SHOWN, (row) =>
      talkRow(world, row, place, now, facts, words, this.talkList.rowActs(row), assistedBy(world, row)));
    const all = place.kind === "talks" && place.town === town;
    return `<ul class="${kind}">${html}${
      more
        ? `<li><a class="talk-all${all ? " current" : ""}" href="${link({ kind: "talks", town })}"><span class="talk-host"></span><span class="talk-name">${escape(words.all)}</span><span class="count">${talks.length}</span></a></li>`
        : ""
    }</ul>`;
  }

}

/** The World's mark: machines as rings round the knot where they meet. */

function mark(): string {
  return `<svg class="wordmark-mark" width="22" height="22" viewBox="0 0 22 22" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><circle cx="11" cy="11" r="2"/><circle cx="4.5" cy="6" r="2.6"/><circle cx="17.5" cy="6.5" r="2.6"/><circle cx="11" cy="18" r="2.6"/><path d="M6.6 7.4L9.3 9.7M15.4 7.8l-2.7 1.9M11 13.1v2.3"/></g></svg>`;
}

function knotMark(): string {
  return `<svg width="18" height="18" viewBox="0 0 20 20" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><circle cx="10" cy="10" r="1.8"/><circle cx="4.6" cy="6" r="2.1"/><circle cx="15.6" cy="6.4" r="2.1"/><circle cx="10" cy="16.2" r="2.1"/></g></svg>`;
}

/** The button a new version is offered by: its version, or how far it has
 *  come, or that it is ready. */
function drawUpdate(bar: HTMLElement, offered: Offered | null, words: UpdateWords): void {
  bar.hidden = !offered;
  if (!offered) {
    bar.innerHTML = "";
    return;
  }
  const { stage } = offered;
  const percent = stage.kind === "fetching" && stage.total ? Math.min(100, Math.floor((stage.received / stage.total) * 100)) : null;
  const said =
    stage.kind === "fetching"
      ? words.barFetching(percent)
      : stage.kind === "ready" || stage.kind === "waiting" || stage.kind === "permission"
        ? words.barReady
        : stage.kind === "installing"
          ? words.barInstalling
          : words.bar;
  // A row like the places above it; one drop of the accent on its mark says
  // a version waits, and while it comes the row fills as far as it has come.
  const fill = stage.kind === "fetching" ? `<span class="update-fill" style="width:${percent ?? 4}%"></span>` : "";
  const html = `<button class="place update-place" type="button">${fill}<span class="update-mark">${glyph("update", 18)}</span><span class="place-name">${escape(said)}</span><span class="update-version">${escape(offered.manifest.version)}</span></button>`;
  if (bar.innerHTML !== html) bar.innerHTML = html;
}
