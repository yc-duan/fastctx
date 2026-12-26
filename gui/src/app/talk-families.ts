// Navigation groups only within a visible account and project. Deletion
// also follows assignments whose conversations later changed projects.
import type { WorldNow } from "../world/bridge";
import type { TeamState } from "../teams/model";
import type { Address } from "../world/events";
import type { ResidentNow } from "../world/world";
import { addressOf, bareName, isUnreached } from "./store";
import { indexOf, pair } from "./world-index";

export interface Branch {
  row: ResidentNow;
  key: string;
  parent: Branch | null;
  children: Branch[];
  state: TeamState;
  busy: boolean;
  waiting: boolean;
  team: { count: number; busy: number; waiting: number; queued: number };
}

export interface Families {
  roots: Branch[];
  byAddress: Map<string, Branch>;
}

export const key = (a: Address): string => pair(a.machine, a.resident);
const local = (a: Address): string => pair(bareName(a.machine), a.resident);

/** A row group is already in recency order. Insert a branch when first
 *  seeing any of its members, so a recent assignment keeps its parent near. */
export function families(world: WorldNow | null, rows: ResidentNow[], separateProjects = true): Families {
  const byAddress = new Map<string, Branch>();
  const byLocal = new Map<string, Branch | null>();
  const requesters = new Set<string>();
  for (const { about } of rows) {
    if (about.origin.kind === "colleague") requesters.add(about.origin.asked_by.resident);
  }
  for (const row of rows) {
    const address = addressOf(row);
    const id = key(address);
    if (byAddress.has(id)) continue;
    const away = isUnreached(world, row);
    const live = !row.sealed && !row.removed && !row.stopped && !row.benched && !away;
    const waiting = live && !!(row.now?.waiting_for_user || row.now?.asked);
    const queued = live && !waiting && row.turn_queued;
    const busy = live && !waiting && !queued && row.now?.activity === "busy";
    const issue = !!(row.sealed || row.stopped || row.now?.trouble || row.team_goal?.status === "blocked"
      || row.now?.last_end?.how === "failed" || row.now?.last_end?.how === "interrupted");
    const state = waiting ? "waiting" : busy ? "working" : queued ? "queued" : away ? "offline" : issue ? "issue" : "quiet";
    const branch: Branch = {
      row, key: id, parent: null, children: [], state, waiting, busy,
      team: { count: 0, busy: 0, waiting: 0, queued: 0 },
    };
    byAddress.set(id, branch);
    if (!requesters.has(address.resident)) continue;
    const names = world ? indexOf(world).computer.get(bareName(address.machine))?.was : null;
    for (const name of [bareName(address.machine), ...(names ?? [])]) {
      const alias = pair(name, address.resident);
      if (byLocal.get(alias) !== branch) byLocal.set(alias, byLocal.has(alias) ? null : branch);
    }
  }
  const roots: Branch[] = [];
  const placed = new Set<Branch>();
  for (const start of byAddress.values()) {
    if (placed.has(start)) continue;
    const path = new Set<Branch>();
    let branch = start;
    while (!placed.has(branch)) {
      path.add(branch);
      placed.add(branch);
      const origin = branch.row.about.origin;
      const asker = origin.kind === "colleague" ? origin.asked_by : null;
      const parent: Branch | null | undefined = asker && (byAddress.get(key(asker)) ?? byLocal.get(local(asker)));
      if (!parent || (separateProjects && parent.row.town !== branch.row.town) || path.has(parent)) {
        roots.push(branch);
        break;
      }
      branch.parent = parent;
      parent.children.push(branch);
      branch = parent;
    }
  }
  // Fold each row once. No per-tick scanning of closed branches.
  const order = roots.slice();
  for (const branch of order) for (const child of branch.children) order.push(child);
  for (const branch of order.reverse()) {
    const team = branch.parent?.team;
    if (!team) continue;
    countBranch(team, branch);
  }
  return { roots, byAddress };
}

export function countBranch(team: Branch["team"], branch: Branch): void {
  team.count += 1 + branch.team.count;
  team.busy += Number(branch.busy) + branch.team.busy;
  team.waiting += Number(branch.waiting) + branch.team.waiting;
  team.queued += Number(branch.state === "queued") + branch.team.queued;
}
