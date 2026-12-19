import { type Store, residentsOf, unreachedOf } from "../app/store";
import { assistantsOf, inNoNetwork, machinesOf } from "../app/reach";
import { effect, signal } from "../app/signals";
import type { MachinesWords } from "../app/account-words";
import type { Page } from "../app/shell";
import { recentTurns, type WorldNow } from "../world/bridge";
import type { VersionMismatch } from "../world/renewal";
import type { Away, WorldState } from "./model";
import { currentAway } from "./network";
import { HomePage, type HomeOptions } from "./page";
import { Overview } from "./overview";
import { Recent } from "./recent";

interface Options extends Omit<HomeOptions, "drawing" | "lastVisit" | "choose" | "retry"> {
  store: Store;
  machines: MachinesWords;
  mismatch(): VersionMismatch | null;
  specimen?: { lastVisit: Date; away: Away | null };
}

function lastRead(key: string, single: boolean): Date | null {
  try {
    const value = localStorage.getItem(key) ?? (single ? localStorage.getItem("lastSeen") : null);
    const date = value ? new Date(Number(value)) : null;
    return date && Number.isFinite(+date) ? date : null;
  } catch {
    return null;
  }
}

/** Keep a separate visit boundary for each network and stop background
 *  history reads when the reader changes pages. */
export function frontPage(options: Options): Page {
  const { store, specimen } = options;
  const drawing = new Overview(options.machines);
  const lately = signal(false);
  let key = "";
  let lastVisit = specimen?.lastVisit ?? null;
  let recent: Recent | null = null;
  let previous: WorldNow | null = null;
  let state: WorldState | null = null;
  let marked = 0;
  let left = false;

  const mark = (force = false) => {
    if (!store.live || !key || store.trouble.peek() || document.visibilityState !== "visible") return;
    const away = state?.away;
    if (lastVisit && (!lately.peek() || !away || away.pending || away.trouble ||
        away.unasked.some((entry) => !entry.offline))) return;
    const now = Date.now();
    if (!force && now - marked < 30_000) return;
    marked = now;
    try {
      localStorage.setItem(key, String(now));
      localStorage.removeItem("lastSeen");
    } catch {
      // Visits are optional when device storage is unavailable.
    }
  };

  const page = new HomePage({
    ...options,
    get lastVisit() { return lastVisit; },
    drawing: drawing.element,
    choose: (show) => lately.set(show),
    retry: () => {
      recent?.refresh();
      updateAway();
    },
  });

  const updateAway = () => {
    if (left || !lately.peek() || !state || !previous) return;
    const away = recent?.away ?? specimen?.away ?? null;
    state = { ...state, away: currentAway(away, store.whole.peek(), previous) };
    page.update(state, store.clock.peek());
  };

  const stop = effect(() => {
    const world = store.world.get();
    const trouble = store.trouble.get();
    const now = store.clock.get();
    const history = lately.get();
    if (key && world && key !== `lastSeen:${world.accounts.hubs[0]?.hub ?? "local"}`) return;
    if (world && (world !== previous || !state)) {
      previous = world;
      if (!key && store.live) {
        key = `lastSeen:${world.accounts.hubs[0]?.hub ?? "local"}`;
        lastVisit = lastRead(key, (store.whole.peek()?.accounts.hubs.length ?? 0) < 2);
        if (!lastVisit) {
          mark();
          lastVisit = new Date();
        }
        recent = new Recent(lastVisit, recentTurns, updateAway);
      }
      state = {
        here: world.here, machines: world.who.machines,
        known: [...residentsOf(world, true), ...unreachedOf(world, true)], others: world.who.others ?? [],
        nodes: machinesOf(world), assisting: new Map(assistantsOf(world).map((one) => [one.machine, one.owner ?? ""])),
        towns: world.towns, away: null,
      };
    }
    if (world && state) {
      const alone = inNoNetwork(world);
      page.showDrawing(!alone);
      if (history) {
        if (!state.away) {
          recent?.show(world, state.known);
          state.away = currentAway(recent?.away ?? specimen?.away ?? null, store.whole.peek(), world);
        }
      } else {
        recent?.hide();
        state.away = null;
        if (!alone) drawing.update(world);
      }
      page.update(state, now);
      mark();
    }
    if (trouble) page.unreachable(trouble, now, options.mismatch());
  });
  return {
    element: page.element,
    title: options.words.world,
    leave() {
      left = true;
      recent?.hide();
      stop();
      page.dispose();
      drawing.dispose();
      mark(true);
    },
  };
}
