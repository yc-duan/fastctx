// Keep project membership and ordering independent of the way a row is
// drawn. An old local preview alone cannot bring back a deleted folder.
import type { ResidentNow } from "../world/world";
import type { WorldNow } from "../world/bridge";
import { isUnreached, unreachedFor } from "./store";
import { groupsOf, residentIn, type Group } from "./reach";

export interface Folder {
  town: string;
  name: string;
  known: boolean;
  inside: ResidentNow[];
}

interface Section {
  group: Group | null;
  folders: Folder[];
  outside: ResidentNow[];
  asking: boolean;
}

export function sections(world: WorldNow | null, listed: ResidentNow[]): Section[] {
  const groups = groupsOf(world);
  const names = new Map(world?.towns.map((t) => [t.town, t.record.name]));
  const together = (group: Group | null, towns: string[], conversations: ResidentNow[]): Section => {
    const folders = new Map<string, Folder>();
    for (const town of towns) folders.set(town, { town, name: names.get(town) ?? town, known: true, inside: [] });
    for (const r of conversations) {
      const town = r.town;
      if (town && !names.has(town) && !folders.has(town) && !isUnreached(world, r)) {
        folders.set(town, { town, name: town, known: false, inside: [] });
      }
    }
    const outside: ResidentNow[] = [];
    for (const r of conversations) {
      const folder = r.town && folders.get(r.town);
      if (folder) folder.inside.push(r);
      else if (!r.town || !names.has(r.town)) outside.push(r);
    }
    return { group, folders: [...folders.values()], outside, asking: conversations.some((r) => r.now?.waiting_for_user) };
  };
  if (!world || groups.length <= 1) return [together(null, groups[0]?.towns ?? [...names.keys()], listed)];
  return groups.map((group) => together(group, group.towns,
    listed.filter((r) => residentIn(world, group, r) || unreachedFor(world, r, group.login))));
}

/** Older releases kept a single list of closed names. Use it as the
 *  starting point until the user chooses differently on this network. */
export class Folders {
  private network = "";
  private closed = new Set<string>();

  select(network: string): void {
    const key = `fastctx.sidebar.folders/${network}`;
    if (this.network === key) return;
    this.network = key;
    this.closed.clear();
    try {
      const saved: unknown = JSON.parse(localStorage.getItem(key) ?? localStorage.getItem("folded") ?? "[]");
      if (Array.isArray(saved)) for (const name of saved) if (typeof name === "string") this.closed.add(name);
    } catch {
      // Unavailable preferences only affect this view.
    }
  }

  has(name: string): boolean {
    return this.closed.has(name);
  }

  toggle(name: string): boolean {
    const open = this.closed.delete(name);
    if (!open) this.closed.add(name);
    try {
      localStorage.setItem(this.network, JSON.stringify([...this.closed]));
    } catch {
      // Keep the choice for the rest of this session.
    }
    return open;
  }
}
