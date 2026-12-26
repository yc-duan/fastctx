// Nodes decide which colleagues follow a deleted requester. Show what
// this device knows, including colleagues moved to other projects.
import type { Address } from "../world/events";
import type { WorldNow } from "../world/bridge";
import type { ResidentNow } from "../world/world";
import { residentsOf, unreachedOf } from "./store";
import { families, key } from "./talk-families";

export function colleaguesAsked(world: WorldNow | null, address: Address): number {
  const all = [...residentsOf(world, true), ...unreachedOf(world, true)];
  return families(world, all, false).byAddress.get(key(address))?.team.count ?? 0;
}

/** Only suppress a second request when the requester is itself being deleted. */
export function deletionRoots(world: WorldNow | null, selected: ResidentNow[]): ResidentNow[] {
  return families(world, selected, false).roots.map((branch) => branch.row);
}
