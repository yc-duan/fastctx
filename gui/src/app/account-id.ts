import type { Login } from "../world/accounts";
import type { Store } from "./store";
import type { WorldNow } from "../world/bridge";

/** Identify an account across updates, including deletion and recreation
 *  under the same name. A hub's display name can change. */
export function loginIdentity(world: WorldNow, login: Login): string {
  const account = world.accounts.hubs.find((hub) => hub.hub === login.hub)?.accounts.find((one) => one.name === login.account);
  return JSON.stringify([login.hub, login.account, account?.opened ?? null]);
}

const active = new Map<string, object>();

function key(login: Login): string {
  return JSON.stringify([login.hub, login.account]);
}

/** Account selection is a view change. Sign-out ends the authority to
 *  issue a write or retry, even if that login returns before a receipt. */
export function signedIn(store: Store, login: Login): () => boolean {
  const world = store.whole.peek();
  if (!world) return () => false;
  const id = key(login);
  const identity = loginIdentity(world, login);
  const lifetime = active.get(id) ?? {};
  active.set(id, lifetime);
  return () => {
    const now = store.whole.peek();
    if (!now || active.get(id) !== lifetime) return false;
    const hub = now.accounts.hubs.find((one) => one.hub === login.hub);
    return !!hub?.logins.includes(login.account) && identity === loginIdentity(now, login);
  };
}

export function signedOutOf(login: Login): void {
  active.delete(key(login));
}

export function belongs(owner: string, login: Login): boolean {
  try {
    const [hub, account] = JSON.parse(owner) as [string, string];
    return hub === login.hub && account === login.account;
  } catch {
    return false;
  }
}
