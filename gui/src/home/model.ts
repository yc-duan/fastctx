import { addressOf, jobsOf, residentsOf } from "../app/store";
import { pair } from "../app/world-index";
import type { WorldNow } from "../world/bridge";
import type { Address } from "../world/events";
import type { ResidentNow } from "../world/world";

export const keyOf = ({ machine, resident }: Address) => pair(machine, resident);
export const waited = (r: ResidentNow) => r.now?.waiting_since ?? r.now?.asked?.at ?? r.now?.since ?? r.about.born_at;

const requests = new WeakMap<WorldNow, ResidentNow[]>();

/** The sidebar and the page count the same outstanding requests. A machine's
 *  last known conversations can still be opened but cannot report live work. */
export function requestsOf(world: WorldNow | null): readonly ResidentNow[] {
  if (!world) return [];
  const known = requests.get(world);
  if (known) return known;
  const waiting = residentsOf(world).filter((r) => !r.sealed && !r.benched && !r.stopped && (r.now?.waiting_for_user || r.now?.asked));
  waiting.sort((a, b) => Date.parse(waited(a)) - Date.parse(waited(b)));
  requests.set(world, waiting);
  return waiting;
}

export interface Worker {
  resident: ResidentNow;
  called: boolean;
}

/** Keep colleagues next to their caller, even for nested calls. Each active
 *  conversation has a single row, including during a partial refresh. */
function group(busy: ResidentNow[]): Worker[] {
  const active = new Set(busy.map((r) => keyOf(addressOf(r))));
  const children = new Map<string, ResidentNow[]>();
  const roots: ResidentNow[] = [];
  for (const r of busy) {
    const origin = r.about.origin;
    const parent = origin.kind === "colleague" && keyOf(origin.asked_by);
    if (parent && active.has(parent)) {
      if (!children.has(parent)) children.set(parent, []);
      children.get(parent)!.push(r);
    } else roots.push(r);
  }
  const rows: Worker[] = [];
  const visit = (root: ResidentNow) => {
    const todo = [root];
    while (todo.length) {
      const resident = todo.pop()!;
      const key = keyOf(addressOf(resident));
      if (!active.delete(key)) continue;
      rows.push({ resident, called: resident !== root });
      const group = children.get(key);
      if (group) for (let i = group.length - 1; i >= 0; i--) todo.push(group[i]!);
    }
  };
  for (const root of roots) visit(root);
  if (active.size) for (const r of busy) if (active.has(keyOf(addressOf(r)))) visit(r);
  return rows;
}

export function workOf(world: WorldNow) {
  const waiting = requestsOf(world);
  const asked = new Set(waiting);
  const busy = residentsOf(world)
    .filter((r) => !asked.has(r) && !r.benched && !r.sealed && !r.stopped && r.now && (r.turn_queued || r.now.activity === "busy"))
    .sort((a, b) => Date.parse(a.now!.since) - Date.parse(b.now!.since));
  return {
    waiting,
    workers: group(busy),
    jobs: jobsOf(world).sort((a, b) => Date.parse(a.started_at) - Date.parse(b.started_at)),
    missing: world.who.machines.filter((one) => one.kind === "no_answer").length,
  };
}
