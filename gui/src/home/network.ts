import { inNetwork } from "../app/network-place";
import type { WorldNow } from "../world/bridge";
import type { Away } from "./model";

/** The activity log is read for the whole device. Match the same
 *  conversations and projects as the sidebar, including completed jobs. */
export function currentAway(away: Away | null, whole: WorldNow | null, view: WorldNow): Away | null {
  if (!whole || !away || whole === view || whole.accounts.hubs.length < 2) return away;
  const selected = view.accounts.hubs[0];
  if (!selected) return away;
  const towns = new Set(view.towns.map((record) => record.town));
  const machines = new Set([view.here, ...selected.members.map((entry) => entry.name)]);
  const known = (name: string) => {
    const [bare, hub] = name.split(".");
    return (!hub || hub === selected.name) && machines.has(bare!);
  };
  const happenings = away.happenings.filter((item) => {
    if (item.kind === "machine") return known(item.machine);
    if (item.town && !towns.has(item.town)) return false;
    if (item.kind === "project") return true;
    if (item.kind === "job_ended") {
      if (item.account && item.account.hub !== selected.hub) return false;
      return "resident" in item.owner ? inNetwork(whole, view, item.owner) : known(item.machine);
    }
    if (!inNetwork(whole, view, item.who)) return false;
    return item.kind !== "asked" || inNetwork(whole, view, item.colleague);
  });
  return { ...away, happenings, unasked: away.unasked.filter((one) => known(one.machine)) };
}
