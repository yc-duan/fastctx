// The agents' pages in the app: the specimen's views (`home.ts`,
// `login-page.ts`), drawn from the World (`live.ts`) and pressed through to
// it. One page stands for the whole section, from 「额度」 to a login's
// settings, so going between its places moves what is in it the way the
// specimen does: into a login from the right, back from the left, between
// the views under one head from the side the switch moved to.

import type { PauseEvent, PauseState, SealedOn } from "../world/risk";
import "./risk-tab";
import { AgentChangeSheet, type AgentChangeTarget } from "../app/agent-change";
import { FirstReading } from "../app/first-reading";
import { pickables } from "../app/agent-machines";
import { FolderPicker } from "../app/folder-picker";
import type { AgentChangeWords } from "../app/agent-change";
import type { AgentLoginsWords } from "../app/agent-logins-words";
import { dirName, programLine } from "./programs";
import { LoginIdleSheet } from "../app/login-idle-sheet";
import { LoginModelsSheet } from "../app/login-models-sheet";
import { LoginSignInSheet } from "../app/login-sign-in-sheet";
import { link, type LoginTab, type Place as AppPlace, type UsageAgent } from "../app/places";
import type { Page } from "../app/shell";
import { effect } from "../app/signals";
import type { Store } from "../app/store";
import { glyph } from "../conversation/glyphs";
import { sameHome } from "../app/reach";
import { loginsOf, managesOf, type AccountChange, type Login as AccountLogin } from "../world/accounts";
import { IDLE_DEFAULT, type ChangePreview, type FolderChange, type IdleCompaction, type LoginChange, type MachineLogins, type ModelChange, type SignIn, type SignInStep, type WorldLogins } from "../world/logins";
import { followStates, LOGINS, LOGINS_ELSEWHERE, type Following } from "../world/topics";
import type { Folders } from "../world/focus";
import type { UsageReport } from "../world/usage";
import { UsageHistory } from "./usage-history";
import type { RetentionAsking } from "../world/retention";
import { readerNow } from "./reader";
import { clearLoginCache } from "../app/usage/kept";
import { clearCalls, closeRange } from "./calls";
import type { CallsCsvPart, UsageCallsPage, UsageCallsQuery } from "../world/usage-calls";
import { benched, machines, familyName, forget, lines, logins as shownLogins, ME, plateOf, setHost, setNet, SWING, type CallsQuery, type Deeds, type Feed, type Login, type Looked } from "./data";
import { homePage } from "./home";
import { RunSheet, type Check } from "./run-sheet";
import { t } from "../labels";
import { accountWrites, type ChangeAccount } from "../app/account-writes";
import { setAssistLimits } from "../app/assist-limits";
import { keptMachine, keepMachine } from "../app/agent-machines";
import { askedOf, callsFrom, daysFrom, idOf, limitOf, netOf, partsOf, reckonedBy, type Seen } from "./live";
import { fillCharts, loginPage } from "./login-page";
import { setUntils } from "./assist-controls";
import { addressOf, receive } from "./inventory";
import { LoginChanges } from "./changes";
import { preserveFocus } from "./focus";
import "./sheets";
import { actOf, draw, drawnBy, setLinker, state, toast, type How, type Place } from "./state";

const localName = (machine: string) => machine.split(".", 1)[0]!;

export interface AgentsPageOptions {
  store: Store;
  words: AgentLoginsWords;
  changeWords: AgentChangeWords;
  read(machine: string | null): Promise<WorldLogins>;
  scan(machine: string, stop: boolean): Promise<MachineLogins>;
  checkRun?: Check;
  previewCheck?: boolean;
  showLimits?(): boolean;
  add(machine: string, agent: string, dir: string): Promise<MachineLogins>;
  folder(machine: string, dir: string, change: FolderChange): Promise<MachineLogins>;
  /** This computer's own folder picker, where it has one. */
  pick: (() => Promise<string | null>) | null;
  /** A machine's folders as its node lists them, to walk where there is
   *  no picker of its own. */
  folders(machine: string, path: string | null, cursor?: string | null): Promise<Folders>;
  preview(machine: string, agent: string, dir: string, into: boolean, takeBack: boolean, workbench?: boolean): Promise<ChangePreview>;
  change(machine: string, agent: string, dir: string, into: boolean, raise: boolean, takeBack: boolean, expected?: string, workbench?: boolean): Promise<LoginChange>;
  limits(machine: string, agent: string, dir: string): Promise<MachineLogins>;
  /** Takes a step of signing a login in through its own program, on its
   *  machine: Antigravity's, whose sign-in gives a link and takes a code. */
  signIn(machine: string, agent: string, dir: string, step: SignInStep): Promise<SignIn>;
  setTitle(machine: string, agent: string, dir: string, on: boolean): Promise<MachineLogins>;
  setWeek(machine: string, agent: string, dir: string, week: number | null, swing?: number): Promise<MachineLogins>;
  /** Resets the week's usage to tenths of a percent of the week's figure,
   *  or with none takes the reset `id` back. */
  resetUsage(machine: string, agent: string, dir: string, id: string, toTenths: number | null, weekEnd: string | null, holder: string | null): Promise<MachineLogins>;
  changeModels(machine: string, agent: string, dir: string, change: ModelChange): Promise<MachineLogins>;
  /** Compacting the reader's idle conversations in a login, for them alone. */
  setIdleCompaction(machine: string, agent: string, dir: string, setting: IdleCompaction): Promise<MachineLogins>;
  /** How long a machine keeps the reader's idle conversations; none where it
   *  cannot be asked. */
  conversationRetention?: RetentionAsking | undefined;
  usage(machine: string, agent: string, dir: string, history: string): Promise<UsageReport>;
  calls(machine: string, agent: string, dir: string, query: UsageCallsQuery): Promise<UsageCallsPage>;
  csv?(machine: string, agent: string, dir: string, query: UsageCallsQuery): Promise<CallsCsvPart>;
  change_: ChangeAccount;
  benched(open: boolean): void;
  talkOn(machine: string, agent: string, home: string | null): void;
  openTurn(machine: string, conversation: string, turn: string | null): void;
  /** A conversation's name, where this device knows it. */
  nameOf(conversation: string): string | null;
  /** Now, as the World the page shows reckons it. */
  now(): Date;
  /** What the sidebar's button says, where the sidebar folds away. */
  menuLabel: string;
  /** Pauses an account's use of a login, or its machine's own (`person`
   *  none), as the holder this device holds the machine under
   *  (`agent-pause-risk-control`); absent where none can be asked. */
  pauseSubject?: ((machine: string, agent: string, dir: string, person: string | null) => Promise<PauseState[]>) | undefined;
  /** Lets a pause on a login go, as it was shown. */
  letGo?: ((machine: string, agent: string, dir: string, pause: PauseState) => Promise<PauseState[]>) | undefined;
  /** The pauses Claude's safety classifier set on a login, read by one who
   *  holds its machine; absent where none can be asked. */
  riskEvents?: ((machine: string, agent: string, dir: string) => Promise<PauseEvent[]>) | undefined;
  /** Opens the archive of a conversation sealed on `machine`. */
  openArchive?: ((machine: string, seal: SealedOn) => void) | undefined;
  /** Turns the classifier's automatic pausing of a login off, or on. */
  riskAuto?: ((machine: string, agent: string, dir: string, off: boolean) => Promise<PauseState[]>) | undefined;
}

/** The app's place for a place of the pages, and back. */
export function appPlaceOf(place: Place): AppPlace {
  if (place.kind === "quota") return { kind: "agents", machine: null };
  if (place.kind === "attach") return { kind: "agents", machine: place.machine };
  const { machine, agent, dir } = partsOf(place.id);
  return { kind: "usage", machine, agent: agent as UsageAgent, dir, ...(place.tab === "usage" ? {} : { tab: place.tab as LoginTab }) };
}
export function placeOfApp(place: AppPlace): Place {
  if (place.kind === "usage") return { kind: "login", id: idOf(place.machine, place.agent, place.dir), tab: place.turn ? "calls" : (place.tab ?? "usage") };
  if (place.kind === "agents" && place.machine) return { kind: "attach", machine: place.machine };
  return { kind: "quota" };
}

/** Where a place stands among the views under its head. */
const order = (place: Place) => (place.kind === "attach" ? 0 : place.kind === "quota" ? 1 : ["usage", "calls", "assist", "risk", "settings"].indexOf(place.tab));
/** How the page comes, going from one place to another. */
function way(from: Place, to: Place): How {
  if (to.kind === "login") {
    if (from.kind !== "login" || from.id !== to.id) return "forward";
  } else if (from.kind === "login") return "back";
  const step = order(to) - order(from);
  return step > 0 ? "right" : step < 0 ? "left" : "quiet";
}

/** While a scan, a search or a change runs somewhere, the records are read
 *  again this often; otherwise twice a minute. */
const BUSY_MS = 1500;
const IDLE_MS = 30_000;

/** Every machine's record of its logins as last read, kept from one visit
 *  of the page to the next: coming back, the page is drawn at once from
 *  what it knew, and read again behind that. */
const emptySeen = (): Seen & { history: UsageHistory } => ({
  records: new Map(), plates: new Map(), expects: new Map(), resets: new Map(), weekEnds: new Map(),
  history: new UsageHistory(),
});
let kept = emptySeen();
let reader: string | null = null;

export function keptRecord(machine: string): MachineLogins | null {
  if (reader !== readerNow()) return null;
  const heard = kept.records.get(machine);
  return heard?.kind === "answered" ? heard.logins : null;
}

export function forgetLogins(): void {
  kept = emptySeen();
  reader = null;
  clearCalls();
  clearLoginCache();
  forget();
}

/** Account changes dispose of the entire projection, including its pending
 *  reads. The outer page and the selected route can stay in place. */
export class AgentsPage implements Page {
  readonly element = document.createElement("div");
  readonly title = document.documentElement.lang === "en" ? "Agents" : "智能体";
  private readonly stop: () => void;
  private view!: AccountView;

  constructor(options: AgentsPageOptions, private place: AppPlace) {
    this.element.className = "page lg-app";
    this.stop = effect(() => {
      options.store.world.get();
      const who = readerNow();
      if (!this.view || reader !== who) {
        this.view?.leave();
        if (reader !== null && reader !== who) forgetLogins();
        reader = who;
        this.view = new AccountView(options, this.place, this.element);
      }
      this.view.rebuild();
    });
  }

  go(place: AppPlace): void {
    this.place = place;
    this.view.go(place);
  }

  leave(): void {
    this.stop();
    this.view.leave();
  }
}

class AccountView {
  private readonly main: HTMLElement;
  private readonly seen = kept;
  private readonly first = new FirstReading(() => this.rebuild());
  private readonly sheet: AgentChangeSheet;
  private readonly check = new RunSheet();
  private readonly scanning = new Set<string>();
  private readonly retrying = new Set<string>();
  private minute = 0;
  private readonly models: LoginModelsSheet;
  private readonly signInSheet = new LoginSignInSheet();
  private readonly idleSheet: LoginIdleSheet;
  private readonly choosing: FolderPicker;
  private readonly people = { models: new Map<string, Set<string>>(), people: new Map<string, Set<string>>() };
  private following: Following | null = null;
  private resized = 0;
  private reading = false;
  private hasRead = false;
  private readAgain = false;
  private leavePage = false;
  private readonly changes = new LoginChanges(() => this.rebuild());
  private readonly changedDuringRead = new Set<string>();
  /** The last read failed: nothing more is on its way. */
  private failed = false;
  /** The machines whose nodes page their ledger by 100 alone. */
  private readonly legacyCalls = new Set<string>();
  /** The logins whose node reckons their week: it keeps a reset of one. */
  private readonly reckoning = new Set<string>();
  /** Changes made to the page but by drawing it, as a field put where a
   *  button stood: the page is no longer what was drawn last. What a chart
   *  says of the mark under the pointer, there and in its legend, is the
   *  chart's own. */
  private readonly touched = new MutationObserver((changes) => {
    const own = (node: Node) => (node instanceof Element ? node : node.parentElement)?.closest("[data-chart], .lg-legend, hand-bar");
    if (changes.some((change) => !own(change.target))) this.painted = "";
  });

  constructor(private readonly options: AgentsPageOptions, place: AppPlace, private readonly element: HTMLElement) {
    if (this.seen.records.size) this.first.stop();
    this.element.innerHTML = `<main class="lg-main"></main>`;
    this.main = this.element.querySelector<HTMLElement>(".lg-main")!;
    this.touched.observe(this.main, { childList: true, subtree: true, characterData: true });
    this.sheet = new AgentChangeSheet(options.changeWords, {
      preview: (target) => options.preview(target.machine, target.agent, target.dir, target.into, !!target.takeBack, target.workbench),
      change: (target, raise, expected) => options.change(target.machine, target.agent, target.dir, target.into, raise, !!target.takeBack, expected, target.workbench),
      progress: async (target) => {
        const record = await options.read(target.machine);
        const heard = record.machines.find((one) => one.kind === "answered" && addressOf(one) === target.machine);
        if (heard?.kind !== "answered") return null;
        const side = target.agent === "claude" ? heard.logins.claude : target.agent === "codex" ? heard.logins.codex : heard.logins.others?.[target.agent];
        return side ? ([...side.listed, ...side.candidates].find((login) => login.dir === target.dir)?.change ?? null) : null;
      },
      ended: () => void this.read(),
      check: (machine) => {
        const device = machines.find((item) => item.id === machine && !item.owner);
        if (device) this.check.open(device, options.checkRun ?? null, options.previewCheck === true);
        else toast(t("该机器已不可用", "Computer no longer available"));
      },
      talk: ({ machine, agent, home }) => options.talkOn(machine, agent, home),
      benched: (open) => options.benched(open),
    });
    this.models = new LoginModelsSheet(options.words);
    this.idleSheet = new LoginIdleSheet(options.words);
    this.choosing = new FolderPicker(options.words.picker);
    setLinker((to) => link(appPlaceOf(to)));
    setHost({ feed: this.feed(), deeds: this.deeds() });
    drawnBy((how) => this.paint(how));
    setUntils((login, person) => {
      const { machine, agent, home } = this.recordOf(login);
      const seen = options.store.world.peek()?.accounts.hubs.find((hub) => hub.hub === this.holder(login).hub)?.assists.find((one) => one.machine === localName(machine) && one.agent === agent && sameHome(one.home, home) && one.account === person);
      return seen?.until ? new Date(seen.until) : null;
    });
    state.place = placeOfApp(place);
    state.turn = place.kind === "usage" ? (place.turn ?? null) : null;
    if (state.place.kind === "attach") state.machine = state.place.machine;
    else state.machine = keptMachine() ?? pickables(options.store.world.peek()).find((one) => one.here)?.name ?? "";
    this.main.addEventListener("click", (event) => this.click(event));
    this.main.addEventListener("keydown", (event) => {
      const target = event.target as HTMLElement;
      if ((event.key === "Enter" || event.key === " ") && target.matches("[role='link'], [role='button']")) {
        event.preventDefault();
        target.click();
      }
    });
    this.following = followStates([LOGINS, LOGINS_ELSEWHERE], async () => {
      await this.read();
      if (this.failed) throw new Error("Login inventory unavailable");
    }, () => this.busy() || this.failed ? BUSY_MS : IDLE_MS);
    document.addEventListener("visibilitychange", this.clock);
    this.clock();
    void this.read();
  }

  // Time labels and reset boundaries can move without a new provider report.
  private readonly clock = () => {
    window.clearTimeout(this.minute);
    if (document.hidden || this.leavePage) return;
    this.minute = window.setTimeout(this.clock, 60_000 - Date.now() % 60_000);
    if (this.seen.records.size && (state.place.kind === "quota" || (state.place.kind === "login" && state.place.tab === "usage"))) this.rebuild();
  };

  /** Goes to another of the section's places, as the address now says. */
  go(place: AppPlace): void {
    closeRange();
    const from = state.place;
    const to = placeOfApp(place);
    if (to.kind === "attach") {
      state.machine = to.machine;
      keepMachine(to.machine);
    }
    if (to.kind === "login" && (from.kind !== "login" || from.id !== to.id || state.turn || (place.kind === "usage" && place.turn))) Object.assign(state, { page: 1, who: null, model: null, source: null, outcome: null, split: "none", chart: "days" });
    state.opened = null;
    state.editing = null;
    state.turn = place.kind === "usage" ? (place.turn ?? null) : null;
    state.place = to;
    draw(way(from, to));
  }

  leave(): void {
    this.leavePage = true;
    this.check.close();
    this.sheet.dispose();
    this.models.dismiss();
    this.first.stop();
    this.touched.disconnect();
    this.following?.();
    this.sized.disconnect();
    window.clearTimeout(this.resized);
    window.clearTimeout(this.minute);
    document.removeEventListener("visibilitychange", this.clock);
    closeRange();
  }

  /** The chart's room changing width, with the window, as the sidebar comes
   *  and goes, or as the page lays its parts out otherwise: the chart is
   *  drawn for the width it has, so it alone is drawn again once its room is
   *  still. Nothing else of the page is, a page number being typed
   *  included (codex-f9af46d4). */
  private readonly sized = new ResizeObserver(() => {
    window.clearTimeout(this.resized);
    this.resized = window.setTimeout(() => {
      const holder = this.main.querySelector<HTMLElement>("[data-chart]");
      if (!holder || Math.floor(holder.clientWidth) === this.chartWidth) return;
      this.chartWidth = Math.floor(holder.clientWidth);
      fillCharts(this.main);
      this.touched.takeRecords();
    }, 120);
  });

  /** The width the chart was last drawn at. */
  private chartWidth = 0;

  /** What was drawn last, to draw nothing again where nothing changed. */
  private painted = "";

  private paint(how: How): void {
    const html = state.place.kind === "login" ? loginPage() : homePage();
    // Drawn again as what it shows comes in, or the window changes size, it
    // keeps the region that scrolls: what it holds is set anew in it, so a
    // finger on it, its glide and where it stands go on (the user,
    // 2026-11-20: as the agents' windows came in, a phone's page would not
    // scroll and went back to its top). Where nothing changed nothing is
    // drawn at all: a chart says which reading it draws, and the window
    // changing size draws the page again.
    if (how === "quiet" && html === this.painted) return;
    this.painted = html;
    const restoreFocus = how === "quiet" ? preserveFocus(this.main) : null;
    const kept = this.main.querySelector<HTMLElement>(".lg-sheet")?.scrollTop ?? 0;
    this.main.dataset.coming = how;
    if (how !== "quiet" || !redrawAround(this.main, html, ".lg-sheet")) {
      this.main.innerHTML = html;
      if (how === "quiet") this.main.querySelector<HTMLElement>(".lg-sheet")?.scrollTo({ top: kept });
    }
    // The sidebar's button, where the sidebar folds away (`shell.ts`).
    this.main.querySelector(".lg-head:not(.lg-head-login)")?.insertAdjacentHTML("afterbegin", `<button class="icon-button menu-button" type="button" aria-label="${this.options.menuLabel}">${glyph("menu", 20)}</button>`);
    restoreFocus?.();
    fillCharts(this.main, how !== "quiet");
    // The chart drawn is watched for the room it has; a chart drawn anew
    // for the first time says only what width it was drawn at.
    this.sized.disconnect();
    const holder = this.main.querySelector<HTMLElement>("[data-chart]");
    if (holder) {
      this.chartWidth = Math.floor(holder.clientWidth);
      this.sized.observe(holder);
    }
    // What drawing changed is no change of the page's own.
    this.touched.takeRecords();
  }

  private click(event: MouseEvent): void {
    const target = event.target as HTMLElement;
    const act = target.closest<HTMLElement>("[data-act]");
    const go = target.closest<HTMLElement>("[data-go]");
    // The nearer of the two is the one pressed.
    if (act && (!go || go.contains(act))) {
      if (!(act as HTMLButtonElement).disabled) actOf(act.dataset.act!)?.(act, event);
      return;
    }
    if (go) location.hash = go.dataset.go!;
  }

  /** Builds the pages' network again from what is now known. */
  rebuild(): void {
    if (this.leavePage || this.seen !== kept) return;
    const net = netOf(this.options.store.world.peek(), this.seen, this.options.now());
    for (const machine of net.machines) {
      if (this.scanning.has(machine.id)) machine.scanning = true;
      if (this.retrying.has(machine.id)) machine.refreshing = true;
      if (this.failed && machine.online) machine.silent = t("未收到登录记录", "No login data received");
    }
    const waiting = !this.failed && this.seen.records.size === 0 && !this.hasRead;
    const loading = net.machines.some((machine) => machine.online && machine.loading)
      || net.logins.some((login) => login.pending);
    const hold = this.first.hold(!this.failed && state.place.kind === "quota" && (waiting || loading));
    setNet({ ...net, unread: waiting || hold });
    this.models.observe();
    draw();
  }

  private busy(): boolean {
    return [...this.seen.records.values()].some((heard) => {
      if (heard.kind !== "answered") return false;
      const record = heard.logins;
      if (record.scan?.usual.state === "running") return true;
      if ((record.folders ?? []).some((folder) => folder.search?.stage.state === "running")) return true;
      return [record.claude, record.codex, ...Object.values(record.others ?? {})].some((side) => [...side.listed, ...side.candidates].some((login) => login.change && !login.change.end));
    });
  }

  /** Reads every machine's record of its logins. */
  private async read(): Promise<void> {
    if (this.leavePage || this.seen !== kept) return;
    if (this.reading) {
      this.readAgain = true;
      return;
    }
    this.changedDuringRead.clear();
    this.reading = true;
    try {
      const world = await this.options.read(null);
      if (this.leavePage || this.seen !== kept) return;
      receive(this.seen.records, world, this.changedDuringRead);
      this.hasRead = true;
      this.failed = false;
      this.rebuild();
    } catch (error) {
      if (this.leavePage || this.seen !== kept) return;
      // What could not be read is said, and the page no longer waits for it.
      if (!this.failed) toast(error instanceof Error ? error.message : t("读取失败", "Could not load data"));
      this.failed = true;
      this.rebuild();
    } finally {
      this.reading = false;
      if (this.readAgain) {
        this.readAgain = false;
        void this.read();
      } else if (!this.leavePage) this.following?.refresh();
    }
  }

  private async retry(machine?: string): Promise<void> {
    if (!machine) return this.read();
    if (this.retrying.has(machine)) return;
    this.retrying.add(machine);
    this.rebuild();
    try {
      const result = await this.options.read(machine);
      if (this.leavePage || this.seen !== kept) return;
      const answer = result.machines.find((one) => addressOf(one) === machine);
      if (answer?.kind !== "answered") {
        toast(answer?.kind === "offline" ? t("电脑已离线","Computer offline") : t("登录信息暂时不可用","Login details unavailable"));
        void this.read();
        return;
      }
      this.took(answer.logins, machine, answer.observation);
      if (this.failed) void this.read();
    } catch (error) {
      if (!this.leavePage && this.seen === kept) toast(error instanceof Error ? error.message : t("读取失败","Could not load data"));
    } finally {
      this.retrying.delete(machine);
      this.rebuild();
    }
  }

  /** What a machine answered of a deed, taken in at once. */
  private took(record: MachineLogins, name: string, observation?: import("../world/world").InventoryObservation): void {
    if (this.leavePage || this.seen !== kept) return;
    if (this.reading) {
      this.changedDuringRead.add(name);
      this.readAgain = true;
    }
    this.seen.records.set(name, { kind: "answered", logins: record, ...(observation ? { observation } : {}) });
    this.rebuild();
    // A scan can start while an older node is on the idle interval.
    this.following?.refresh();
  }

  /** The executing machine returns the complete pause state. Do not wait
   *  for an inventory change, or allow an earlier reading to replace it. */
  private paused(login: Login, states: PauseState[], autoOff?: boolean): void {
    const { machine, one, picked } = this.recordOf(login);
    if (!one || !picked?.ownerLogin || this.seen !== kept) return;
    if (this.reading) this.changedDuringRead.add(machine);
    const active = states.filter((state) => state.paused);
    for (const prior of one.pauses ?? []) {
      const same = states.find((state) => JSON.stringify(state.subject) === JSON.stringify(prior.subject));
      if (prior.paused && same && prior.version > same.version) {
        const at = active.indexOf(same);
        if (at >= 0) active.splice(at, 1);
        active.push(prior);
      }
    }
    one.pauses = active;
    if (autoOff !== undefined) one.auto_off = autoOff;
    this.rebuild();
  }

  /** The World's own record of a login, with its agent's side and machine. */
  private recordOf(login: Login) {
    const { machine, agent, dir } = partsOf(login.id.replace(/^found:/, ""));
    const heard = this.seen.records.get(machine);
    const record = heard?.kind === "answered" ? heard.logins : null;
    const side = !record ? null : agent === "claude" ? record.claude : agent === "codex" ? record.codex : (record.others?.[agent] ?? null);
    const one = side ? ([...side.listed, ...side.candidates].find((each) => each.dir === dir) ?? null) : null;
    const picked = pickables(this.options.store.world.peek()).find((each) => each.written === machine) ?? null;
    return { machine, agent, dir, side, one, picked, home: one?.default ? null : dir };
  }

  private target(login: Login, into: boolean): AgentChangeTarget {
    const { machine, agent, dir, side, one, picked, home } = this.recordOf(login);
    return {
      agent,
      ...(agent === "claude" || agent === "codex" ? {} : { title: side?.title ?? familyName(login.family) }),
      machine,
      dir,
      who: login.who || dirName(dir),
      programs: (side?.programs ?? [])
        .filter((_, index) => one?.programs.includes(index))
        .map((program) => ({ name: program.within?.name ?? this.options.words.commandLine(program.version ?? null), detail: programLine(program, this.options.words), within: !!program.within })),
      here: !!picked?.here,
      home,
      ...(benched(login.family) ? { active: login.workbench } : {}),
      into,
    };
  }

  /** The login of this device that holds the machine: its owner's, or the
   *  one it is shared with whole. */
  private holder(login: Login): AccountLogin {
    const holder = this.recordOf(login).picked?.ownerLogin ?? this.managing(login);
    if (!holder) throw new Error(t("无权管理该机器的登录", "You cannot manage logins on this computer"));
    return holder;
  }

  /** The login of this device that manages `login` with its owner: the
   *  account its assistance is given to, where the hub says it manages. */
  private managing(login: Login): AccountLogin | null {
    const { machine, agent, home } = this.recordOf(login);
    const accounts = this.options.store.world.peek()?.accounts;
    for (const mine of loginsOf(accounts)) {
      const hub = accounts?.hubs.find((hub) => hub.hub === mine.hub);
      if (hub && machine.includes(".") && !machine.endsWith(`.${hub.name}`)) continue;
      if (hub?.assists.some((one) => one.account === mine.account && one.machine === localName(machine) && one.agent === agent && sameHome(one.home, home) && managesOf(one))) return mine;
    }
    return null;
  }

  private requests(login: Login, query: CallsQuery) {
    const { machine, agent, dir, picked } = this.recordOf(login);
    const holder = picked?.ownerLogin ?? this.managing(login);
    if (query.who && query.who !== "我" && !holder) throw new Error(t("无法确认该用户的所属网络", "Could not identify the account’s network"));
    const person = query.who === null ? undefined
      : query.who === "我" ? (holder ? { account: { hub: holder.hub, account: holder.account }, with_machine: true } : { account: null })
      : { account: { hub: holder!.hub, account: query.who } };
    return { machine, agent, dir, person };
  }

  private feed(): Feed {
    const { options } = this;
    return {
      days: async (login) => {
        const { machine, agent, dir } = this.recordOf(login);
        const report = await this.seen.history.read(login.id, (known) => options.usage(machine, agent, dir, known));
        if (this.seen !== kept || reader !== readerNow()) throw new Error("Account changed");
        // What the node reckons the week to hold is what its parts are of;
        // the pages drawn from what was known before are drawn again.
        const changed = reckonedBy(this.seen, login, report);
        if (report.reckoning) this.reckoning.add(login.id);
        else this.reckoning.delete(login.id);
        if (changed) queueMicrotask(() => this.rebuild());
        const plate = report.reckoning ? report.reckoning.week / 1_000_000 : plateOf(login);
        return daysFrom(report, login, plate, options.store.world.peek(), options.now());
      },
      calls: async (login, query) => {
        const { machine, agent, dir, person } = this.requests(login, query);
        let legacy = this.legacyCalls.has(machine);
        let { ask, skip } = askedOf(query, person, legacy);
        let page = await options.calls(machine, agent, dir, ask);
        // A node that says no size paged by 100: asked again as it pages.
        if (!legacy && page.size === undefined && query.size !== 100) {
          this.legacyCalls.add(machine);
          legacy = true;
          ({ ask, skip } = askedOf(query, person, legacy));
          page = await options.calls(machine, agent, dir, ask);
        }
        if (this.seen !== kept || reader !== readerNow()) throw new Error("Account changed");
        const models = this.people.models.get(login.id) ?? new Set<string>();
        const people = this.people.people.get(login.id) ?? new Set<string>();
        this.people.models.set(login.id, models);
        this.people.people.set(login.id, people);
        return callsFrom(page, query, skip, options.store.world.peek(), { models, people }, options.nameOf);
      },
      ...(options.csv ? {
        csv: (login, query, before) => {
          const { machine, agent, dir, person } = this.requests(login, query);
          const { ask } = askedOf(query, person, false);
          return options.csv!(machine, agent, dir, { ...ask, before });
        },
      } satisfies Pick<Feed, "csv"> : {}),
      ...(options.riskEvents
        ? {
            events: (login) => {
              const { machine, agent, dir } = this.recordOf(login);
              return options.riskEvents!(machine, agent, dir);
            },
          }
        : {}),
    };
  }

  private deeds(): Deeds {
    const { options } = this;
    const refreshed = async (machine: string, record: Promise<MachineLogins>) => this.took(await record, machine);
    const accounts = async (change: AccountChange, login: Login) => {
      try {
        await options.change_(this.holder(login), change);
      } catch (error) {
        // A hub of before keeps no one managing a login with its owner.
        throw new Error(/upgrade it for that/.test(String(error)) ? t("中枢的 Fastctx 版本较旧，暂不支持共管", "Update the hub to share management") : error instanceof Error ? error.message : String(error));
      }
    };
    const tooOld = (error: unknown) => /does not know|unknown variant|older/i.test(String(error));
    /** Resets the week's usage, or takes a reset back; what everyone used
     *  is read again behind it. */
    const reset = async (login: Login, id: string, toTenths: number | null, looked?: Looked) => {
      const { machine, agent, dir } = this.recordOf(login);
      // The week looked at: one that has turned since, or of another of the
      // vendor's accounts, is not reset. A sheet opened before the week was
      // read says so, never taking a week read since for the one it showed.
      const weekEnd = looked ? looked.weekEnd : (this.seen.weekEnds.get(login.id) ?? null);
      if (weekEnd === null || (looked && looked.holder === null)) throw new Error(t("用量还没读到，稍后再试", "Usage is still loading. Try again shortly."));
      // A node that reckons no week keeps no reset of one.
      if (!this.reckoning.has(login.id)) throw new Error(t("该机器离线，或其 Fastctx 版本较旧，暂不能重置用量", "Reconnect or update this computer before resetting usage"));
      try {
        const record = await options.resetUsage(machine, agent, dir, id, toTenths, weekEnd, looked?.holder ?? null);
        forget(login);
        this.took(record, machine);
      } catch (error) {
        throw new Error(tooOld(error) ? t("该机器的 Fastctx 版本较旧，暂不支持重置用量", "Update this computer to reset usage") : error instanceof Error ? error.message : String(error));
      }
    };
    const assisted = (login: Login, person: string, limit: number | null, until: Date | null, manages?: boolean, line = lines[login.id], direct?: boolean): AccountChange => {
      const { machine, agent, home } = this.recordOf(login);
      // The assistance as the hub keeps it: what of it is not changed now
      // goes back as it was, never worked out again from what is shown (an
      // earlier release's dollars, a daily limit this page does not show).
      const kept = options.store.world
        .peek()
        ?.accounts.hubs.find((hub) => hub.hub === this.holder(login).hub)?.assists
        .find((one) => one.account === person && one.machine === localName(machine) && one.agent === agent && sameHome(one.home, home));
      const same = !!kept && limitOf(kept, plateOf(login)) === limit;
      if (agent === "codex" && (limit !== null || manages || kept?.share) &&
          !options.store.world.peek()?.accounts.hubs.find((hub) => hub.hub === this.holder(login).hub)?.codex_budgets) {
        throw new Error(t("请先更新本机与中枢，再设置 Codex 份额或共管。", "Update this device and hub to set Codex shares or managers."));
      }
      const limits = same
        ? { ...(kept.weekly ? { weekly: kept.weekly } : {}), ...(kept.share ? { share: kept.share } : {}), ...(kept.daily ? { daily: kept.daily } : {}) }
        : agent === "codex"
          ? (limit !== null || kept?.share ? { share: limit ?? 0 } : {})
          : limit !== null
          ? // Dollars for a node that knows no shares; a share for one that does.
            { weekly: Math.round(((plateOf(login) * limit) / 100) * 1_000_000), share: limit, ...(kept?.daily ? { daily: kept.daily } : {}) }
          : {};
      return {
        change: "assist",
        machine: localName(machine),
        to: person,
        agent,
        ...(home ? { home } : {}),
        assisting: true,
        ...(kept?.grants?.length ? { shown: kept.grants } : {}),
        ...(until ? { until: until.toISOString() } : {}),
        ...limits,
        ...(line?.fiveStop ? { five_hour: line.fiveStop } : {}),
        ...(line?.turns ? { turns: line.turns } : {}),
        // Who manages is its owner's to say; what is not said now stays.
        manages: manages ?? (!!kept && managesOf(kept)),
        // So is whether their machines link with this one directly.
        ...(direct === undefined ? {} : { direct }),
      } as AccountChange;
    };
    return {
      pending: (login) => this.changes.pending(login.id),
      attach: (login) => {
        if (!login.id.startsWith("found:")) return this.sheet.open({ ...this.target(login, true), ...(login.drift ? { takeBack: this.recordOf(login).one?.drift?.kind === "changed" } : {}) });
        const { machine, agent, dir } = this.recordOf(login);
        options.add(machine, agent, dir).then(
          (record) => {
            if (this.leavePage || this.seen !== kept) return;
            this.took(record, machine);
            const taken = shownLogins.find((one) => one.id === idOf(machine, agent, dir));
            if (taken) this.sheet.open(this.target(taken, true));
          },
          (error: unknown) => toast(error instanceof Error ? error.message : t("添加失败", "Could not add")),
        );
      },
      detach: (login) => this.sheet.open(this.target(login, false)),
      bench: (login, open) => this.sheet.open({ ...this.target(login, true), workbench: open }),
      retry: (machine) => void this.retry(machine),
      showLimits: () => options.showLimits?.() ?? true,
      checkRun: (machine) => this.check.open(machine, options.checkRun ?? null, options.previewCheck === true),
      scan: (machine) => {
        if (this.scanning.has(machine.id)) return;
        this.scanning.add(machine.id);
        this.rebuild();
        void options.scan(machine.id, !!machine.scanning).then((record) => this.took(record, machine.id))
          .catch((error: unknown) => toast(error instanceof Error ? error.message : t("扫描失败", "Scan failed")))
          .finally(() => {
            this.scanning.delete(machine.id);
            this.rebuild();
          });
      },
      // This computer's own picker where it has one; any other machine's
      // folders walked as its node lists them, as a picker that cannot
      // open is.
      addFolder: (machine) => {
        const choose = (dir: string) => {
          refreshed(machine.id, options.folder(machine.id, dir, { change: "choose" })).catch((error: unknown) => toast(error instanceof Error ? error.message : t("添加失败", "Could not add")));
        };
        const walk = () => this.choosing.open({ machine: machine.id, folders: (path, cursor) => options.folders(machine.id, path, cursor), chosen: choose });
        if (!options.pick || !machine.here) return walk();
        options.pick().then((dir) => (dir ? choose(dir) : undefined), walk);
      },
      folder: (machine, dir, change) => {
        refreshed(machine.id, options.folder(machine.id, dir, { change })).catch((error: unknown) => toast(error instanceof Error ? error.message : t("操作失败", "Operation failed")));
      },
      newTalk: (login) => {
        const { machine, agent, home } = this.recordOf(login);
        options.talkOn(machine, agent, home);
      },
      openTurn: (login, call) => {
        if (call.opens) options.openTurn(login.machine, call.opens.conversation, call.opens.turn);
      },
      reread: (login) => {
        const { machine, agent, dir } = this.recordOf(login);
        forget(login);
        refreshed(machine, options.limits(machine, agent, dir)).then(() => toast(t("已重新读取额度", "Limits refreshed")), (error: unknown) => toast(error instanceof Error ? error.message : t("读取失败", "Could not load data")));
      },
      // Signed in, a login whose workbench is open has its limits read
      // again: what the new sign-in may use.
      signIn: (login) => {
        const { machine, agent, dir } = this.recordOf(login);
        this.signInSheet.open({
          title: t(`${login.machine} 上的 ${login.who}`, `${login.who} on ${login.machine}`),
          step: (step) => options.signIn(machine, agent, dir, step),
          done: () => {
            if (!login.workbench || login.codexApi) return;
            forget(login);
            refreshed(machine, options.limits(machine, agent, dir)).catch((error: unknown) => toast(error instanceof Error ? error.message : t("读取失败", "Could not load data")));
          },
        });
      },
      models: (login) => {
        const { machine, dir, one } = this.recordOf(login);
        if (!one) return;
        this.models.open({
          title: options.words.modelsOf(login.who),
          login: one,
          current: () => this.recordOf(login).one,
          change: async (change) => {
            const record = await options.changeModels(machine, "claude", dir, change);
            this.took(record, machine);
            return record;
          },
        });
      },
      idleOn: async (login, on) => {
        const { machine, agent, dir } = this.recordOf(login);
        // Its conditions as its machine holds them now, not as last read:
        // another device, or another account signed in here before, may
        // have changed them since.
        const record = await options.read(machine);
        const heard = record.machines.find((one) => one.kind === "answered" && addressOf(one) === machine);
        const side = heard?.kind !== "answered" ? null : agent === "claude" ? heard.logins.claude : agent === "codex" ? heard.logins.codex : null;
        const listed = side?.listed.find((one) => one.dir === dir);
        // Not read, its conditions are not known: none are written over.
        if (!listed) throw new Error(t("该登录现在读不到，稍后再试", "Could not read this login. Try again shortly."));
        return refreshed(machine, options.setIdleCompaction(machine, agent, dir, { ...(listed.idle_compaction ?? IDLE_DEFAULT), on }));
      },
      retention: (login, days) => {
        const { machine } = this.recordOf(login);
        const asking = options.conversationRetention;
        if (!asking) return Promise.reject(new Error(t("这台机器现在问不到", "This computer is not responding")));
        return asking(machine, days === undefined ? { do: "read" } : { do: "mine", days }, login.lent?.as);
      },
      idle: (login) => {
        const { machine, agent, dir, one } = this.recordOf(login);
        if (!one || (agent !== "claude" && agent !== "codex")) return;
        this.idleSheet.open({
          title: options.words.idleOf(login.who),
          agent,
          login: one,
          set: async (setting) => {
            const record = await options.setIdleCompaction(machine, agent, dir, setting);
            this.took(record, machine);
            return record;
          },
        });
      },
      autoTitle: (login, on) => {
        const { machine, agent, dir } = this.recordOf(login);
        return refreshed(machine, options.setTitle(machine, agent, dir, on));
      },
      // Adopt the receipt while the other readers catch up.
      pauseSubject: async (login, person) => {
        if (!options.pauseSubject) throw new Error(t("当前页面不支持设置暂停", "Pausing is unavailable here"));
        const { machine, agent, dir } = this.recordOf(login);
        await this.changes.submit(login.id, { kind: "pause", person, paused: true }, async () => {
          this.paused(login, await options.pauseSubject!(machine, agent, dir, person));
        });
      },
      letGo: async (login, pause) => {
        if (!options.letGo) throw new Error(t("当前页面不支持解除暂停", "Restoring access is unavailable here"));
        const { machine, agent, dir } = this.recordOf(login);
        const subject = pause.subject;
        const person = subject.kind === "here" ? null : login.me?.some((a) => a.hub === subject.hub && a.account === subject.account) ? ME : subject.account;
        await this.changes.submit(login.id, { kind: "pause", person, paused: false }, async () => {
          this.paused(login, await options.letGo!(machine, agent, dir, pause));
        });
      },
      ...(options.openArchive ? { openArchive: (login, seal) => options.openArchive!(this.recordOf(login).machine, seal) } : {}),
      // Its machine tells the login list again once it changed.
      riskAuto: async (login, off) => {
        if (!options.riskAuto) throw new Error(t("当前页面不支持此设置", "This setting is unavailable here"));
        const { machine, agent, dir } = this.recordOf(login);
        await this.changes.submit(login.id, { kind: "auto", off }, async () => {
          this.paused(login, await options.riskAuto!(machine, agent, dir, off), off);
        });
      },
      plan: (login, plan) => {
        const { machine, agent, home } = this.recordOf(login);
        // Ultra goes as Max marked so: a hub or node that knows no Ultra
        // keeps it as Max (`fastctx_types::accounts::PlanSeen`).
        return accounts({ change: "plan", machine: localName(machine), agent, ...(home ? { home } : {}), plan: plan === "ultra" ? "max" : plan, ...(plan === "ultra" ? { ultra: true } : {}) } as AccountChange, login);
      },
      expect: async (login, expect) => {
        const { machine, agent, dir } = this.recordOf(login);
        try {
          const record = await options.setWeek(machine, agent, dir, Math.round(expect.base * 1_000_000), expect.swing);
          // A node of before keeps the week and not its reach: said so,
          // rather than taken for kept.
          const side = record.claude.listed.find((one) => one.dir === dir) ?? record.codex.listed.find((one) => one.dir === dir);
          if (side && (side.swing ?? SWING) !== expect.swing) throw new Error(t("该机器的 Fastctx 版本较旧：预期周额度已保存，波动幅度未生效", "Weekly amount saved. Update the computer to apply the adjustment range."));
          this.seen.plates.delete(login.id);
          this.seen.expects.delete(login.id);
          forget(login);
          this.took(record, machine);
        } catch (error) {
          throw new Error(tooOld(error) ? t("该机器的 Fastctx 版本较旧，暂不支持设置周额度", "Update this computer to set a weekly allowance") : error instanceof Error ? error.message : String(error));
        }
      },
      resetUsage: (login, to, id, looked) => reset(login, id, Math.round(to * 10), looked),
      undoReset: (login) => {
        const newest = this.seen.resets.get(login.id)?.find((made) => !made.undone);
        return newest ? reset(login, newest.id, null) : Promise.reject(new Error(t("没有可撤回的重置", "There is no reset to undo")));
      },
      assist: async (login, person, limit, until, manages, direct) => {
        // The reader's own share, set by one who manages the login.
        const to = person === ME ? this.managing(login)?.account : person;
        if (!to) return Promise.reject(new Error(t("无权管理该机器的登录", "You cannot manage logins on this computer")));
        const edits = accountWrites(options.store, this.holder(login), options.change_);
        const edit = assisted(login, to, limit, until, manages, undefined, direct);
        return this.changes.submit(login.id, { kind: "grant", person, limit, manages, direct }, async () => {
          try {
            await edits.save(edit);
          } catch (error) {
            if (/upgrade it for that/.test(String(error))) throw new Error(t("中枢版本较旧，暂不支持此操作", "Update the hub to make this change"));
            throw error;
          }
          await edits.refresh();
        });
      },
      endAssist: (login, person, shown) => {
        const { machine, agent, home } = this.recordOf(login);
        // Ended for good, as the sheet asked: what was born under it is
        // deleted, the assistance as it was shown then.
        return accounts({ change: "assist", machine: localName(machine), to: person, agent, ...(home ? { home } : {}), assisting: false, purge: true, ...(shown.length ? { shown } : {}) }, login);
      },
      assistGrants: (login, person) => {
        const { machine, agent, home } = this.recordOf(login);
        const world = options.store.world.peek();
        const seen = world?.accounts.hubs.find((hub) => hub.hub === this.holder(login).hub)?.assists.find((one) => one.account === person && one.machine === localName(machine) && one.agent === agent && sameHome(one.home, home));
        return seen?.grants ?? [];
      },
      line: async (login, line) => {
        const holder = this.holder(login);
        const { machine, agent, home } = this.recordOf(login);
        const hub = options.store.world.peek()?.accounts.hubs.find((one) => one.hub === holder.hub);
        const entries = hub?.assists.filter((one) => one.machine === localName(machine) && one.agent === agent && sameHome(one.home, home)) ?? [];
        const writes = accountWrites(options.store, holder, options.change_);
        await this.changes.submit(login.id, { kind: "lines", line }, () => setAssistLimits(writes, entries, line));
      },
      say: toast,
    };
  }
}

/** Draws `html` into `root` around the element `keep` names, which stays
 *  where it is, its content and attributes set anew: what stands on the way
 *  to it is the same kind of element in both, and only what is beside that
 *  way is drawn again. Whether it could. */
function redrawAround(root: HTMLElement, html: string, keep: string): boolean {
  const old = root.querySelector<HTMLElement>(keep);
  const next = document.createElement("div");
  next.innerHTML = html;
  const fresh = next.querySelector<HTMLElement>(keep);
  if (!old || !fresh) return false;
  const way = (element: HTMLElement, top: HTMLElement) => {
    const steps: HTMLElement[] = [];
    for (let at: HTMLElement | null = element; at && at !== top; at = at.parentElement) steps.unshift(at);
    return steps;
  };
  const was = way(old, root);
  const now = way(fresh, next);
  if (was.length !== now.length || was.some((step, at) => step.tagName !== now[at]!.tagName || step.className !== now[at]!.className)) return false;
  [root, ...was].forEach((parent, at) => {
    const stays = was[at];
    const comes = now[at];
    const from = at === 0 ? next : now[at - 1]!;
    if (!stays || !comes) {
      // The element kept: what it holds, anew.
      parent.replaceChildren(...from.childNodes);
      return;
    }
    for (const child of [...parent.childNodes]) if (child !== stays) child.remove();
    let before = true;
    for (const child of [...from.childNodes]) {
      if (child === comes) {
        before = false;
        continue;
      }
      if (before) parent.insertBefore(child, stays);
      else parent.append(child);
    }
    for (const name of stays.getAttributeNames()) if (!comes.hasAttribute(name)) stays.removeAttribute(name);
    for (const name of comes.getAttributeNames()) stays.setAttribute(name, comes.getAttribute(name)!);
  });
  return true;
}
