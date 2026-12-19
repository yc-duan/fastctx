import { coOwnersOf, sameLogin } from "../app/reach";
import type { HubAccounts, Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";

/** Only a current directory can withdraw access. Reconnecting with an
 *  incomplete directory must not discard a working editor. */
export function scopeOf(world: WorldNow, hub: HubAccounts, account: string) {
  if (hub.link.kind !== "online") return null;
  const login: Login = { hub: hub.hub, hubName: hub.name, account };
  const projects = hub.projects.filter((p) => p.id && (
    p.owner === account || p.granted.includes(account) ||
    coOwnersOf(world, hub, p).some((one) => sameLogin(login, one))
  )).map((p) => p.id!);
  return { blocked: !privateDevice(world, hub, account), projects, labels: projectLabels(world, hub, new Set(projects)) };
}

// The sidebar uses the project's title. A title is presentation only:
// never give a same-named project a different network's title, or use it
// for a lookup, an edit, or a decision about access.
function projectLabels(world: WorldNow, hub: HubAccounts, allowed: Set<string>): Map<string, string> {
  const labels = new Map<string, string>();
  if (!allowed.size) return labels;
  const claimed = new Set(world.accounts.hubs.filter((other) => other.hub !== hub.hub)
    .flatMap((other) => other.projects.map((p) => p.name)));
  const byName = new Map(world.towns.map((town) => [town.town, town.record.name]));
  const used = new Set<string>();
  const repeated = new Set<string>();
  for (const p of hub.projects) {
    if (!p.id || !allowed.has(p.id)) continue;
    const title = (!claimed.has(p.name) && byName.get(p.name)?.trim()) || p.name;
    if (used.has(title)) repeated.add(title);
    used.add(title);
    labels.set(p.id, title);
  }
  if (repeated.size) {
    for (const p of hub.projects) {
      const title = p.id && labels.get(p.id);
      if (p.id && title && repeated.has(title) && title !== p.name) labels.set(p.id, `${title} (${p.name})`);
    }
  }
  return labels;
}

export function privateDevice(world: WorldNow, hub: HubAccounts, account: string): boolean {
  const me = hub.me ?? world.accounts.machine;
  const member = hub.members.find((one) => one.name === me);
  const shared = hub.shares.some((s) => s.machine === me && s.account !== account);
  const blocked = shared || !!member && (member.managed || (member.home !== account && member.kind !== "phone"))
    || !!hub.accounts.find((a) => a.name === account)?.locked;
  return !blocked;
}

export type Visible = NonNullable<ReturnType<typeof scopeOf>>;
