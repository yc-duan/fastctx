// A cached login list must not cross a sign-out, a change in machine
// access or a new incarnation of an account with the same name.
import { managesOf, type AccountsReply } from "../world/accounts";

/** Whom records are read for: the accounts this computer is in, hub by hub;
 *  none known yet keeps them for this run only. */
let reader: () => string = () => "";

/** Tells the records whose they are, from the accounts the World says this
 *  computer is in. */
export function keepLoginsFor(accounts: () => AccountsReply | null | undefined): void {
  reader = () => {
    const scopes = [];
    for (const hub of accounts()?.hubs ?? []) {
      if (!hub.logins.length) continue;
      const mine = new Set(hub.logins);
      const users = hub.accounts.filter((a) => mine.has(a.name)).map((a) => [a.name, a.opened, a.level, a.locked]);
      const shared = hub.shares.filter((s) => mine.has(s.account)).map((s) => [s.machine, s.account, s.pending]);
      // Expanding or narrowing the reader's access invalidates the previous
      // projection. A change to someone else's limits does not.
      const lent = hub.assists.filter((a) => mine.has(a.account)).map((a) =>
        [a.machine, a.agent, a.home, a.account, a.grants, managesOf(a), a.share, a.until]);
      const related = new Set([
        ...hub.shares.filter((s) => mine.has(s.account)).map((s) => s.machine),
        ...hub.assists.filter((a) => mine.has(a.account)).map((a) => a.machine),
      ]);
      const computers = hub.members.filter((m) => m.kind === "computer" && !m.managed &&
        ((m.home && mine.has(m.home)) || related.has(m.name) || m.name === hub.me))
        .map((m) => [m.name, m.home, m.key, m.added]);
      scopes.push(JSON.stringify([hub.hub, [...mine].sort(), users.sort(), shared.sort(), lent.sort(), computers.sort()]));
    }
    return scopes.sort().join("\n");
  };
}

export function readerNow(): string {
  return reader();
}
