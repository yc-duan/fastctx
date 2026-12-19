import { t } from "../labels";
import type { AssistSeen, AccountChange } from "../world/accounts";
import { AccountNotice, type AccountWrites } from "./account-writes";

type Limits = { fiveStop: number | null; turns: number | null };

/** Both the machine sheet and the ledger edit the set of grants shown
 *  when the user acted. Older hubs only accept one row at a time. */
export async function setAssistLimits(writes: AccountWrites, entries: AssistSeen[], line: Limits): Promise<void> {
  const first = entries[0];
  if (!first) throw new AccountNotice(t("还没有可设置的协助", "No active grants to change"));
  const common = writes.current().assist_edits;
  const edit = (entry: AssistSeen): Extract<AccountChange, { change: "assist" }> => ({
    change: "assist",
    machine: entry.machine,
    agent: entry.agent,
    ...(entry.home ? { home: entry.home } : {}),
    to: entry.account,
    assisting: true,
    ...(line.fiveStop ? { five_hour: line.fiveStop } : {}),
    ...(line.turns ? { turns: line.turns } : {}),
    ...(entry.until ? { until: entry.until } : {}),
    ...(entry.weekly ? { weekly: entry.weekly } : {}),
    ...(entry.share ? { share: entry.share } : {}),
    ...(entry.daily ? { daily: entry.daily } : {}),
    ...(entry.grants?.length ? { shown: entry.grants } : {}),
  });
  try {
    if (common) {
      if (entries.some((entry) => !entry.grants?.length)) {
        throw new AccountNotice(t("协助记录已变，请刷新后再试。", "Refresh the list of grants before editing."));
      }
      await writes.save({ ...edit(first), all_assists: true, shown: entries.flatMap((entry) => entry.grants!) });
      return;
    }
    let done = 0;
    for (const entry of entries) {
      try {
        await writes.save(edit(entry));
        done++;
      } catch (error) {
        throw new AccountNotice(t(`旧版中枢已确认 ${done}/${entries.length} 人。请重新查看 ${entry.account} 的设置。`,
          `The older hub confirmed ${done} of ${entries.length} changes. Check the settings for ${entry.account}.`), { cause: error });
      }
    }
  } finally {
    await writes.refresh();
  }
}
