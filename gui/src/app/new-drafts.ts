// A new conversation has no resident id yet. Keep its first words with
// the login and project that own them, even while another page is open.

import { loginsOf, type Login } from "../world/accounts";
import type { WorldNow } from "../world/bridge";
import { belongs, loginIdentity } from "./account-id";
import { loginKey } from "./profile-account";
import { assistantsOf, groupsOf, loginKey as agentKey, machineWritten, openersOn, sameLogin } from "./reach";

const TEXT = "new-words:";
const PICK = "new-pick:";
const ACCOUNT = "new-account:";

export function remembered(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function remember(key: string, value: string | null): boolean {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
    return true;
  } catch {
    return false;
  }
}

function projectKey(world: WorldNow, town: string | null): string | null {
  if (!town) return null;
  const project = world.accounts.hubs[0]?.projects.find((one) => one.name === town);
  return project?.id ?? town;
}

export interface StartAt {
  pick: string | null;
  machine: string | null;
  account?: Login;
}

/** Prefer the account selected for the project or machine, among logins
 *  that can actually open there. The device can also work on its own. */
export function chooseAuthor(world: WorldNow, town: string | null, at: StartAt | null): Login | null {
  const all = authors(world, town);
  const account = at?.account;
  if (account) return all.find((login) => sameLogin(login, account)) ?? null;
  const machine = at?.machine ? machineWritten(world, at.machine) : null;
  const reaches = machine ? openersOn(world, machine) : [];
  if (at?.pick) {
    for (const one of assistantsOf(world)) {
      if (agentKey(one.machine, one.agent, one.home) === at.pick) reaches.push(one.login);
    }
  }
  const matches = all.filter((login) => reaches.some((one) => sameLogin(one, login)));
  const logins = matches.length ? matches : all;
  if (logins.length < 2) return logins[0] ?? null;
  const last = remembered(accountKey(world, town));
  const legacy = last ? null : remembered(`account:${town ?? ""}`) ?? remembered("account");
  return logins.find((one) => loginIdentity(world, one) === last || loginKey(one) === legacy) ?? logins[0]!;
}

export function authors(world: WorldNow, town: string | null): Login[] {
  if (!town) return loginsOf(world.accounts);
  return groupsOf(world).filter((group) => group.towns.includes(town)).map((group) => group.login);
}

function accountKey(world: WorldNow, town: string | null): string {
  return ACCOUNT + JSON.stringify([world.accounts.hubs[0]?.hub, projectKey(world, town)]);
}

export class NewDraft {
  readonly key: string;
  readonly author: string | null;
  private readonly preference: string;
  private sent: string | null = null;
  private retired = false;

  constructor(world: WorldNow, readonly town: string | null, readonly login: Login | null) {
    this.author = login && loginIdentity(world, login);
    this.key = JSON.stringify([this.author, projectKey(world, town)]);
    this.preference = accountKey(world, town);
    if (this.author) remember(this.preference, this.author);
  }

  /** A transient outage leaves logins intact. An account recreated with
   *  the same name must not inherit a previous user's first words. */
  active(whole: WorldNow | null): boolean {
    if (this.retired || !whole) return false;
    if (!this.login) return !whole.accounts.hubs.length;
    const hub = whole.accounts.hubs.find((one) => one.hub === this.login!.hub);
    return !!hub?.logins.includes(this.login.account) && loginIdentity(whole, this.login) === this.author;
  }

  matches(world: WorldNow): boolean {
    return this.active(world) && this.key === JSON.stringify([this.author, projectKey(world, this.town)])
      && (!this.login || authors(world, this.town).some((one) => sameLogin(one, this.login!)));
  }

  read(whole: WorldNow | null): string {
    const saved = remembered(TEXT + this.key);
    if (saved !== null) return saved;
    // Older drafts had only a project name. Claim them once on a device
    // with a single identity, or with an explicitly remembered author.
    const legacy = `new-draft:${this.town ?? ""}`;
    const text = remembered(legacy);
    if (!text || !whole) return "";
    const chosen = remembered(`account:${this.town ?? ""}`) ?? remembered("account");
    if (chosen ? !this.login || chosen !== loginKey(this.login) : loginsOf(whole.accounts).length > 1) return "";
    if (remember(TEXT + this.key, text)) remember(legacy, null);
    return text;
  }

  agent(): string | null {
    return remembered(PICK + this.key) ?? remembered(PICK + JSON.stringify([this.author]))
      ?? remembered(`pick:${this.town ?? ""}`) ?? remembered("pick");
  }

  selected(pick: string): void {
    if (this.retired) return;
    remember(PICK + this.key, pick);
    remember(PICK + JSON.stringify([this.author]), pick);
  }

  /** Until the first words are accepted, preserve them ahead of any text
   *  already typed for the next conversation. */
  begin(value: string): void {
    this.sent = value;
  }

  keep(value: string): boolean {
    return !this.retired && remember(TEXT + this.key, this.combine(value) || null);
  }

  finish(accepted: boolean, value: string): string {
    if (this.retired) return "";
    const next = accepted ? value : this.combine(value);
    this.sent = null;
    this.keep(next);
    return next;
  }

  private combine(next: string): string {
    return this.sent ? this.sent + (next ? "\n" + next : "") : next;
  }

  forget(): void {
    this.retired = true;
    this.sent = null;
  }
}

/** Remove only this login's drafts. Other networks on the same device
 *  have their own unsent text, even for projects of the same name. */
export function forgetFirstWords(login: Login): void {
  try {
    for (const key of Object.keys(localStorage)) {
      if (key.startsWith(TEXT) || key.startsWith(PICK)) {
        const [owner] = JSON.parse(key.slice(key.indexOf(":") + 1)) as [string | null];
        if (owner && belongs(owner, login)) remember(key, null);
      } else if (key.startsWith(ACCOUNT)) {
        const owner = remembered(key);
        if (owner && belongs(owner, login)) remember(key, null);
      } else if (key.startsWith("new-draft:")) {
        const named = remembered(`account:${key.slice("new-draft:".length)}`) ?? remembered("account");
        if (!named || named === loginKey(login)) remember(key, null);
      }
    }
  } catch {
    // Storage may be unavailable in a private window.
  }
}
