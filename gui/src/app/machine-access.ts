import { managesOf, type Login } from "../world/accounts";
import { agentName } from "../world/names";
import type { Store } from "./store";
import type { AccessWords } from "./account-words";
import { accountWrites, AccountNotice, editDevices, type ChangeAccount, type DeviceEdit } from "./account-writes";
import { setAssistLimits } from "./assist-limits";
import { type AssistSheet, assistChange, assistancesIn } from "./assist-sheet";
import type { GiveSheet } from "./machine-sheets";
import { isVisitor } from "./reach";
import { t } from "../labels";

interface Options {
  store: Store;
  access: AccessWords;
  change: ChangeAccount;
}

/** Edit grants from the directory, even when the agent is offline. */
export function editAssistance(
  sheet: AssistSheet, { store, access, change }: Options, login: Login,
  machine: string, written: string, agent: string, home: string | null, editing: string | null,
): void {
  const writes = accountWrites(store, login, change);
  const read = () => assistancesIn(writes.current().assists, machine, agent, home);
  const folder = home?.split(/[\\/]/).filter(Boolean).pop();
  const name = [agentName(agent), folder].filter(Boolean).join(" ");
  sheet.open({
    title: access.assistTitle(name, written),
    assistances: read(),
    assist: async (to, terms, source) => {
      const hub = writes.current();
      if ((!source && read().some((one) => one.to === to)) || (source && hub.assist_edits && !source.grants?.length)) {
        throw new AccountNotice(t("协助记录已变，请重新打开。", "The grants changed. Reopen this list."));
      }
      const edit = assistChange(machine, agent, home, to, terms, source?.grants);
      if (terms && (agent === "claude" || agent === "codex") && edit.change === "assist" && hub.assist_edits) {
        edit.manages = !!source && managesOf(source);
      }
      await writes.save(edit);
      await writes.refresh();
      return read();
    },
    limits: async (entries, fiveStop, turns) => {
      await setAssistLimits(writes, entries, { fiveStop, turns });
      return read();
    },
    editing,
    costs: agent === "claude" || (agent === "codex" && read().some((grant) => grant.source.share || managesOf(grant.source))),
    subscription: agent === "codex",
    names: writes.current().accounts.map((account) => account.name).filter((name) => name !== login.account),
  });
}

/** Giving a group to someone who already holds some members leaves
 *  those machines' job limits as they are. */
export function editShares(
  sheet: GiveSheet, { store, access, change }: Options, login: Login,
  machines: string[], title: string,
): void {
  const writes = accountWrites(store, login, change);
  const selected = new Set(machines);
  const given = () => writes.current().shares.filter((share) => selected.has(share.machine));
  const together = () => {
    const counts = new Map<string, number>();
    for (const { account } of given()) counts.set(account, (counts.get(account) ?? 0) + 1);
    return [...counts].filter(([, count]) => count === selected.size).map(([account]) => account);
  };
  const run = async (to: string, shared: boolean, cap?: number | null) => {
    const present = new Set(given().filter((share) => share.account === to).map((entry) => entry.machine));
    const changes: DeviceEdit[] = [];
    for (const machine of selected) {
      if (cap === undefined && present.has(machine) === shared) continue;
      changes.push({ name: machine, steps: [{ change: "share", machine, to, shared, ...(cap ? { jobs: cap } : {}) }] });
    }
    const result = await editDevices(writes, changes);
    if (result.notice) throw new AccountNotice(result.notice, { cause: result.firstError });
    return together();
  };
  sheet.open(
    { title, what: access.shareWhat, sees: access.shareSees, given: access.sharedTo, go: access.shareGo,
      ...(isVisitor(store.world.peek(), login) ? { after: access.shareByName } : {}) },
    together(), run,
    selected.size === 1 ? {
      of: (account) => given().find((share) => share.account === account)?.jobs ?? null,
      set: (to, jobs) => run(to, true, jobs),
    } : null,
  );
}
