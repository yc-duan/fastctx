// Older nodes return general history. Only the last result of each
// conversation and the machines that could not answer belong here.

import type { WorldSince } from "../world/since";
import type { Happening, Unasked } from "./model";

export function happeningsOf(answer: WorldSince): { happenings: Happening[]; unasked: Unasked[] } {
  const latest = new Map<string, Extract<Happening, { kind: "turn_ended" }>>();
  for (const event of answer.events) {
    if (event.kind !== "turn_ended") continue;
    const machine = event.source?.written ?? event.resident.machine;
    const key = `${machine}\n${event.resident.resident}`;
    const prior = latest.get(key);
    if (prior && Date.parse(prior.at) > Date.parse(event.at)) continue;
    latest.set(key, {
      kind: "turn_ended", at: event.at, who: { ...event.resident, machine },
      town: event.town.kind === "known" ? event.town.town : null,
      how: event.end.how, reason: event.end.reason, said: event.end.last_message,
    });
  }
  const unasked: Unasked[] = answer.machines.flatMap((machine): Unasked[] => {
    switch (machine.kind) {
      case "answered":
        return machine.reply.issues.length ? [{ machine: machine.reply.machine, offline: false, why: machine.reply.issues.map((issue) => issue.reason).join("; ") }] : [];
      case "offline":
        return [{ machine: machine.machine, offline: true, why: null }];
      case "no_answer":
        return [{ machine: machine.machine, offline: false, why: machine.reason }];
    }
  });
  return { happenings: [...latest.values()], unasked };
}
