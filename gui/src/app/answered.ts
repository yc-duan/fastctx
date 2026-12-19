// Last-known content survives a machine that does not answer. A machine's own
// answer replaces what is kept of it, and the directory's word that the
// account reads it no more releases it, as an explicit deletion does.

import { loginsOf } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import type { Address } from "../world/events";
import type { ResidentNow } from "../world/world";
import { assistingOwner } from "./reach";
import { readSources, replaced, sourcesOf, type Source } from "./answer-source";
import { isUnreached, machineReach } from "./reachability";
import { indexOf } from "./world-index";

interface Answered {
  residents: ResidentNow[];
  sources?: Source[];
  logins: { hub: string; account: string }[] | null;
  assisting: string | null;
}

const lastAnswered = new Map<string, Answered>();
const identities = new WeakMap<Answered, Set<string>>();
const keptKey = "fastctx.last-answered";

function loginsThere(world: WorldNow, machine: string): { hub: string; account: string }[] {
  const [bare, network] = machine.split(".");
  return [...indexOf(world).hubs.values()]
    .filter(({ hub }) => !network || hub.name === network)
    .flatMap(({ hub, computer }) => (computer.get(bare!)?.logins ?? []).map((account) => ({ hub: hub.hub, account })));
}

/** A machine's answer is what it keeps now: a conversation it no longer
 *  lists was deleted there, or moved, and is kept no more. A machine the
 *  account reads no more, by the directory's own word (its assistance ended
 *  for good, it left the network, the grant was taken back), keeps nothing. */
export function remember(world: WorldNow): void {
  for (const [machine, kept] of lastAnswered) {
    if (replaced(world, machine, kept.sources)) lastAnswered.delete(machine);
  }
  const answered = (machine: string, residents: ResidentNow[], whole: boolean) => {
    const previous = lastAnswered.get(machine);
    const named = new Set(residents.map((resident) => resident.about.id));
    // A partial list may add rows but must not reattribute the existing
    // ones to a different login while their machine is unreachable.
    const logins = !whole && previous?.logins?.length ? previous.logins : loginsThere(world, machine);
    const sources = !whole && previous?.sources?.length ? previous.sources : sourcesOf(world, machine);
    lastAnswered.set(machine, {
      sources: sources.length ? sources : (previous?.sources ?? []),
      residents: whole
        ? residents
        : [...residents, ...(previous?.residents.filter((resident) => !named.has(resident.about.id)) ?? [])],
      logins: logins.length ? logins : (previous?.logins ?? []),
      assisting: assistingOwner(world, machine) ?? previous?.assisting ?? null,
    });
  };
  for (const machine of world.who.machines) {
    if (machine.kind === "answered") answered(machine.reply.machine, machine.reply.residents, true);
    // What the copies here have of a machine away may be less than it keeps:
    // added to what was kept of it, never put in its place.
    if (machine.kind === "offline" && machine.last) answered(machine.machine, machine.last.residents, false);
  }
  for (const machine of [...lastAnswered.keys()]) {
    if (machineReach(world, machine) === "not_granted") lastAnswered.delete(machine);
  }
}

export function knownMachines(): string[] {
  return [...lastAnswered.keys()];
}

export function recall(): void {
  try {
    const kept = JSON.parse(localStorage.getItem(keptKey) ?? "{}") as Record<string, unknown>;
    // Only conversations that read as ones are taken back: one kept by
    // another version, or damaged, is left for the node's own listing.
    const whole = (resident: unknown): resident is ResidentNow => {
      const about = (resident as ResidentNow | null)?.about;
      return !!about && typeof about === "object" && typeof about.id === "string" && typeof about.machine === "string";
    };
    for (const [machine, one] of Object.entries(kept)) {
      if (Array.isArray(one)) lastAnswered.set(machine, { residents: one.filter(whole), logins: null, assisting: null });
      else if (one && typeof one === "object" && Array.isArray((one as Answered).residents)) {
        const { residents, logins, assisting, sources } = one as Answered;
        lastAnswered.set(machine, { sources: readSources(sources), residents: residents.filter(whole), logins: Array.isArray(logins) ? logins : null, assisting: typeof assisting === "string" ? assisting : null });
      }
    }
  } catch {
    // Unavailable storage does not change the current World's conclusions.
  }
}

export function keep(): void {
  try {
    localStorage.setItem(keptKey, JSON.stringify(Object.fromEntries(lastAnswered)));
  } catch {
    // A later window starts from the node's listing when storage is unavailable.
  }
}

function accountsFor(world: WorldNow, resident: ResidentNow, kept: Answered): { hub: string; account: string }[] {
  const acting = resident.about.acting;
  if (acting && acting.kind !== "here") return acting.accounts;
  const named = loginsThere(world, resident.about.machine);
  if (!kept.logins?.length) return named;
  if (!named.length) return kept.logins;
  return kept.logins.filter((old) => named.some((now) => now.hub === old.hub && now.account === old.account));
}

/** Content not in this answer is retained without declaring its machine gone. */
export function unreachedOf(world: WorldNow | null, archived = false): ResidentNow[] {
  if (!world) return [];
  const ours = loginsOf(world.accounts);
  const current = new Set([...indexOf(world).residents.values()].map((resident) => resident.about.id));
  return [...lastAnswered.entries()].flatMap(([machine, kept]) =>
    machine === world.here ? [] : kept.residents.filter((resident) =>
      (archived || !resident.removed) && !current.has(resident.about.id) &&
      accountsFor(world, resident, kept).some((account) => ours.some((login) => login.hub === account.hub && login.account === account.account)),
    ),
  );
}

/** Historical attribution names retained content; it does not establish current permission. */
export function assistedBy(world: WorldNow | null, resident: ResidentNow): string | null {
  return assistingOwner(world, resident.about.machine) ?? (isUnreached(world, resident) ? (lastAnswered.get(resident.about.machine)?.assisting ?? null) : null);
}

/** Keeps last-known conversations under their account while its current listing is incomplete. */
export function unreachedFor(world: WorldNow | null, resident: ResidentNow, login: { hub: string; account: string }): boolean {
  if (!world || !isUnreached(world, resident)) return false;
  const kept = lastAnswered.get(resident.about.machine);
  if (!kept) return false;
  let ids = identities.get(kept);
  if (!ids) {
    ids = new Set(kept.residents.map((r) => r.about.id));
    identities.set(kept, ids);
  }
  return ids.has(resident.about.id) && accountsFor(world, resident, kept).some((account) => account.hub === login.hub && account.account === login.account);
}

export function forgetAnswered(): void {
  lastAnswered.clear();
  keep();
}

/** Removes this device's retained content after an explicit deletion or local forget. */
export function letGo(address: Address): void {
  // A renamed or relocated conversation can also be retained under its earlier machine name.
  for (const [machine, kept] of lastAnswered) {
    const residents = kept.residents.filter((resident) => resident.about.id !== address.resident);
    if (residents.length === kept.residents.length) continue;
    if (residents.length) lastAnswered.set(machine, { ...kept, residents });
    else lastAnswered.delete(machine);
  }
  keep();
}
