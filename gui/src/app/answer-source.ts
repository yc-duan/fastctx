// Machine and account names can be reused while a device is away.
// A missing directory says nothing. A different registration does.
import type { WorldNow } from "../world/bridge";
import { indexOf } from "./world-index";

export interface Source {
  hub: string;
  key: string;
  added: string;
  readers: { name: string; opened: string }[];
}

export function sourcesOf(world: WorldNow, machine: string): Source[] {
  const [bare, network] = machine.split(".");
  const sources: Source[] = [];
  for (const { hub, computer, accounts } of indexOf(world).hubs.values()) {
    if (network && hub.name !== network) continue;
    const member = computer.get(bare!);
    if (!member) continue;
    const readers = hub.logins.flatMap((name) => {
      const account = accounts.get(name);
      return account ? [{ name, opened: account.opened }] : [];
    });
    sources.push({ hub: hub.hub, key: member.key, added: member.added, readers });
  }
  return sources;
}

/** Check the previous answer before merging a partial offline listing.
 * Otherwise it would inherit the replacement's identity on the next save. */
export function replaced(world: WorldNow, machine: string, sources: Source[] | undefined): boolean {
  if (!sources?.length) return false;
  const bare = machine.split(".")[0]!;
  const hubs = indexOf(world).hubs;
  return sources.some((source) => {
    const current = hubs.get(source.hub);
    if (!current) return false;
    const member = current.computer.get(bare);
    if (member && (member.key !== source.key || member.added !== source.added)) return true;
    return source.readers.some(({ name, opened }) => {
      const account = current.accounts.get(name);
      return !!account && account.opened !== opened;
    });
  });
}

export function readSources(value: unknown): Source[] {
  if (!Array.isArray(value)) return [];
  return value.filter((s) => s && typeof s.hub === "string" && typeof s.key === "string" &&
    typeof s.added === "string" && Array.isArray(s.readers) && s.readers.every((r: unknown) =>
      r && typeof r === "object" && "name" in r && typeof r.name === "string" && "opened" in r && typeof r.opened === "string"));
}
