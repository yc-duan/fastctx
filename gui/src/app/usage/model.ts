import type { AgentLimits, Fact, LimitWindow } from "../../world/agents";

/** Prefer a live allowance, then the tightest one. A stale, exhausted
 *  bucket cannot hide a different active bucket on the same login. */
export function windowOf(limits: Fact<AgentLimits>, minutes: number, now: Date): LimitWindow | undefined {
  if (limits.kind !== "known") return undefined;
  const names = minutes === 300 ? ["five_hour", "primary"] : ["seven_day", "secondary"];
  const matches = limits.value.windows.filter((one) => one.minutes === minutes ||
    (one.minutes == null && names.some((name) => one.name === name || one.name.startsWith(name + "_"))));
  const live = matches.filter((one) => !one.resets_at || new Date(one.resets_at) > now);
  return (live.length ? live : matches).reduce<LimitWindow | undefined>((used, next) =>
    !used || next.used_tenths > used.used_tenths ? next : used, undefined);
}
