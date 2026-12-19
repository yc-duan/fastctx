// Each login sees its own machines. A fast reply can paint them while a
// second network is still catching up. One pending read and one trailing
// refresh per login suffice even when many version numbers move at once.

import type { Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import type { UpdatesViewReply } from "../world/updates";

export type Reading = PromiseSettledResult<UpdatesViewReply>;
type Read = (login: Login) => Promise<UpdatesViewReply>;
type Pending = { reply: Promise<Reading>; next?: Promise<Reading> };

export function updateScope(world: WorldNow | null): string {
  if (!world) return "";
  return JSON.stringify(world.accounts.hubs.map((hub) => [
    hub.hub, hub.name, hub.logins,
    hub.accounts.map((a) => [a.name, a.opened, a.level, a.locked]),
    hub.members.map((m) => [m.key, m.name, m.home, m.managed]),
    hub.shares.map((s) => [s.machine, s.account, s.pending]),
  ]));
}

export class UpdateReads {
  private readonly pending = new Map<string, Pending>();

  reset(): void {
    this.pending.clear();
  }

  private start(key: string, login: Login, read: Read): Pending {
    const one: Pending = {
      reply: Promise.resolve().then(() => read(login)).then(
        value => ({ status: "fulfilled", value }),
        reason => ({ status: "rejected", reason }),
      ),
    };
    this.pending.set(key, one);
    void one.reply.then(() => {
      if (!one.next && this.pending.get(key) === one) this.pending.delete(key);
    });
    return one;
  }

  obtain(login: Login, read: Read): Promise<Reading> {
    const key = login.hub + "\n" + login.account;
    const held = this.pending.get(key);
    if (!held) return this.start(key, login, read).reply;
    held.next ??= held.reply.then((reply) => {
      if (this.pending.get(key) !== held) return reply;
      return this.start(key, login, read).reply;
    });
    return held.next;
  }
}
