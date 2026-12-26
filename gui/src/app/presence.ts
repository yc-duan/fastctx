// When the World calls the user from outside the window: an agent asked
// them something, a turn the user's words began ended with its answer, a
// colleague told them something through `message_user` (a reply, or
// something urgent; what can wait is not pushed), or a device or a machine
// came into one of their accounts, while the window is not in front of them
// (`world-voice.md`, 送到哪里). The title says who; the body is what the agent said,
// its question or its reply, never a summary. A question asked without waiting
// with a few answers to choose from carries them as buttons, answered from
// the notification without opening the window. A notification is taken
// back once what it called for no longer holds, and a click on it opens
// that conversation. What a conversation says is not called about while the
// window is in front of the user showing that conversation; from any other
// page it is. A network this computer was on, dissolved, is called about
// once too, and so is each trouble a hub tells of a machine or the network
// (`specs/world-engine.md`, 量与告警), on every network and with the workbench
// off as well, kept called about across starts. The shell's own mechanics
// are in `world/desktop.ts`.

import { connectDesktop, desktopAvailable, dismissDesktopNotice, getWindowPresence, notifyDesktop } from "../world/desktop";
import type { Address } from "../world/events";
import type { Asked, ResidentNow } from "../world/world";
import type { MachineNotice, Trouble } from "../world/accounts";
import { link, placeOf, talkLink } from "./places";
import { workbenchShown } from "./workbench-shown";
import { effect } from "./signals";
import { residentsOf, type Store } from "./store";
import type { TroubleWords } from "./trouble-words";
import { shownTroubles } from "./trouble-view";

export interface PresenceWords {
  /** The agent asks the user something; `what` is what it wants of them,
   *  `waiting` when its host said no more than that it waits. */
  asked(who: string, what: Asked["what"] | "waiting"): string;
  finished(who: string): string;
  /** The agent told the user something they should know soon. */
  urgent(who: string): string;
  /** What a turn that compacted the conversation and said nothing else says. */
  compacted: string;
  open: string;
  stop: string;
  /** A device or a machine came into `login`, the account it logged in to. */
  arrived(name: string, device: boolean, login: string): string;
  /** Managed machines coming in by a code, called about once a batch. */
  arrivedManaged(login: string): string;
  arrivedBody: string;
  /** Networks this computer was on, dissolved by their administrators. */
  dissolved(hubs: string[]): string;
  dissolvedBody: string;
  /** What another who holds a machine with this account did to it. */
  machineNotice(notice: MachineNotice): string;
  /** What went wrong with a machine or the network. */
  troubles: TroubleWords;
}

export interface PresenceOptions {
  store: Store;
  words: PresenceWords;
  /** "Codex laptop". */
  someone(resident: ResidentNow): string;
  /** Stops the turn of the conversation a notification is about. */
  stop(address: Address): Promise<unknown>;
  /** Whether this device holds the machine `machine`: what is sealed on it
   *  is called about (`agent-pause-risk-control`). */
  holds?(machine: string): boolean;
  /** What a conversation sealed on a machine is called about with. */
  sealedNotice?(conversation: string, machine: string): { title: string; body: string };
}

const KEY = "notify";

/** Whether the user wants to be called; on unless they turned it off. */
export function notifying(): boolean {
  try {
    return localStorage.getItem(KEY) !== "off";
  } catch {
    return true;
  }
}

export function chooseNotifying(on: boolean): void {
  try {
    if (on) localStorage.removeItem(KEY);
    else localStorage.setItem(KEY, "off");
  } catch {
    // Not kept: the next start calls the user again.
  }
}

/** What a notification about a resident's question is keyed by: a new
 *  question is a new call; none when it asks nothing. A host that only
 *  says it waits is a question too. */
export function askedKey(now: ResidentNow["now"]): string | null {
  return now?.asked?.id ?? (now?.waiting_for_user ? "waiting" : null);
}

/** Where this device keeps the troubles it called about, by hub. */
const TROUBLES_KEY = "troubles.told";
/** A trouble older than this is kept as called about, not called about. */
const TROUBLE_FRESH_MS = 24 * 3_600_000;

/** A trouble as kept: a hub that starts counting again tells new ones. */
const troubleKey = (trouble: Trouble) => `${trouble.id}@${trouble.at}`;

function toldTroubles(): Record<string, string[]> {
  try {
    const kept = JSON.parse(localStorage.getItem(TROUBLES_KEY) ?? "{}") as unknown;
    return kept && typeof kept === "object" ? (kept as Record<string, string[]>) : {};
  } catch {
    return {};
  }
}

function keepTroubles(told: Record<string, string[]>): void {
  try {
    localStorage.setItem(TROUBLES_KEY, JSON.stringify(told));
  } catch {
    // Not kept: the next start learns them again without calling.
  }
}

/** Where this device keeps the seals it called about. */
const SEALS_KEY = "risk.sealed.told";

/** A seal as kept: one event of one conversation. */
const sealKey = (r: ResidentNow) => `${r.about.id}@${r.about.machine}:${r.sealed?.event ?? ""}`;

function toldSeals(): string[] | null {
  try {
    const kept = JSON.parse(localStorage.getItem(SEALS_KEY) ?? "null") as unknown;
    return Array.isArray(kept) ? (kept as string[]) : null;
  } catch {
    return null;
  }
}

function keepSeals(told: string[]): void {
  try {
    localStorage.setItem(SEALS_KEY, JSON.stringify(told));
  } catch {
    // Not kept: the next start learns them again without calling.
  }
}

/** Whether this window shows the conversation at `address`. */
function viewing(address: Address): boolean {
  const place = placeOf(location.hash);
  return place.kind === "talk" && place.address.resident === address.resident && place.address.machine === address.machine;
}

export function startPresence(options: PresenceOptions): void {
  if (!desktopAvailable()) return;
  const { store, words } = options;
  void connectDesktop({
    async onActivation({ route, action }) {
      const target = route ? placeOf(route) : null;
      if (route) location.hash = route;
      if (action === "stop" && target?.kind === "talk") await options.stop(target.address);
    },
    onError(error, notificationId) {
      console.error("World desktop", notificationId, error);
    },
  }).catch((error: unknown) => console.error("Connecting World's desktop", error));

  // Who came into an account this computer or device is logged in to:
  // each called about once, the first look only learns. Managed machines
  // that come in by one code are a batch, called about once while it is
  // not yet seen (`world-network.md`, 受管机器).
  let arrived: Set<string> | null = null;
  effect(() => {
    const world = store.world.get();
    if (!world) return;
    const now = world.accounts.hubs.flatMap((hub) => hub.arrivals.map((arrival) => ({ hub: hub.name, arrival })));
    const key = ({ hub, arrival }: (typeof now)[number]) => `${hub}/${arrival.account}/${arrival.code ? `code:${arrival.code}` : arrival.name}`;
    const before = arrived;
    arrived = new Set(now.map(key));
    if (!before || !notifying()) return;
    const called = new Set<string>();
    for (const one of now.filter((one) => !before.has(key(one)))) {
      if (called.has(key(one))) continue;
      called.add(key(one));
      const where = `${one.hub} ${one.arrival.account}`;
      void call(`arrived:${key(one)}`, {
        title: one.arrival.code ? words.arrivedManaged(where) : words.arrived(one.arrival.name, one.arrival.device, where),
        body: words.arrivedBody,
        route: link({ kind: "account" }),
        actions: [{ id: "open", title: words.open }],
      });
    }
  });

  // What others did to machines an account here holds, each called about
  // once; the first look only learns.
  let noticed: Set<string> | null = null;
  effect(() => {
    const world = store.world.get();
    if (!world) return;
    const now = world.accounts.hubs.flatMap((hub) => (hub.machine_notices ?? []).map((notice) => ({ hub: hub.name, notice })));
    const key = ({ hub, notice }: (typeof now)[number]) => `${hub}/${notice.account}/${notice.id}`;
    const before = noticed;
    noticed = new Set(now.map(key));
    if (!before || !notifying()) return;
    for (const one of now.filter((one) => !before.has(key(one)))) {
      const gone = one.notice.action.kind === "remove" || (one.notice.action.kind === "share" && !one.notice.action.shared && one.notice.action.to === one.notice.account);
      const name = one.notice.action.kind === "rename" ? one.notice.action.to : one.notice.machine;
      void call(`machine:${key(one)}`, {
        title: words.machineNotice(one.notice),
        body: `${one.hub} ${one.notice.account}`,
        route: gone ? link({ kind: "machines" }) : link({ kind: "machine", name }),
        actions: [{ id: "open", title: words.open }],
      });
    }
  });

  // What went wrong, on every network this device is on: each trouble
  // called about once, kept across starts; a hub's first look only learns,
  // and one older than a day is only kept.
  effect(() => {
    const world = store.whole.get();
    if (!world) return;
    const several = world.accounts.hubs.length > 1;
    const told = toldTroubles();
    const now = Date.now();
    let changed = false;
    for (const hub of world.accounts.hubs) {
      if (!hub.health) continue;
      const troubles = shownTroubles(hub);
      const keys = troubles.map(troubleKey);
      const before = told[hub.hub];
      told[hub.hub] = keys;
      changed ||= !before || keys.some((key) => !before.includes(key)) || before.length !== keys.length;
      if (!before || !notifying()) continue;
      for (const trouble of troubles) {
        if (before.includes(troubleKey(trouble)) || now - Date.parse(trouble.at) > TROUBLE_FRESH_MS) continue;
        const route = trouble.machine ? link({ kind: "machine", name: trouble.machine }) : link({ kind: "machines", alerts: true });
        void callAlways(`trouble:${hub.hub}/${troubleKey(trouble)}`, {
          title: words.troubles.title(trouble),
          body: [words.troubles.detail(trouble), several ? hub.name : ""].filter(Boolean).join("\n"),
          route,
          actions: [{ id: "open", title: words.open }],
        }, () => location.hash === route);
      }
    }
    if (changed) keepTroubles(told);
  });

  // A conversation on a machine this device holds, sealed for what
  // Claude's safety classifier did: each event called about once, kept
  // across starts; the first look only learns, and one older than a day is
  // only kept (`agent-pause-risk-control`).
  effect(() => {
    const world = store.world.get();
    if (!world || !options.holds || !options.sealedNotice) return;
    const sealed = residentsOf(world, true).filter((r) => r.sealed && options.holds!(r.about.machine));
    const before = toldSeals();
    const keys = sealed.map(sealKey);
    if (!before || keys.some((key) => !before.includes(key))) keepSeals([...new Set([...(before ?? []), ...keys])].slice(-512));
    if (!before || !notifying()) return;
    const now = Date.now();
    for (const r of sealed) {
      if (before.includes(sealKey(r)) || now - Date.parse(r.sealed!.at) > TROUBLE_FRESH_MS) continue;
      const address = { resident: r.about.id, machine: r.about.machine };
      const notice = options.sealedNotice(options.someone(r), r.about.machine);
      void callAlways(`sealed:${sealKey(r)}`, {
        title: notice.title,
        body: notice.body,
        route: talkLink(address),
        actions: [{ id: "open", title: words.open }],
      }, () => viewing(address));
    }
  });

  // The networks dissolved, each called about once; the first look only
  // learns, and the window says them itself when it opens.
  let dissolved: Set<string> | null = null;
  effect(() => {
    const world = store.world.get();
    if (!world) return;
    const now = world.accounts.dissolved ?? [];
    const key = (one: (typeof now)[number]) => `${one.hub}@${one.at}`;
    const before = dissolved;
    dissolved = new Set(now.map(key));
    if (!before || !notifying()) return;
    const fresh = now.filter((one) => !before.has(key(one)));
    if (!fresh.length) return;
    void call(`dissolved:${fresh.map(key).join(",")}`, {
      title: words.dissolved([...new Set(fresh.map((one) => one.hub))]),
      body: words.dissolvedBody,
      route: link({ kind: "machines" }),
      actions: [{ id: "open", title: words.open }],
    });
  });

  // What each conversation was last seen doing; the first look only learns.
  let seen: Map<string, { asked: string | null; busy: boolean; told: string | null }> | null = null;
  const shown = new Map<string, string>();
  const key = (r: ResidentNow) => `${r.about.id}@${r.about.machine}`;

  effect(() => {
    const world = store.world.get();
    if (!world) return;
    const residents = residentsOf(world);
    const before = seen;
    seen = new Map(residents.map((r) => [key(r), { asked: askedKey(r.now), busy: r.now?.activity === "busy", told: r.now?.told?.id ?? null }]));
    for (const r of residents) {
      const id = key(r);
      const now = seen.get(id)!;
      const was = before?.get(id);
      // What a notification called for no longer holds: it is taken back.
      if (now.asked !== (was?.asked ?? null) && shown.has(`${id}:asked`)) {
        void dismissDesktopNotice(shown.get(`${id}:asked`)!).catch(() => {});
        shown.delete(`${id}:asked`);
      }
      if (!before || !notifying()) continue;
      const address = { resident: r.about.id, machine: r.about.machine };
      if (now.asked && now.asked !== was?.asked) {
        const asked = r.now?.asked;
        void call(`${id}:asked`, {
          title: words.asked(options.someone(r), asked?.what ?? "waiting"),
          body: asked?.text ?? "",
          route: talkLink(address),
          actions: [{ id: "open", title: words.open }],
        }, address);
      } else if (was && now.told && now.told !== was.told && r.now?.told && r.now.told.status !== "info") {
        // What a colleague told the user; what can wait is not pushed, it
        // waits in the conversation. Only what is said while the
        // conversation is in view of this window: one that first appears is
        // learned, not called about.
        const told = r.now.told;
        void call(`${id}:told`, {
          title: told.status === "urgent" ? words.urgent(options.someone(r)) : words.finished(options.someone(r)),
          body: told.text,
          route: talkLink(address),
          actions: [{ id: "open", title: words.open }],
        }, address);
      } else if (was?.busy && !now.busy && !now.asked && r.about.world_started && endedUntold(r.now)
          && (r.now?.last_heard_user === true || r.about.origin.kind === "user")) {
        // Only conversations opened through the World: one the user opened
        // in an editor or an app is in front of them there.
        void call(`${id}:finished`, {
          title: words.finished(options.someone(r)),
          body: r.now?.last_compacted ? words.compacted : (r.now?.last_said ?? ""),
          route: talkLink(address),
          actions: [{ id: "open", title: words.open }],
        }, address);
      }
    }
  });

  /** Whether the turn that just ended is an answer the user is called
   *  about: one the user's words began, unless a colleague answered them in
   *  it through `message_user`. A node that does not say whose words began
   *  it is taken as before. */
  function endedUntold(now: ResidentNow["now"]): boolean {
    if (!now || now.last_heard_user === false) return false;
    return !now.told?.turn || now.told.turn !== now.last_turn;
  }

  /** Calls the user of what is not the workbench's, unless the window is in
   *  front of them showing what it is about. */
  async function callAlways(id: string, notice: { title: string; body: string; route: string; actions: { id: string; title: string }[] }, showing: () => boolean): Promise<void> {
    const presence = await getWindowPresence();
    if (presence.focused && showing()) return;
    const previous = shown.get(id);
    if (previous) await dismissDesktopNotice(previous).catch(() => {});
    shown.set(id, await notifyDesktop(notice));
  }

  /** Calls the user, unless the window is in front of them already, and,
   *  for what the conversation at `about` says, shows that conversation. */
  async function call(id: string, notice: { title: string; body: string; route: string; actions: { id: string; title: string; quiet?: boolean }[] }, about?: Address): Promise<void> {
    // What a conversation asks or answers is the workbench's (`world-layers.md`);
    // what happens to the networks and machines is called about in Connect too.
    if (about && !workbenchShown.on.peek()) return;
    const presence = await getWindowPresence();
    if (presence.focused && (!about || viewing(about))) return;
    const previous = shown.get(id);
    if (previous) await dismissDesktopNotice(previous).catch(() => {});
    shown.set(id, await notifyDesktop(notice));
  }
}
