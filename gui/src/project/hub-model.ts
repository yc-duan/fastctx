// What a project's page draws of the work in it (`world-gui.md`, 项目主页):
// each conversation the user began there as a route of its plan's stops,
// with the colleagues it asked, and what it waits on the
// user for; the machines the work stands on as the ground beneath.

import { planShape } from "../plan/shape";
import { ownerResident, type ResidentNow, type RunningJob } from "../world/world";

/** A stop on a conversation's way, as its plan's first flow walks it. */
export interface Station {
  label: string;
  where: "walked" | "here" | "ahead" | "path";
  /** Every way into it is dashed: only maybe. */
  maybe: boolean;
}

export interface HubSession {
  r: ResidentNow;
  key: string;
  /** The colleagues it asked, in the order they came. */
  colleagues: ResidentNow[];
  /** Checklist progress or the route drawn in the plan. */
  route: Station[] | null;
  /** What it asks the user, while it waits on them. */
  asked: string | null;
  /** Every machine its work stands on: its own, its colleagues', and those running its jobs. */
  machines: string[];
}

export interface HubPlace {
  machine: string;
  /** Conversations and colleagues that live on it. */
  agents: ResidentNow[];
  jobs: RunningJob[];
}

export interface Hub {
  sessions: HubSession[];
  ground: HubPlace[];
}

export const keyOf = (r: ResidentNow): string => `${r.about.id}@${r.about.machine}`;

/** A check is evidence of progress. A flow by itself describes a route,
 *  never a claim that its first unfinished step is being worked on. */
export function routeOf(markdown: string | null): Station[] | null {
  if (!markdown) return null;
  const { checks, stops } = planShape(markdown);
  if (checks.length) return checks.map(({ text, done }) => ({
    label: text.replace(/\*\*|`/g, "").slice(0, 124),
    where: done ? "walked" : "ahead",
    maybe:false,
  }));
  if (!stops.length) return null;
  return stops.map((stop) => ({ label: stop.label, where: stop.where || "path", maybe: stop.maybe }));
}

const addressKey = (address: {resident:string;machine:string}) => `${address.resident}@${address.machine}`;

function group<T>(items: T[], by: (item:T) => string): Map<string,T[]> {
  const groups = new Map<string,T[]>();
  for (const item of items) {
    const key = by(item);
    const entries = groups.get(key);
    if (entries) entries.push(item);
    else groups.set(key,[item]);
  }
  return groups;
}

/** The hub of a project from what its machines answered, the plans read
 *  for its conversations (keyed by `keyOf`). */
export function hubOf(
  residents: ResidentNow[],
  jobs: RunningJob[],
  machines: string[],
  plans: ReadonlyMap<string, Station[] | null>,
): Hub {
  const present = residents.filter((r) => !r.removed);
  const keys = new Set(present.map(keyOf));
  const byParent = group(present, (r) => r.about.origin.kind === "colleague" ? addressKey(r.about.origin.asked_by) : "");
  const running = group(jobs, (job) => {
    const owner = ownerResident(job.owner);
    return owner ? addressKey(owner) : "";
  });
  const own = present.filter((r) => r.about.origin.kind === "user" || !keys.has(addressKey(r.about.origin.asked_by)));
  const sessions: HubSession[] = own.map((r) => {
    const colleagues = [...(byParent.get(keyOf(r)) ?? [])];
    const included = new Set([keyOf(r)]);
    for (const child of colleagues) {
      if (included.has(keyOf(child))) continue;
      included.add(keyOf(child));
      for (const other of byParent.get(keyOf(child)) ?? []) {
        if (!included.has(keyOf(other))) colleagues.push(other);
      }
    }
    const workers = [r, ...colleagues];
    const theirs = workers.flatMap((one) => running.get(keyOf(one)) ?? []);
    const asked = r.now?.asked?.text ?? (r.now?.waiting_for_user ? "" : null);
    return {
      r,
      key: keyOf(r),
      colleagues,
      route: plans.get(keyOf(r)) ?? null,
      asked,
      machines: [...new Set([...workers.map((one) => one.about.machine), ...theirs.map((job) => job.machine)])],
    };
  });
  // Those that wait for the user first, then those at work, then the rest by
  // how lately each was heard from.
  const rank = (one: HubSession) => (one.asked !== null ? 0 : one.r.now?.activity === "busy" ? 1 : 2);
  const lately = (one: HubSession) => Date.parse(one.r.now?.since ?? one.r.about.born_at);
  sessions.sort((a, b) => rank(a) - rank(b) || lately(b) - lately(a));

  // The project's own machines first, then any other its work stands on.
  const names = new Set(machines);
  for (const session of sessions) for (const machine of session.machines) names.add(machine);
  for (const job of jobs) names.add(job.machine);
  const agents = group(present, (r) => r.about.machine);
  const work = group(jobs,(job) => job.machine);
  const ground = [...names].map((machine) => ({
    machine,
    agents: agents.get(machine) ?? [],
    jobs: work.get(machine) ?? [],
  }));
  return { sessions, ground };
}
