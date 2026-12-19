// The networks this device is in, and the one the interface shows
// (`world-gui.md`, 界面的结构): the name at the top of the sidebar is the
// network's, its server's name; pressed, it lists every network this
// device is in, and choosing one shows that network alone: its map,
// machines, projects and conversations. The choice is kept on this device.
// A computer in no network is a world of one, named after itself.

import type { HubAccounts } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import type { MachineWho, ResidentNow, WhoReply } from "../world/world";
import { indexOf, pair } from "./world-index";

const KEPT = "network";

export interface Network {
  hub: string;
  name: string;
  /** Whether one of this device's accounts there is its administrator. */
  admin: boolean;
  /** The accounts this device is logged in to there. */
  logins: string[];
  online: boolean;
  /** How many machines of it this device reaches. */
  machines: number;
  addresses: string[];
}

export function networksOf(world: WorldNow | null): Network[] {
  return (world?.accounts.hubs ?? []).map((hub) => ({
    hub: hub.hub,
    name: hub.name,
    admin: hub.accounts.some((account) => account.level === "super" && hub.logins.includes(account.name)),
    logins: hub.logins,
    online: hub.link.kind === "online",
    machines: world?.nodes.hubs.find((nodes) => nodes.hub === hub.hub)?.machines.length ?? 0,
    addresses: hub.addresses,
  }));
}

export function chosenNetwork(): string | null {
  try {
    return localStorage.getItem(KEPT);
  } catch {
    return null;
  }
}

export function keepNetwork(hub: string): void {
  try {
    localStorage.setItem(KEPT, hub);
  } catch {
    // Not kept: the first network is shown next time.
  }
}

/** The network shown: the one chosen on this device while it is still in
 *  it, else the first. */
export function shownNetwork(world: WorldNow | null): string | null {
  const hubs = world?.accounts.hubs ?? [];
  const chosen = chosenNetwork();
  return hubs.find((hub) => hub.hub === chosen)?.hub ?? hubs[0]?.hub ?? null;
}


/** The World as one network shows it. With one network or none it is the
 *  World as it was read. */
export function viewOf(world: WorldNow, hub: string | null): WorldNow {
  const hubs = world.accounts.hubs;
  if (hubs.length < 2 || hub === null) return world;
  const shown = hubs.find((one) => one.hub === hub);
  if (!shown) return world;
  const otherNetworks = hubs.filter((one) => one.hub !== hub);
  const nodes = world.nodes.hubs.find((one) => one.hub === hub);
  const local = indexOf(world);
  const presence = local.presence;
  // Only an explicit Look decision can place a machine exclusively in another network.
  const keepsMachine = (name: string) => {
    if (name === world.here) return true;
    const known = presence.get(name);
    const on = known?.hubs.find((one) => one.hub === hub);
    return !on || on.access !== "not_granted" || !on.current || !known!.hubs.some((one) => one.hub !== hub && one.access === "granted");
  };
  // A project belongs to the network whose server keeps its ledger; one no
  // server knows is this computer's own and shows in every network.
  const elsewhere = new Set(otherNetworks.flatMap((one) => one.projects.map((project) => project.name)));
  const own = new Set(shown.projects.map((project) => project.name));
  const keepsTown = (town: string | null) => !town || own.has(town) || !elsewhere.has(town);
  const keepsResident = (resident: ResidentNow) =>
    keepsTown(resident.town) && (resident.about.acting.kind === "here" || resident.about.acting.accounts.some((account) => account.hub === hub));
  const towns = world.towns.filter((town) => keepsTown(town.town));
  const scope = world.who.scope.kind === "world" ? { ...world.who.scope, towns } : world.who.scope;
  const visible = new Set<string>();
  const members = new Set(shown.members.map((one) => one.name));
  const elsewhereMachines = new Set(otherNetworks.flatMap((one) => one.members.map((member) => member.name)));
  const select = (reply: WhoReply): WhoReply => {
    const residents = reply.residents.filter(keepsResident);
    const jobs = reply.jobs.filter((job) => {
      if (!keepsTown(job.town ?? null) || (job.account && job.account.hub !== hub)) return false;
      const owner = "resident" in job.owner ? local.residents.get(pair(job.owner.machine, job.owner.resident)) : null;
      if (owner) return keepsResident(owner);
      if (job.account || job.town || job.machine === world.here) return true;
      const [bare, written] = job.machine.split(".");
      if (written) return written === shown.name;
      return members.has(bare!) || !elsewhereMachines.has(bare!);
    });
    for (const one of residents) visible.add(one.about.id);
    for (const job of jobs) visible.add(job.job);
    if (residents.length === reply.residents.length && jobs.length === reply.jobs.length) return reply;
    return { ...reply, residents, jobs };
  };
  const who = (machine: MachineWho): MachineWho | null => {
    const name = machine.kind === "answered" ? machine.reply.machine : machine.machine;
    if (!keepsMachine(name)) return null;
    if (machine.kind === "answered") {
      const reply = select(machine.reply);
      return reply === machine.reply ? machine : { ...machine, reply };
    }
    if (machine.kind !== "offline" || !machine.last) return machine;
    const last = select(machine.last);
    return last === machine.last ? machine : { ...machine, last };
  };
  const machines = world.who.machines.map(who).filter((one): one is MachineWho => one !== null);
  const others = world.who.others?.filter((entry) => visible.has(entry.id));
  return {
    ...world,
    who: { ...world.who, scope, machines, ...(others ? { others } : {}) },
    nodes: { ...world.nodes, hubs: nodes ? [nodes] : [] },
    towns,
    accounts: { ...world.accounts, hubs: [shown as HubAccounts] },
  };
}
