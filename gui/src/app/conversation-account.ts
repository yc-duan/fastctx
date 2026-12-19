import { loginsOf, type Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import type { Address } from "../world/wire";
import { residentAt } from "./store";

/** The single account a conversation works for; ambiguous ownership stays off. */
export function featureAccount(world: WorldNow | null, address: Address): Login | null {
  const acting = residentAt(world, address)?.about.acting;
  if (!acting) return null;
  const accounts = acting.kind === "accounts" ? acting.accounts : loginsOf(world?.accounts);
  if (accounts.length !== 1) return null;
  const one = accounts[0]!;
  const hub = world?.accounts.hubs.find((hub) => hub.hub === one.hub);
  return hub?.logins.includes(one.account) ? { ...one, hubName: hub.name } : null;
}
