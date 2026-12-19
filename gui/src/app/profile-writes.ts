import type { Profile } from "../world/profile";
import type { Login } from "../world/accounts";
import { loginKey, type ProfileCalls } from "./profile-account";

const pending = new Map<string, Set<Promise<void>>>();

/** A reopened editor waits only for this account's earlier submissions.
 *  Internal reads during a version conflict deliberately skip this wait. */
export function readEditor(calls: ProfileCalls, login: Login) {
  const earlier = pending.get(loginKey(login));
  if (!earlier?.size) return calls.read(login.hubName, login.account);
  return Promise.all(earlier).then(() => calls.read(login.hubName, login.account));
}

export function trackProfile<T>(login: Login, saving: Promise<T>): Promise<T> {
  const key = loginKey(login);
  const set = pending.get(key) ?? new Set();
  pending.set(key, set);
  const finished = saving.then(() => {}, () => {}).finally(() => {
    set.delete(finished);
    if (!set.size) pending.delete(key);
  });
  set.add(finished);
  return saving;
}

/** Reapply only what the user changed, on top of the newest revision.
 *  Never take a retry's base from a different editor or account. */
export async function saveProfile(calls: ProfileCalls, login: Login, initial: Profile, edit: (base: Profile) => Profile,
  current: () => boolean): Promise<Profile> {
  let base = initial;
  for (let attempt = 1; ; attempt++) {
    const next = edit(base);
    try {
      const version = await calls.write(login.hubName, login.account, next);
      return { ...next, version };
    } catch (error) {
      if (attempt >= 3 || !current()) throw error;
      const fresh = await calls.read(login.hubName, login.account);
      if (!current() || !fresh.kept || fresh.profile.version === base.version) throw error;
      base = fresh.profile;
    }
  }
}

type Table = Record<string, unknown>;
type Edit = (table: Table) => Table;

/** Independent preferences can be changed during a save. Keep the latest
 *  intention per control and replay them in the order the user set them. */
export class PreferenceWrites {
  private pending = new Map<string, Edit>();

  constructor(
    private readonly calls: ProfileCalls,
    private readonly login: Login,
    private readonly host: "claude" | "codex" | "antigravity",
    private saved: Profile,
    private readonly current: () => boolean,
    private readonly display: (profile: Profile, busy: boolean, issue?: unknown) => void,
  ) {}

  private writing = false;
  private sent: Profile | null = null;

  private apply(base: Profile, edits: Map<string, Edit>): Profile {
    if (edits.size === 0) return base;
    let table = { ...base[this.host] };
    for (const edit of edits.values()) table = edit(table);
    return { ...base, [this.host]: table };
  }

  change(control: string, edit: Edit): void {
    this.pending.delete(control);
    this.pending.set(control, edit);
    if (this.writing) this.display(this.apply(this.sent!, this.pending), true);
    else void trackProfile(this.login, this.drain());
  }

  private async drain(): Promise<void> {
    this.writing = true;
    let issue: unknown;
    while (this.pending.size > 0 && this.current()) {
      const edits = this.pending;
      this.pending = new Map();
      this.sent = this.apply(this.saved, edits);
      this.display(this.sent, true);
      try {
        this.saved = await saveProfile(this.calls, this.login, this.saved, (base) => this.apply(base, edits), this.current);
      } catch (error) {
        issue = error;
      }
    }
    this.writing = false;
    this.sent = null;
    if (this.current()) this.display(this.saved, false, issue);
  }
}
