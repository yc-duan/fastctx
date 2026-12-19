import { t } from "../labels";
import type { AccountChange, Login } from "../world/accounts";
import { signedIn } from "./account-id";
import type { Store } from "./store";

export type ChangeAccount = (login: Login, made: AccountChange, refresh?: boolean) => Promise<void>;

/** Keep the authority of the account that opened the form. A group of
 *  changes reads back the directory once, also after partial failure. */
export function accountWrites(store: Store, login: Login, change: ChangeAccount) {
  const active = signedIn(store, login);
  const current = () => {
    if (!active()) throw new AccountNotice(t("账号已退出，请重新登录。", "Sign in again to make changes."));
    return store.whole.peek()!.accounts.hubs.find((hub) => hub.hub === login.hub)!;
  };
  const save = (made: AccountChange) => change({ ...login, hubName: current().name }, made, false);
  return { active, current, save, refresh: () => store.refresh() };
}

export type AccountWrites = ReturnType<typeof accountWrites>;

/** A translated explanation that can be displayed directly on a sheet. */
export class AccountNotice extends Error {}

export function accountProblem(error: unknown, failed: (why: string) => string): string {
  if (error instanceof AccountNotice) return error.message;
  return failed(error instanceof Error ? error.message : String(error));
}

export interface DeviceEdit {
  name: string;
  steps: AccountChange[];
}

/** Machines are independent. Each machine's steps must complete in order.
 *  A rejected step and all following steps remain available for review. */
export async function editDevices(writes: AccountWrites, devices: DeviceEdit[], progress?: (count: number) => void) {
  const pending: DeviceEdit[] = [];
  const done: string[] = [];
  let position = 0;
  let firstError = "";
  const work = async () => {
    while (position < devices.length) {
      const { name, steps } = devices[position++]!;
      let step = 0;
      try {
        for (; step < steps.length; step++) await writes.save(steps[step]!);
        done.push(name);
      } catch (error) {
        firstError ||= error instanceof Error ? error.message : String(error);
        pending.push({ name, steps: steps.slice(step) });
      }
      progress?.(done.length + pending.length);
    }
  };
  await Promise.all(Array.from({ length: Math.min(4, devices.length) }, work));
  if (devices.length) await writes.refresh();
  const count = `${done.length}/${devices.length}`;
  const names = pending.slice(0, 3).map((entry) => entry.name).join(t("、", ", ")) + (pending.length > 3 ? "…" : "");
  const notice = pending.length ? t(`已确认 ${count} 台，未确认 ${names}`, `Confirmed ${count}. Unconfirmed on ${names}`) : "";
  return { done, pending, notice, firstError };
}
