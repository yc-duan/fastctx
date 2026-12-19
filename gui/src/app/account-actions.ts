import type { Arrival, Login, ShareSeen } from "../world/accounts";
import type { MeOptions } from "./me";
import { shareKey } from "./account-grants";
import { accountProblem, accountWrites, AccountNotice, editDevices, type DeviceEdit } from "./account-writes";

const key = (login: Login, action: string) => JSON.stringify([login.hub, login.account, action]);

/** Track operations across directory updates and tab changes. */
export class AccountActions {
  private readonly pending = new Set<string>();

  constructor(private readonly options: MeOptions, private readonly redraw: () => void) {}

  busy(login: Login, action: string): boolean {
    return this.pending.has(key(login, action));
  }

  private async whileBusy(login: Login, actions: string[], work: () => Promise<void>): Promise<void> {
    if (actions.some((action) => this.busy(login, action))) return;
    for (const action of actions) this.pending.add(key(login, action));
    this.redraw();
    try {
      await work();
    } catch (error) {
      const { say, words } = this.options;
      say(accountProblem(error, words.failed), { detail: error instanceof Error ? error.message : String(error) });
    } finally {
      for (const action of actions) this.pending.delete(key(login, action));
      this.redraw();
    }
  }

  respond(login: Login, accept: boolean): void {
    const { change, store, words, say } = this.options;
    void this.whileBusy(login, ["role"], async () => {
      await change(login, { change: "accept_role", accept }, false);
      say(accept ? words.accepted : words.declined);
      await store.refresh();
    });
  }

  seen(login: Login, devices: string[], action: string): void {
    const writes = accountWrites(this.options.store, login, this.options.change);
    void this.whileBusy(login, [action], async () => {
      const result = await editDevices(writes, devices.map((name) => ({ name, steps: [{ change: "seen", name }] })));
      if (result.notice) this.options.say(result.notice, { detail: result.firstError });
    });
  }

  /** Revoke the invitation first. A manual retry continues at the step
   *  that failed for each device without removing confirmed devices twice. */
  remove(login: Login, arrivals: Arrival[], code?: { label: string; revoke?: string }): void {
    if (!arrivals.length) return;
    const { words, confirm, store, change } = this.options;
    const writes = accountWrites(store, login, change);
    const first = arrivals[0]!.name;
    let remaining: DeviceEdit[] = arrivals.map(({ name }) => ({
      name,
      steps: [{ change: "remove", name, reason: "not me" }, { change: "seen", name }],
    }));
    let revoke = code?.revoke;
    const remove = async (progress?: (text: string) => void) => {
      if (revoke) {
        await writes.save({ change: "revoke_token", token: revoke });
        revoke = undefined;
      }
      const total = remaining.length;
      const result = await editDevices(writes, remaining, (n) => progress?.(`${words.working} ${n}/${total}`));
      remaining = result.pending;
      if (result.notice) throw new AccountNotice(result.notice, { cause: result.firstError });
    };
    confirm.ask({
      title: code ? words.notMeCodeTitle(code.label, arrivals.length) : words.removeTitle(first),
      what: code ? words.notMeCodeWhat(arrivals.length) : words.notMeWhat(first),
      go: code ? words.notMeCodeGo : words.removeGo,
      act: remove, batch: remove, done: () => this.redraw(),
    });
  }

  takeBack(login: Login, shares: ShareSeen[], label: string): void {
    if (!shares.length) return;
    const { words, store, change, say } = this.options;
    const writes = accountWrites(store, login, change);
    const edit = ({ machine, account, jobs }: ShareSeen, shared: boolean): DeviceEdit => ({
      name: machine, steps: [{ change: "share", machine, to: account, shared, ...(shared && jobs ? { jobs } : {}) }],
    });
    void this.whileBusy(login, shares.map(shareKey), async () => {
      const result = await editDevices(writes, shares.map((share) => edit(share, false)));
      const taken = new Set(result.done);
      if (!taken.size) return say(result.notice, { detail: result.firstError });
      const undo = () => {
        const restore = shares.filter((share) => taken.has(share.machine));
        void this.whileBusy(login, restore.map(shareKey), async () => {
          const present = new Set(writes.current().shares.map(shareKey));
          const absent = restore.filter((entry) => !present.has(shareKey(entry)));
          const restored = await editDevices(writes, absent.map((share) => edit(share, true)));
          if (restored.notice) say(restored.notice, { detail: restored.firstError });
        });
      };
      say(result.notice || words.tookBack(label), { undo, ...(result.firstError ? { detail: result.firstError } : {}) });
    });
  }
}
