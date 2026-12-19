import type { Address } from "../world/events";
import type { WorldNow } from "../world/bridge";
import { indexOf, pair } from "./world-index";
import type { Place } from "./places";

/** Checking a known affiliation is separate from judging reachability.
 *  An incomplete listing for a disconnected machine proves neither loss
 *  of access nor deletion. */
export function inNetwork(whole: WorldNow | null, view: WorldNow | null, address: Address, legacy = false): boolean {
  if (!view || !whole) return !legacy;
  const key = pair(address.machine, address.resident);
  if (indexOf(view).residents.has(key)) return true;
  if (indexOf(whole).residents.has(key)) return false;
  return !legacy || whole.accounts.hubs.length < 2;
}

/** Return to the corresponding section, without carrying an object or
 *  an editor belonging to the previous network into the new one. */
export function afterSwitch(place: Place, focus: Address | null): Place {
  switch (place.kind) {
    case "talk":
    case "talk-history":
      return focus ? { kind: "talk", address: focus } : { kind: "home" };
    case "talks":
      return { kind: "talks", town: null };
    case "project":
    case "history":
      return { kind: "projects" };
    case "machine":
      return { kind: "machines" };
    case "machines": {
      const { focus: _focus, ...section } = place;
      return section;
    }
    case "usage":
      return { kind: "agents", machine: null };
    case "agents":
      return { ...place, machine: null };
    case "file":
    case "files":
      return { kind: "activity" };
    case "storage":
      return place.tab ? { kind: "storage", tab: place.tab } : { kind: "storage" };
    default:
      return place;
  }
}
